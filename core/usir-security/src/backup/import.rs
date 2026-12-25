// SPDX-License-Identifier: AGPL-3.0-only

//! Taking a backup into what this phone has (contracts/formats/backup.md,
//! "导入").
//!
//! Whoever reads the file, or receives from the old phone, hands over the
//! bytes as they come. A file is read twice: once to its end with [`Check`],
//! before anything of it is taken, and then with [`Import`]. Each opens it
//! with another reader of the same file
//! ([`FileReader::again`](super::file::FileReader::again)), so the password
//! is needed once.
//!
//! An [`Import`] writes in transactions of a few hundred rows and only adds
//! what is missing, so it can be stopped at any point by dropping it, and
//! started again from the beginning.

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value as Json};
use usir_types::archive::{
    self, Archive, ArchiveRow, ConversationKind, ConversationRecord, ImportSource, MessageRecord, ModuleImport,
};
use usir_types::{ConversationId, ErrorKind, Result, Timestamp, UsirError};

use self::files::Files;
use super::body::{BackupReader, Entry, Front, JsonObject, LineKind};
use super::files::{FileItem, Unproven};
use super::origin::Origin;
use super::rows::{from_line, is_to_be_read};
use super::{BackupError, codes};
use crate::declaration::DeclarationError;
use crate::migration::Recognized;
use crate::provider::{self, DeviceIdentity, KeysTaken};

mod files;

/// How many rows are written at a time.
const ROWS: usize = 500;
/// How many bytes the rows have that are written at a time.
const BYTES: usize = 1024 * 1024;
/// How many room keys are taken at a time.
const ROOM_KEYS: usize = 256;

/// The module of the direct chats: its rows go through its own
/// [`ModuleImport`].
const DIRECT_CHATS: &str = "dm";

/// What `error` of `reader` is to the user. Once the beginning of a backup is
/// read, a structure that is not right costs what comes after it, just as in
/// a file that was cut short.
fn failed(reader: &BackupReader, error: BackupError) -> UsirError {
    match error {
        BackupError::Malformed if reader.has_begun() => BackupError::Damaged,
        error => error,
    }
    .into()
}

/// Reads a backup to its end before anything of it is taken, and keeps
/// nothing of it.
#[derive(Debug)]
pub struct Check(BackupReader);

impl Check {
    /// A check of the backup that `reader` reads.
    pub fn new(reader: BackupReader) -> Self {
        Self(reader)
    }

    /// The next bytes of the backup, those of a file from
    /// [`HEADER_BYTES`](super::file::HEADER_BYTES) on. Fails with
    /// [`DAMAGED`](codes::DAMAGED) where nothing after can be read; what is
    /// before it is still good.
    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        self.0.push(bytes);
        self.read()
    }

    /// The backup has no more bytes. Fails with [`DAMAGED`](codes::DAMAGED) when
    /// it is not whole.
    pub fn end(mut self) -> Result<()> {
        self.0.end();
        self.read()
    }

    fn read(&mut self) -> Result<()> {
        let read = self.0.read_through();
        read.map_err(|error| failed(&self.0, error))
    }
}

/// What an [`Import`] took in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// The conversations of the backup with messages.
    pub conversations: u64,
    /// The messages of the backup that are on this phone now, also those that
    /// were there before.
    pub messages: u64,
    /// The room keys, likewise.
    pub room_keys: u64,
    /// The pictures, voice messages and files, likewise, and without the small
    /// ones of pictures.
    pub files: u64,
    /// What could not be read, or has no place on this phone.
    pub left_out: u64,
    /// There is something in the backup that only a later version of the app
    /// can read: update it and import the backup once more.
    pub needs_update: bool,
    /// The messages of direct chats that were not sent, and wait for the user
    /// now. Those of the old phone that it was still about to send are not
    /// among them: this phone sends them by itself. Nor are those of channels,
    /// which wait for the user as well.
    pub unsent: u64,
    /// The backup is not whole, which the user has accepted: this is what
    /// comes before the damage.
    pub damaged: bool,
}

/// The account that a backup is taken into.
struct Account {
    identity: Arc<DeviceIdentity>,
    direct_chats: Arc<dyn ModuleImport>,
    from: ImportSource,
    origin: Origin,
    /// The backup comes from the old phone of the account, which this phone
    /// has recognized.
    of_old_phone: bool,
    /// When the backup was written.
    created: Timestamp,
    /// What it remembers about contacts, by key: put together with what this
    /// phone remembers once all of it is here.
    contacts: Vec<(String, Vec<u8>)>,
}

/// Rows that wait to be written, in the order of the backup.
#[derive(Default)]
struct Batch {
    direct_chats: Vec<ArchiveRow>,
    /// Without the messages.
    archive: Vec<ArchiveRow>,
    messages: Vec<MessageRecord>,
    room_keys: Vec<Json>,
    bytes: usize,
}

impl Batch {
    fn is_full(&self) -> bool {
        let rows = self.direct_chats.len() + self.archive.len() + self.messages.len();
        rows >= ROWS || self.room_keys.len() >= ROOM_KEYS || self.bytes >= BYTES
    }
}

/// Why the rest of a backup does not matter.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stopped {
    /// It cannot be read, and the user wants what is before it.
    Damaged,
    /// It is only files, and the backup is only to be read.
    Enough,
}

/// Takes one backup in.
pub struct Import {
    reader: BackupReader,
    archive: Arc<dyn Archive>,
    /// `None` when the backup is only to be read.
    account: Option<Account>,
    accept_damaged: bool,
    stopped: Option<Stopped>,
    /// The first line of the archive has come.
    in_archive: bool,
    /// The first file has come.
    in_files: bool,
    batch: Batch,
    /// The conversation of the last message that was written.
    last: Option<ConversationId>,
    /// `None` when the backup is only to be read.
    files: Option<Files>,
    imported: Imported,
}

impl Import {
    /// Takes the backup of `reader` into the account that is logged in here:
    /// `identity` is its provider. The user has agreed to a backup of
    /// `origin`, as [`DeviceIdentity::backup_origin`] said:
    ///
    /// - [`Origin::Own`]: everything. The rows of the direct chats go through
    ///   `direct_chats`, while nothing else of that module runs;
    /// - [`Origin::BeforeRotation`]: only room keys, conversations without
    ///   what the modules keep in them, unread counts, messages, which
    ///   [`MessageRecord::is_from_old_backup`] marks, and files of these;
    /// - [`Origin::Unknown`]: nothing, it fails.
    ///
    /// Fails with `Forbidden` [`NOT_OWN`](codes::NOT_OWN) when the backup turns
    /// out to be of another origin now, and with `Conflict`
    /// [`FILES_DO_NOT_FIT`](codes::FILES_DO_NOT_FIT) when the phone has no
    /// space left for a file: all messages are here then, and the next time
    /// takes only what is missing. It is
    /// [`STORAGE_FULL`](archive::codes::STORAGE_FULL) when there is none for
    /// the messages either. With `accept_damaged` it takes what is good of a
    /// file that is not whole.
    pub fn into_account(
        reader: BackupReader,
        identity: Arc<DeviceIdentity>,
        direct_chats: Arc<dyn ModuleImport>,
        from: ImportSource,
        origin: Origin,
        accept_damaged: bool,
    ) -> Self {
        let archive = Arc::clone(identity.archive());
        let account = Account {
            identity,
            direct_chats,
            from,
            origin,
            of_old_phone: false,
            created: Timestamp::UNIX_EPOCH,
            contacts: Vec::new(),
        };
        Self::new(reader, archive, Some(account), accept_damaged)
    }

    /// Takes everything that the old phone of the account sends face to face,
    /// once [`crate::migration`] has recognized it; otherwise like
    /// [`Self::into_account`] with [`Origin::Own`].
    pub(crate) fn from_old_phone(
        identity: Arc<DeviceIdentity>,
        direct_chats: Arc<dyn ModuleImport>,
        _: Recognized,
    ) -> Self {
        let (from, origin) = (ImportSource::OldPhone, Origin::Own);
        let mut import = Self::into_account(BackupReader::from_body(), identity, direct_chats, from, origin, false);
        if let Some(account) = &mut import.account {
            account.of_old_phone = true;
        }
        import
    }

    /// Takes what can be read of the backup of `reader`, whosever it is, into
    /// `archive`, an empty one apart from the account's: conversations and
    /// messages, and the records of the communities, which have the names of
    /// the channels. The files stay where they are.
    pub fn to_read(reader: BackupReader, archive: Arc<dyn Archive>, accept_damaged: bool) -> Self {
        Self::new(reader, archive, None, accept_damaged)
    }

    fn new(reader: BackupReader, archive: Arc<dyn Archive>, account: Option<Account>, accept_damaged: bool) -> Self {
        let files = account.as_ref().map(|account| {
            // Whoever had the old key may have written them, and what they say
            // about their messages.
            let at_least = (account.origin != Origin::Own).then_some(Unproven::OldBackup);
            Files::new(archive.clone(), at_least)
        });
        Self {
            reader,
            archive,
            account,
            accept_damaged,
            stopped: None,
            in_archive: false,
            in_files: false,
            batch: Batch::default(),
            last: None,
            files,
            imported: Imported::default(),
        }
    }

    /// Whether everything before the archive is taken in.
    pub fn has_keys(&self) -> bool {
        self.in_archive || self.in_files
    }

    /// Whether everything before the files is taken in.
    pub fn has_messages(&self) -> bool {
        self.in_files
    }

    /// The next bytes of the backup. `false` when the rest of it is not
    /// needed: it cannot be read, or is only files that nobody asked for.
    /// After an error this import is over; what it wrote stays.
    pub async fn push(&mut self, bytes: &[u8]) -> Result<bool> {
        if self.stopped.is_none() {
            self.reader.push(bytes);
            self.read().await?;
        }
        Ok(self.stopped.is_none())
    }

    /// The backup has no more bytes: takes the rest of it.
    pub async fn end(mut self) -> Result<Imported> {
        if self.stopped.is_none() {
            self.reader.end();
            self.read().await?;
        }
        self.write_contacts().await?;
        self.write().await?;
        if let Some(files) = &mut self.files {
            self.imported.files = files.put().await.map_err(at_a_file)?;
        }
        let left_out = self.reader.left_out();
        let mut imported = self.imported;
        imported.damaged = self.stopped == Some(Stopped::Damaged);
        imported.left_out += left_out.room_keys + left_out.archive + u64::from(left_out.secrets);
        imported.needs_update |= left_out.identity == Some(DeclarationError::UnsupportedVersion)
            || [
                &left_out.unknown_items,
                &left_out.unknown_secrets,
                &left_out.unknown_kinds,
            ]
            .into_iter()
            .any(|names| !names.is_empty());
        if self.files.is_some() {
            imported.left_out += left_out.files;
            imported.needs_update |= !left_out.unknown_roles.is_empty();
        }
        Ok(imported)
    }

    async fn read(&mut self) -> Result<()> {
        let read = self.read_entries().await;
        if let (Err(_), Some(files)) = (&read, &mut self.files) {
            // Those that are whole need not come again the next time.
            let _ = files.put().await;
        }
        read
    }

    async fn read_entries(&mut self) -> Result<()> {
        while self.stopped.is_none() {
            match self.reader.next_entry() {
                Ok(None) => return Ok(()),
                Ok(Some(Entry::End)) => {}
                Ok(Some(Entry::Front(front))) => self.front(&front).await?,
                Ok(Some(Entry::RoomKey(room_key))) => self.room_key(room_key).await?,
                Ok(Some(Entry::Archive(kind, line))) => self.line(kind, line).await?,
                Ok(Some(Entry::File(file))) => self.file(*file).await?,
                Ok(Some(Entry::Piece(bytes))) => {
                    if let Some(files) = &mut self.files {
                        files.piece(&bytes).await.map_err(at_a_file)?;
                    }
                }
                Err(_) if self.accept_damaged && self.reader.has_begun() => self.stopped = Some(Stopped::Damaged),
                Err(error) => return Err(failed(&self.reader, error)),
            }
        }
        Ok(())
    }

    async fn front(&mut self, front: &Front) -> Result<()> {
        let Some(account) = &mut self.account else {
            return Ok(());
        };
        // Found out again: the key may have been replaced since the user was
        // asked.
        let origin = if account.of_old_phone {
            account.identity.origin_from_old_phone(front).await?
        } else {
            account.identity.backup_origin(front).await?
        };
        if origin == Origin::Unknown || origin != account.origin {
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::NOT_OWN,
                "the backup cannot be imported into this account",
            ));
        }
        account.created = front.created;
        if account.origin == Origin::Own {
            let taken = account.identity.import_keys(front).await?;
            self.imported.needs_update |= taken == KeysTaken::UpdateNeeded;
        }
        Ok(())
    }

    async fn room_key(&mut self, room_key: JsonObject) -> Result<()> {
        if self.account.is_none() {
            return Ok(());
        }
        self.batch.room_keys.push(Json::Object(room_key));
        self.write_when_full().await
    }

    async fn line(&mut self, kind: LineKind, line: JsonObject) -> Result<()> {
        self.in_archive = true;
        let Some(row) = from_line(kind, line) else {
            self.imported.left_out += 1;
            return Ok(());
        };
        let origin = self.account.as_ref().map(|account| account.origin);
        let own = origin == Some(Origin::Own);
        let row = match (origin, row) {
            (None, row) if !is_to_be_read(&row) => return Ok(()),
            (Some(Origin::Own) | None, row) => row,
            (_, ArchiveRow::Setting { .. } | ArchiveRow::Record { .. }) => return Ok(()),
            (_, ArchiveRow::Conversation(record)) => {
                // Whom messages go to stands in there.
                let data = Json::Object(Map::new());
                ArchiveRow::Conversation(ConversationRecord { data, ..record })
            }
            (_, row) => row,
        };
        if !row.is_carried() {
            self.imported.left_out += 1;
            return Ok(());
        }
        if matches!(row, ArchiveRow::Conversation(_)) {
            // Every record comes before the first of them. So no chat is here
            // before what is remembered about the contact in it.
            self.write_contacts().await?;
        }
        match (row, &mut self.account) {
            (ArchiveRow::Message(mut message), account) => {
                if account.is_some() && !own && !message.mark_from_old_backup() {
                    self.imported.left_out += 1;
                    return Ok(());
                }
                self.batch.messages.push(message);
            }
            (ArchiveRow::Record { module, key, value }, Some(account)) if module == provider::MODULE => {
                account.contacts.push((key, value));
                return Ok(());
            }
            (row, Some(_)) if own && is_of_direct_chats(&row) => self.batch.direct_chats.push(row),
            (row, _) => self.batch.archive.push(row),
        }
        self.write_when_full().await
    }

    async fn write_when_full(&mut self) -> Result<()> {
        self.batch.bytes += self.reader.line_bytes();
        if self.batch.is_full() {
            self.write().await
        } else {
            Ok(())
        }
    }

    /// Writes what waits. A conversation comes before its messages in the
    /// backup, so what is not a message can go first.
    async fn write(&mut self) -> Result<()> {
        let batch = std::mem::take(&mut self.batch);
        if !batch.room_keys.is_empty()
            && let Some(account) = &self.account
        {
            let all = batch.room_keys.len() as u64;
            let taken = account.identity.import_room_keys(batch.room_keys).await?;
            self.imported.room_keys += all - taken.unreadable;
            self.imported.left_out += taken.unreadable;
        }
        if !batch.direct_chats.is_empty()
            && let Some(account) = &self.account
        {
            let taken = account.direct_chats.import(batch.direct_chats, account.from).await?;
            self.imported.left_out += taken.skipped;
            self.imported.unsent += taken.unsent;
        }
        if !batch.archive.is_empty() {
            self.imported.left_out += self.archive.import(batch.archive).await?.skipped;
        }
        if !batch.messages.is_empty() {
            self.write_messages(batch.messages).await?;
        }
        Ok(())
    }

    async fn write_messages(&mut self, messages: Vec<MessageRecord>) -> Result<()> {
        // One that stands for those that are missing in a channel is none.
        let is_message = |message: &&MessageRecord| message.marks().gap.is_none();
        let mut all = 0_u64;
        let mut conversations: Vec<ConversationId> = Vec::new();
        for message in messages.iter().filter(is_message) {
            all += 1;
            if conversations.last() != Some(&message.conversation) {
                conversations.push(message.conversation.clone());
            }
        }
        let rows = messages.into_iter().map(ArchiveRow::Message).collect();
        let skipped = self.archive.import(rows).await?.skipped;
        self.imported.messages += all.saturating_sub(skipped);
        self.imported.left_out += skipped;
        for conversation in conversations {
            // The messages of one that a module did not take have no place.
            let is_new = self.last.as_ref() != Some(&conversation);
            if is_new && (skipped == 0 || self.archive.conversation(&conversation).await?.is_some()) {
                self.imported.conversations += 1;
            }
            self.last = Some(conversation);
        }
        Ok(())
    }

    async fn file(&mut self, file: FileItem) -> Result<()> {
        if !std::mem::replace(&mut self.in_files, true) {
            // Its message has to be here.
            self.write_contacts().await?;
            self.write().await?;
        }
        match &mut self.files {
            Some(files) => files.begin(file).await.map_err(at_a_file)?,
            None => self.stopped = Some(Stopped::Enough),
        }
        Ok(())
    }

    /// Writes what the backup remembers about contacts, as far as it came.
    async fn write_contacts(&mut self) -> Result<()> {
        if let Some(account) = &mut self.account
            && !account.contacts.is_empty()
        {
            let contacts = std::mem::take(&mut account.contacts);
            self.imported.left_out += account.identity.import_contacts(contacts, account.created).await?;
        }
        Ok(())
    }
}

/// What to say of an `error` with one of the files. They come last, so a phone
/// that has no space for it has everything but files.
fn at_a_file(error: UsirError) -> UsirError {
    if error.code != archive::codes::STORAGE_FULL {
        return error;
    }
    let text = "the phone has no space for all files of the backup";
    UsirError::new(ErrorKind::Conflict, codes::FILES_DO_NOT_FIT, text)
}

/// Whether the module of the direct chats takes `row` in.
fn is_of_direct_chats(row: &ArchiveRow) -> bool {
    match row {
        ArchiveRow::Record { module, .. } => module == DIRECT_CHATS,
        ArchiveRow::Conversation(record) => record.kind == ConversationKind::Direct,
        ArchiveRow::Setting { .. } | ArchiveRow::Unread { .. } | ArchiveRow::Message(_) => false,
    }
}

impl fmt::Debug for Import {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Import({:?})", self.imported)
    }
}
