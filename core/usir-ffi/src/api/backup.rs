// SPDX-License-Identifier: AGPL-3.0-only

//! [`BackupApi`]: Exporting and importing backup files, opening one as a read-only archive, face-to-face migration, restoring from the server, and exporting contacts and communities.
//!
//! Defined and implemented by WP4, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # Moving to a new phone
//!
//! The user logs in on the new phone. The old one stays logged in until the
//! new one has taken the account over (`SessionPhase::TakeoverPending`), and
//! in between the messages come over in one of three ways:
//!
//! - from phone to phone: the new phone shows a QR code
//!   ([`BackupApi::receive_from_old_phone`]), which the old one scans on its
//!   own page (`UsirApp::open_link` with `LinkEntry::MigrationScan`,
//!   [`BackupApi::send_to_new_phone`]). Everything comes along;
//! - with a backup file: exported on the old phone
//!   ([`BackupApi::export_backup`]) and imported on the new one
//!   ([`BackupApi::open_backup`]). Everything up to the export comes along;
//! - from the server ([`BackupApi::restore_from_server`]): what the servers
//!   still keep of communities and of private messages that went through
//!   them. Messages that went from phone to phone were never there, which
//!   the app says before the user chooses.
//!
//! The core library keeps the takeover from timing out while one of these
//! runs.
//!
//! # Files
//!
//! A `path` names a file that the core library can open itself: the app
//! copies what the user picked in the system's file dialog into its cache
//! directory first, and hands on from there what it exported. It deletes
//! those copies when it is done with them, as well as what is left of them
//! at the next start.
//!
//! # Error codes
//!
//! Besides those of every module (`USIR_CLIENT_*`) and those in
//! [`crate::api::security`]:
//!
//! - `USIR_BACKUP_NOT_A_BACKUP` (`InvalidInput`): this is no backup file of
//!   this app.
//! - `USIR_BACKUP_WRONG_PASSWORD` (`InvalidInput`): the password is wrong.
//!   A file whose first bytes were changed looks the same.
//! - `USIR_BACKUP_DAMAGED` (`InvalidInput`): the file is not complete, it
//!   was changed, or from some point on it is not as this app writes them.
//!   What comes before that point is good.
//! - `USIR_BACKUP_MALFORMED` (`InvalidInput`): the password fits, and the
//!   file does not begin as this app writes them: nothing in it can be used.
//! - `USIR_BACKUP_NEWER_FORMAT` (`Unsupported`): a newer version of the app
//!   wrote it. The app asks the user to update.
//! - `USIR_BACKUP_NO_MEMORY` (`Unavailable`): this phone does not have the
//!   memory right now that a password takes, on opening a file as well as on
//!   writing one. The app asks the user to close other apps and to try
//!   again.
//! - `USIR_BACKUP_NOT_OWN` (`Forbidden`): the file cannot be imported here,
//!   only read ([`BackupOrigin::Unknown`]), or not before the app has asked
//!   again whose it is ([`BackupOrigin::NotChecked`]).
//! - `USIR_BACKUP_NO_KEY` (`NotFound`): the file holds no key of a key
//!   identity.
//! - `USIR_BACKUP_FILES_DO_NOT_FIT` (`Conflict`): this phone has no space for
//!   all pictures, voice messages and files that come with an import or from
//!   the old phone. Everything else is here, and some of them. The user makes
//!   some space and starts once more, which brings only what is missing, or
//!   leaves it at that. It is also the error of an export that would fit
//!   without them. When there is no space for the messages either, it is
//!   `USIR_ARCHIVE_STORAGE_FULL`.
//! - `USIR_BACKUP_MIGRATION_OTHER_PHONE` (`Conflict`): the QR code is not
//!   of the phone that is taking this account over right now. The app shows
//!   which account and phone it is, and nothing is sent.
//! - `USIR_BACKUP_MIGRATION_NOT_NEARBY` (`Network`): the two phones do not
//!   reach each other. The app asks the user to connect both to the same
//!   Wi-Fi.
//! - `USIR_BACKUP_MIGRATION_REFUSED` (`Conflict`): the phone on the other
//!   end is not this account's old phone, or somebody used up three QR codes
//!   before it, or the digits were wrong three times. Nothing was taken
//!   over. The app warns: somebody else may have connected in its place.
//! - `USIR_BACKUP_MIGRATION_INTERRUPTED` (`Network`): the phones lost each
//!   other, or one of them could not go on, for example because the system
//!   suspended the app there. The old phone goes on as before. What came
//!   over so far stays on the new one, and the app offers to move again,
//!   which takes only what is missing.
//!
//! Restoring from the server passes on what opening the copy of the keys
//! gives:
//!
//! - `USIR_MATRIX_RECOVERY_DISABLED` (`Conflict`): the account has set up
//!   neither a recovery key nor a recovery password.
//! - `USIR_MATRIX_RECOVERY_PARAMS_REJECTED` (`Conflict`): the server
//!   describes the copy in a way that this app never writes, and it does
//!   not try to open it. For the user it is as if there were none.
//! - `USIR_MATRIX_RECOVERY_KEY_MALFORMED` (`InvalidInput`): the account has
//!   a recovery key, and the text is none: a character is wrong or missing.
//! - `USIR_MATRIX_RECOVERY_SECRET_WRONG` (`InvalidInput`): it is not the
//!   account's present recovery key or password.
//! - `USIR_MATRIX_RECOVERY_INCOMPLETE` (`Conflict`): it opens the copy, and
//!   the encryption identity is not in it. With a key identity, whose user
//!   types nothing, it stands for all of the above as well. The old phone or
//!   a backup file can still help, else `SecurityApi::reset_identity`.
//! - `USIR_MATRIX_CROSS_SIGNING_MISMATCH` (`Conflict`): the copy holds
//!   another encryption identity than the server shows for the account. The
//!   app warns as for `SecurityAlert::IdentityReplaced`.
//!
//! The functions with a stream never fail.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use flutter_rust_bridge::frb;
use futures::FutureExt;
use usir_core::backup_files::{self, FileArchive, Progress, Stage};
use usir_security::backup::origin::Origin;
use usir_security::stored_key::StoredKey;
use usir_types::{ConversationId, DeviceId, UsirError};
use zeroize::Zeroizing;

use crate::api::conversation::Conversation;
use crate::api::task::{TaskHandle, TaskProgress};
use crate::backup::migration::Moving;
use crate::backup::{self, Given, lock, new_password, steps};
use crate::conversation::archived;
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::task::cancelled_error;

/// What a backup file is, once the password has opened it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupInfo {
    /// The account it is of. The app shows it before anything else happens
    /// with the file.
    pub user_id: String,
    /// When it was exported, milliseconds since the Unix epoch.
    pub created_at_ms: i64,
    /// It is a key file: it holds the key of a key identity and no
    /// messages.
    pub key_file: bool,
    /// Who wrote it, and so what can be imported from it here and now;
    /// after [`BackupFile::log_in`] it is another one.
    pub origin: BackupOrigin,
    /// Whether [`BackupFile::log_in`] can log in with it: it holds the key
    /// of a key identity, and this phone has no account, or only what is
    /// left of that one: its messages, where its login has ended
    /// (`SessionPhase::ReadOnly`), or an archive that nobody can read any
    /// more (`SessionPhase::ArchiveUnavailable`, unless a newer version of
    /// the app wrote it).
    pub can_log_in: bool,
}

/// Who wrote a backup file, as far as this phone can tell. Neither the
/// password nor the account it names proves that: whoever writes a file
/// chooses both. Only the keys in it do, which nobody else has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupOrigin {
    /// The user: it holds the keys of the account that is logged in, which a
    /// suspended one still is. Everything can be imported.
    Own,
    /// It holds a key that this key identity has replaced. The user may have
    /// written it, or somebody who got hold of that key. Only messages can
    /// be imported, and they stay marked as unproven.
    BeforeKeyReplacement,
    /// Nobody can tell: it is of another account, no account is logged in, or
    /// it does not hold the keys of this one, as after the encryption identity
    /// was reset. It can only be read.
    Unknown,
    /// It is of the account that is logged in, and nobody has told yet whether
    /// it holds the keys of that one: the server that knows them did not
    /// answer, or the user has logged in since the file was opened. It can be
    /// read, and the app offers to ask again ([`BackupFile::check_origin`]).
    NotChecked,
}

/// What came over, or went out, in a [`TransferTask`] or a [`Migration`].
/// The app shows it when it is done, and says so where something is
/// missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferReport {
    /// The chats and channels with messages in it. When restoring from the
    /// server the messages come later, those of private chats by themselves
    /// and those of channels as the app opens them; this is 0 then, and so is
    /// `messages`.
    pub conversations: u32,
    /// The messages.
    pub messages: u32,
    /// The keys that open earlier messages on the server. When restoring
    /// from there, only those that this phone did not have yet: once the
    /// user has verified it with the old phone, that sends some by itself.
    pub message_keys: u32,
    /// The pictures, voice messages and files of the messages, as many as the
    /// old phone had itself: what it never fetched, the new one can still
    /// fetch from the server. A picture of which there is only the small
    /// preview does not count. When restoring from the server this is 0; the
    /// app fetches them as the user looks at them.
    pub files: u32,
    /// Entries that could not be read, or on exporting could not be
    /// written, files among them. Everything else is there.
    pub left_out: u32,
    /// It held things that this version of the app does not know. The app
    /// asks the user to update it and to import the file once more.
    pub needs_update: bool,
    /// Messages of private chats that were still waiting to be sent when the
    /// file was written. They wait in their chats until the user sends or
    /// deletes them there: they may be out of date, or have gone out from
    /// the old phone since. From phone to phone these are only the ones that
    /// waited for the user on the old phone, too. What that one was still
    /// about to send, the new one sends by itself. Messages of channels that
    /// had not been sent wait in their channels in either case, and are not
    /// counted here.
    pub unsent: u32,
    /// Only when restoring from the server: it has no backup of the message
    /// keys that this phone can open, so earlier encrypted messages stay
    /// unreadable.
    pub no_message_keys: bool,
}

/// An export, an import or a restore, a task of `crate::api::task` with a
/// result.
#[frb(opaque)]
pub struct TransferTask {
    task: TaskHandle,
    report: Given<TransferReport>,
}

impl TransferTask {
    /// How far it is: the latest progress first, then every update until
    /// the task ends, when the stream closes. `done` and `total` count
    /// bytes of the file; an export knows the total only once it is at the
    /// files, and then only about. Restoring from the server counts nothing,
    /// and `done` stays 0. `stage` is
    ///
    /// - `check`: reading the file through once, before anything of it is
    ///   imported;
    /// - `keys`: the encryption identity and the keys of the messages;
    /// - `messages`: the messages and everything else but the files;
    /// - `files`: the pictures, voice messages and files, only when there are
    ///   any. They come last, one after the other.
    pub fn progress(&self, sink: StreamSink<TaskProgress>) -> Result<(), UsirError> {
        self.task.progress(sink)
    }

    /// Asks it to stop; it then ends with `ErrorKind::Cancelled`. A file
    /// half written is removed. What was imported stays, and importing the
    /// same file again takes only what is missing. In the stage `files` all
    /// messages are there already.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.task.cancel().await
    }

    /// Waits until it ends and gives what came over.
    pub async fn wait(&self) -> Result<TransferReport, UsirError> {
        self.task.wait().await?;
        let report = lock(&self.report).clone();
        report.ok_or_else(|| UsirError::internal("the task ended without a report"))
    }
}

/// A backup file that its password has opened. The password is not needed
/// again while the app keeps this object; the file has to stay where it is.
#[frb(opaque)]
pub struct BackupFile {
    core: Arc<Core>,
    file: Arc<backup_files::BackupFile>,
    /// Who wrote it, as the phone could tell with this login.
    origin: Mutex<Option<(DeviceId, Origin)>>,
}

impl BackupFile {
    /// What the file is, as things stand now.
    #[frb(sync)]
    pub fn info(&self) -> BackupInfo {
        let now = self.core.account.state();
        let front = self.file.front();
        let is_here = now.account.is_some_and(|known| known.user_id == front.user_id);
        let login = now.login.filter(|_| is_here).map(|login| login.device_id);
        let origin = match (login, &*lock(&self.origin)) {
            (None, _) => BackupOrigin::Unknown,
            (Some(login), Some((device, origin))) if *device == login => (*origin).into(),
            (Some(_), _) => BackupOrigin::NotChecked,
        };
        BackupInfo {
            user_id: front.user_id.to_string(),
            created_at_ms: front.created.as_millis(),
            key_file: self.file.is_key_file(),
            origin,
            can_log_in: front.identity.is_some() && self.core.account.is_open_to_key_of(&front.user_id),
        }
    }

    /// Logs in to the key identity in the file ([`BackupInfo::can_log_in`]),
    /// as `AuthApi::log_in_with_mnemonic` does, on the server the account
    /// is on. The app first shows the account and warns: whoever gave the
    /// user this file can read everything they write in that account. After
    /// it, the app offers to import the rest of the file, if there is more
    /// in it. The messages of the account that are on this phone go on where
    /// they stopped.
    ///
    /// Fails like `AuthApi::log_in_with_mnemonic`, and with
    /// `USIR_BACKUP_NO_KEY` when there is no key in it.
    pub async fn log_in(&self) -> Result<(), UsirError> {
        let key = StoredKey::from_backup(self.file.front())?;
        self.core.logins.log_in_with_key(key).await?;
        let login = self.core.account.state().login;
        *lock(&self.origin) = login.map(|login| (login.device_id, Origin::Own));
        Ok(())
    }

    /// Asks again who wrote the file, which [`Self::info`] says afterwards: for
    /// [`BackupOrigin::NotChecked`]. Fails when nobody can tell now either, with
    /// `Network` when the server does not answer.
    pub async fn check_origin(&self) -> Result<(), UsirError> {
        let origin = self.core.online.backup_origin(self.file.front()).await?;
        *lock(&self.origin) = Some(origin);
        Ok(())
    }

    /// Imports the file into the account that is logged in. What this phone
    /// has already stays as it is; the file adds what is missing. So it is
    /// with contacts: whom the user confirmed or verified on this phone
    /// stays that way, and what they decided on the old one is added. A
    /// contact that turns out to have changed since then asks for
    /// confirmation as usual.
    ///
    /// The app first shows the account and the date, says what
    /// [`BackupInfo::origin`] lets in, and asks. It adds that only files the
    /// user exported themselves belong here, and that one whose password
    /// somebody told them can only be read. Fails with
    /// `USIR_BACKUP_NOT_OWN` for [`BackupOrigin::Unknown`] and
    /// [`BackupOrigin::NotChecked`], and the task ends with it when the origin
    /// is no longer the one that [`Self::info`] gave, for example because the
    /// key was replaced in between.
    ///
    /// The task reads the file through before it imports anything. When it
    /// is damaged the task ends with `USIR_BACKUP_DAMAGED`; the app then asks
    /// whether to import what is still good, and calls this again with
    /// `accept_damaged`.
    ///
    /// When the phone has no space left for the files, the task ends with
    /// `USIR_BACKUP_FILES_DO_NOT_FIT`, and leaves some for the app to go on with.
    ///
    /// While the file comes in, everything else of the account rests: nothing
    /// is sent or received, what the app shows stays as it is, and whatever
    /// needs the server fails with `USIR_CLIENT_CLOSED`. So the app keeps the
    /// user on the page. Afterwards everything goes on, with what came in. The
    /// task ends with `USIR_CLIENT_CLOSED` as well when the login ends.
    pub async fn import_into_account(&self, accept_damaged: bool) -> Result<TransferTask, UsirError> {
        let agreed = lock(&self.origin).clone();
        let file = Arc::clone(&self.file);
        let import = self.core.online.for_import(file, agreed, accept_damaged)?;
        let (task, report) = backup::run(&self.core, move |reporter| {
            async move {
                tokio::select! {
                    biased;
                    () = reporter.cancelled() => Err(cancelled_error()),
                    imported = import.run(steps(reporter)) => imported.map(Into::into),
                }
            }
            .boxed()
        });
        Ok(TransferTask { task, report })
    }

    /// Opens the file as an archive that can only be read, whosever it is
    /// and with or without an account on this phone. Nothing in it reaches
    /// the account, and nothing goes to the network. Of a file that is
    /// damaged it has what comes before the damage
    /// ([`ReadOnlyArchive::missing`]). Many messages take a while; the task
    /// gives the archive.
    ///
    /// The pictures, voice messages and files stay in the file, which is open
    /// as long as the archive is. The app can delete its copy as soon as the
    /// task has ended, and the space that it takes is free once the archive is
    /// gone.
    pub async fn open_read_only(&self) -> Result<ReadOnlyTask, UsirError> {
        let (file, rng) = (Arc::clone(&self.file), Arc::clone(&self.core.rng));
        let cache_dir = PathBuf::from(&self.core.host.cache_dir);
        let (task, contents) = backup::run(&self.core, move |reporter| {
            async move { file.read(&cache_dir, rng, steps(reporter)).await }.boxed()
        });
        Ok(ReadOnlyTask {
            core: Arc::clone(&self.core),
            info: self.info(),
            task,
            contents,
        })
    }
}

/// Opening a backup file to read it, a task of `crate::api::task` with a
/// result.
#[frb(opaque)]
pub struct ReadOnlyTask {
    core: Arc<Core>,
    info: BackupInfo,
    task: TaskHandle,
    contents: Given<FileArchive>,
}

impl ReadOnlyTask {
    /// How far it is, as with [`TransferTask::progress`]; `stage` is
    /// `messages`, and `files` while it looks where they are.
    pub fn progress(&self, sink: StreamSink<TaskProgress>) -> Result<(), UsirError> {
        self.task.progress(sink)
    }

    /// Asks it to stop; it then ends with `ErrorKind::Cancelled`.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.task.cancel().await
    }

    /// Waits until it ends and gives the archive, once:
    /// `USIR_CLIENT_NOT_FOUND` after that.
    pub async fn wait(&self) -> Result<ReadOnlyArchive, UsirError> {
        self.task.wait().await?;
        let contents = lock(&self.contents).take();
        let contents = contents.ok_or_else(|| UsirError::not_found("the archive was handed out already"))?;
        Ok(ReadOnlyArchive {
            core: Arc::clone(&self.core),
            info: self.info.clone(),
            contents: Arc::new(contents),
        })
    }
}

/// What a backup file has, or had, and its [`ReadOnlyArchive`] does not. The
/// app says so above the conversations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingParts {
    /// The file is damaged. What comes after the damage is not here: pictures,
    /// voice messages and files, the latest messages of one conversation, or
    /// whole conversations. A picture that is damaged itself fails when the
    /// app wants to show it.
    pub damaged: bool,
    /// Entries that could not be read, files among them.
    pub left_out: u32,
    /// There are things in it that this version of the app does not know. The
    /// app asks the user to update it and to open the file once more.
    pub needs_update: bool,
}

/// A chat or a channel in a [`ReadOnlyArchive`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedConversation {
    /// Opaque, for [`ReadOnlyArchive::open_conversation`].
    pub conversation_id: String,
    /// What it was.
    pub kind: ArchivedKind,
    /// The name it had, the peer's or the channel's.
    pub name: Option<String>,
    /// The community of a channel, by name.
    pub community_name: Option<String>,
    /// The latest message, milliseconds since the Unix epoch.
    pub last_activity_at_ms: Option<i64>,
}

/// What an [`ArchivedConversation`] was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchivedKind {
    /// A private chat.
    Chat,
    /// A channel of a community.
    Channel,
}

/// A backup file opened to be read, apart from the account on this phone.
/// It is gone when the app drops this object, and what it took on this
/// phone's storage is freed.
#[frb(opaque)]
pub struct ReadOnlyArchive {
    core: Arc<Core>,
    info: BackupInfo,
    contents: Arc<FileArchive>,
}

impl ReadOnlyArchive {
    /// What file it is from. The app shows on every page that this is an
    /// archive, whose account and from when: what it says proves nothing
    /// about who wrote a message.
    #[frb(sync)]
    pub fn info(&self) -> BackupInfo {
        self.info.clone()
    }

    /// What of the file is not in it.
    #[frb(sync)]
    pub fn missing(&self) -> MissingParts {
        self.contents.imported().into()
    }

    /// Everything in it, the one with the latest activity first; empty for
    /// a key file. Channels without a message are not among them.
    pub async fn conversations(&self) -> Result<Vec<ArchivedConversation>, UsirError> {
        let (archive, user) = (self.contents.archive(), self.contents.user_id());
        backup::conversations(&**archive, user, self.core.clock.now()).await
    }

    /// A conversation in it. It shows messages like any other, fetches
    /// nothing, and everything that sends or changes something fails with
    /// `USIR_CLIENT_UNSUPPORTED`. The attachments that the file has are
    /// `AttachmentState::Local`, and the others `AttachmentState::Gone`. It
    /// has no pictures of the members. Fails with `USIR_CLIENT_NOT_FOUND` for
    /// one that is not in it.
    pub async fn open_conversation(&self, conversation_id: String) -> Result<Conversation, UsirError> {
        let id = ConversationId::new(conversation_id);
        let backend = archived::open(&self.core, &self.contents, id).await?;
        Ok(Conversation::new(Arc::clone(&self.core), backend))
    }

    /// Writes the messages, and `with_files` also their pictures, voice
    /// messages and files, to the new backup file `path` with a password of
    /// its own, for example because the first one was forgotten somewhere.
    /// The app says that the new file, too, can only be read, and that the
    /// user must not delete the original: only that one can be imported.
    ///
    /// Fails with `USIR_SECURITY_PASSWORD_WEAK`. The task ends as that of
    /// [`BackupApi::export_backup`] when the phone has no space for the file.
    pub async fn export_again(
        &self,
        path: String,
        password: String,
        with_files: bool,
    ) -> Result<TransferTask, UsirError> {
        let password = new_password(password)?;
        let (contents, rng) = (Arc::clone(&self.contents), Arc::clone(&self.core.rng));
        let (task, report) = backup::run(&self.core, move |reporter| {
            async move {
                let front = contents.front();
                let rest = |writer| match contents.export(writer) {
                    export if with_files => export,
                    export => export.without_files(),
                };
                let written = backup_files::write(path.into(), front, password, rng, rest, steps(reporter));
                written.await.map(Into::into)
            }
            .boxed()
        });
        Ok(TransferTask { task, report })
    }
}

/// The QR code that the new phone shows ([`MigrationState::ShowQrCode`]).
/// `content` holds a secret, so the page cannot be captured, and the app
/// writes it nowhere, not to a log either.
#[derive(Clone, PartialEq, Eq)]
pub struct MigrationQrCode {
    /// The content of the QR code.
    pub content: String,
    /// This phone's identifier, which the old phone shows as well, for the
    /// user to compare.
    pub device_id: String,
    /// When a new one takes its place, milliseconds since the Unix epoch.
    pub expires_at_ms: i64,
}

// By hand, so that no log shows the secret.
impl fmt::Debug for MigrationQrCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MigrationQrCode")
            .field("device_id", &self.device_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish_non_exhaustive()
    }
}

/// Where moving from phone to phone stands, on either of the two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationState {
    /// The new phone shows this QR code for the old one to scan. A new one
    /// comes when this one expires, and after somebody else used it up.
    ShowQrCode {
        /// The QR code.
        code: MigrationQrCode,
    },
    /// The two phones are connecting.
    Connecting,
    /// On the old phone, only with a regular account: it shows these six
    /// digits, for the user to type on the new one.
    ShowNumbers {
        /// The digits.
        digits: String,
    },
    /// On the new phone, only with a regular account: the user types the six
    /// digits that the old phone shows ([`Migration::enter_numbers`]). This
    /// phone shows none. When the old phone shows none either, somebody else
    /// has connected in its place: the app says so, and to cancel then.
    EnterNumbers,
    /// The data is on its way.
    Transferring {
        /// How far it is, as with [`TransferTask::progress`].
        progress: TaskProgress,
    },
    /// Done. The new phone can now take the account over, which logs the
    /// old one out.
    Done {
        /// What came over.
        report: TransferReport,
    },
    /// Ended without a result. What came over so far stays on the new
    /// phone, and moving again takes only what is missing.
    Failed {
        /// Why; `ErrorKind::Cancelled` when the user stopped it on either
        /// phone. When the new phone has no space for everything, only that
        /// one says so; for the old one it is interrupted.
        error: UsirError,
    },
}

/// Moving everything from the old phone to the new one, side by side in the
/// same network. The app keeps both phones awake and in the foreground
/// while it runs, and cancels it ([`Self::cancel`]) when the user leaves the
/// page. Dropping this object cancels it too, but in Dart that happens only
/// at some later time, and a QR code would stay valid until then.
#[frb(opaque)]
pub struct Migration {
    core: Arc<Core>,
    moving: Moving,
}

impl Migration {
    /// Where it stands: the current state first, then every change; on the
    /// new phone it begins with the QR code, as soon as there is one. Ends
    /// after [`MigrationState::Done`] or [`MigrationState::Failed`].
    pub fn states(&self, sink: StreamSink<MigrationState>) -> Result<(), UsirError> {
        self.core.forward(self.moving.states(), sink);
        Ok(())
    }

    /// The digits that the user typed; anything between them is left out.
    /// `true`: they are right, and it goes on. `false`: they are not, and the
    /// user can try again. With the third wrong ones it ends, and nothing is
    /// taken over ([`MigrationState::Failed`] with
    /// `USIR_BACKUP_MIGRATION_REFUSED`).
    ///
    /// Fails with `USIR_CLIENT_INVALID_INPUT` when they are not six digits,
    /// which is no try, or when none are asked for
    /// ([`MigrationState::EnterNumbers`]).
    pub async fn enter_numbers(&self, digits: String) -> Result<bool, UsirError> {
        self.moving.enter_numbers(&digits)
    }

    /// Stops it on both phones. Does nothing once it has ended.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.moving.cancel();
        Ok(())
    }
}

/// What the text of [`BackupApi::export_contacts`] says around the names and
/// links, in the language that the app is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactsWords {
    /// Comes first: what this is, when it was written, and what the links are
    /// good for.
    pub title: String,
    /// The heading above the contacts.
    pub contacts: String,
    /// The heading above the communities.
    pub communities: String,
}

/// What [`BackupApi::export_contacts`] wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactsReport {
    /// Contacts in the file.
    pub contacts: u32,
    /// Communities in the file.
    pub communities: u32,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct BackupApi {
    core: Arc<Core>,
}

impl BackupApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// Writes everything of this account to the new backup file `path`,
    /// encrypted with `password`: messages, chats, settings and keys, and
    /// `with_files` also the pictures, voice messages and files that are on
    /// this phone. The app says that
    ///
    /// - whoever has the file and the password can log in as the user, so
    ///   both are for nobody else;
    /// - exporting again with another password does not help once the
    ///   password got out: the user then replaces the key, or with a regular
    ///   account starts over with a new encryption identity
    ///   (`SecurityApi::reset_identity`), and deletes the old file;
    /// - the file can later only be read, when that is so
    ///   ([`Self::backup_has_keys`]).
    ///
    /// It does not put the account ID into the file's name.
    ///
    /// Asks no server, so it also works while the account can only be read
    /// (`SessionPhase::ReadOnly`), for example after it was logged out or
    /// deactivated, or when its server is gone.
    ///
    /// Fails with `USIR_SECURITY_PASSWORD_WEAK`, and with
    /// `USIR_MATRIX_KEY_ROTATION_UNDER_WAY` until the key is replaced. The task
    /// ends with `USIR_BACKUP_FILES_DO_NOT_FIT` when the phone has no space for
    /// the pictures, voice messages and files, which take about as much again:
    /// the app then offers to export without them.
    pub async fn export_backup(
        &self,
        path: String,
        password: String,
        with_files: bool,
    ) -> Result<TransferTask, UsirError> {
        let password = new_password(password)?;
        let (backup, rng) = (self.core.online.for_backup().await?, Arc::clone(&self.core.rng));
        let backup = if with_files { backup } else { backup.without_files() };
        let (task, report) = backup::run(&self.core, move |reporter| {
            async move {
                let written = backup.write(path.into(), password, rng, steps(reporter));
                written.await.map(Into::into)
            }
            .boxed()
        });
        Ok(TransferTask { task, report })
    }

    /// Whether a file that [`Self::export_backup`] writes now holds the keys of
    /// the account, for as long as neither the session nor the security of the
    /// account changes. One without them can later only be read: nobody can
    /// import it or log in with it. The app says so before, and why:
    ///
    /// - a regular account is not logged in here any more, and its keys went
    ///   with the login. The user better logs in again first;
    /// - this phone does not hold the encryption identity of a regular
    ///   account (`EncryptionState::NotHeld`): the user better brings that
    ///   back first. That of a new account comes on its own
    ///   (`EncryptionState::SettingUp`);
    /// - the key of a key identity is not on this phone any more, because the
    ///   user logged out, deleted the account or gave a takeover up, or
    ///   nobody can read it (`SecurityAlert::KeyUnreadable`).
    ///
    /// Asks no server. Fails as [`Self::export_backup`].
    pub async fn backup_has_keys(&self) -> Result<bool, UsirError> {
        self.core.online.backup_has_keys().await
    }

    /// Opens the backup file or key file `path`, with or without an account
    /// on this phone. Nothing is taken from it yet. Takes about a second.
    /// Fails with `USIR_BACKUP_NOT_A_BACKUP`, `USIR_BACKUP_WRONG_PASSWORD`,
    /// `USIR_BACKUP_DAMAGED`, `USIR_BACKUP_MALFORMED` and
    /// `USIR_BACKUP_NEWER_FORMAT`, and with `USIR_CLIENT_NOT_FOUND` when
    /// there is no such file. While this phone does not hold the encryption
    /// identity of the account that is logged in, it asks the server for it,
    /// to tell whose file it is. When that does not answer, the file opens all
    /// the same ([`BackupOrigin::NotChecked`]).
    pub async fn open_backup(&self, path: String, password: String) -> Result<BackupFile, UsirError> {
        let password = Zeroizing::new(password);
        let file = backup_files::BackupFile::open(path.into(), &password).await?;
        let origin = backup::origin(&self.core, file.front()).await;
        Ok(BackupFile {
            core: Arc::clone(&self.core),
            file: Arc::new(file),
            origin: Mutex::new(origin),
        })
    }

    /// On the new phone: waits for the old one, which scans the QR code this
    /// gives ([`MigrationState::ShowQrCode`]). Returns once the server knows
    /// this phone, which it does after the first sync: only then can it tell
    /// the old one which phone this is. Fails with `Network` when this phone
    /// does not reach it, and with `USIR_CLIENT_INVALID_INPUT` when the
    /// account is not being taken over by this phone
    /// (`SessionPhase::TakeoverPending`).
    ///
    /// While the data comes in, everything else of the account rests here, as
    /// with [`BackupFile::import_into_account`].
    pub async fn receive_from_old_phone(&self) -> Result<Migration, UsirError> {
        let moving = Moving::receive(&self.core).await?;
        Ok(Migration {
            core: Arc::clone(&self.core),
            moving,
        })
    }

    /// On the old phone: sends everything to the new one, whose QR code
    /// `link` the user scanned (`LinkTarget::Migration`). The app first says
    /// what goes, which is all messages and keys, and the identity itself,
    /// and shows the phone it goes to, which must be in the user's own
    /// hands. It adds that nobody else ever has a reason to have the user
    /// scan a code here, such as to call off a login: they want all of the
    /// messages. Then it asks. Fails with
    /// `USIR_BACKUP_MIGRATION_OTHER_PHONE`, and with `Network` when the server
    /// does not say which phone is taking the account over.
    ///
    /// While it runs everything else of the account rests on this phone, and
    /// once the new one has everything ([`MigrationState::Done`]) it goes on
    /// resting, whether the app keeps the [`Migration`] or not: what this
    /// phone sent or received now, the new one would never know of. The
    /// connection stays `Connecting`, and whatever needs the server fails
    /// with `USIR_CLIENT_CLOSED`. So the app has the user go on with the new
    /// phone. That ends when the new phone has the account, which logs this
    /// one out, or when it does not take it over any more: then everything
    /// goes on here within half a minute.
    pub async fn send_to_new_phone(&self, link: String) -> Result<Migration, UsirError> {
        let link = Zeroizing::new(link);
        let moving = Moving::send(&self.core, &link).await?;
        Ok(Migration {
            core: Arc::clone(&self.core),
            moving,
        })
    }

    /// Restores what the servers still have, on a phone that has just
    /// logged in. `secret` is the recovery key or the recovery password of a
    /// regular account as the user typed it; the core library tells them
    /// apart. `None` for a key identity, whose key is on this phone
    /// already, and once the old phone has verified this one
    /// (`SecurityApi::start_verification`).
    ///
    /// Once this returns, this phone holds the encryption identity, whatever
    /// becomes of the task, which only fetches the message keys. When that
    /// fails or the user stops it, the app can call this again without
    /// `secret`; if it does not, this phone fetches them by itself once it
    /// has the account. What the server does not have of the account, such as
    /// a backup of the message keys, is set up anew under the same `secret`.
    ///
    /// The app says before that this phone will not know whom the user had
    /// confirmed or verified in person: private chats ask again, one by one.
    /// Only a backup file and the old phone bring that along.
    ///
    /// Fails with the `USIR_MATRIX_*` codes of the module documentation, and
    /// with `USIR_SECURITY_CROSS_SIGNING_NOT_HELD` without `secret` when this
    /// phone does not hold the encryption identity.
    pub async fn restore_from_server(&self, secret: Option<String>) -> Result<TransferTask, UsirError> {
        let secret = secret.map(Zeroizing::new);
        let typed = secret.as_ref().map(|secret| secret.as_str());
        let room_keys = self.core.online.restore_from_server(typed).await?;
        let (task, report) = backup::run(&self.core, move |reporter| {
            async move {
                let begun = Progress {
                    stage: Stage::Keys,
                    done: 0,
                    total: None,
                };
                reporter.progress(begun.into());
                tokio::select! {
                    biased;
                    () = reporter.cancelled() => Err(cancelled_error()),
                    fetched = room_keys => fetched.map(backup::restored),
                }
            }
            .boxed()
        });
        Ok(TransferTask { task, report })
    }

    /// Writes the user's contacts and communities to the new file `path` as
    /// text that anyone can read (`contracts/formats/contacts.md`), for the day
    /// when the account or its server is gone: the name and a link of each,
    /// between the `words` of the app. The file is not encrypted, which the app
    /// says first. Asks no server, and works while the account can only be
    /// read, as [`Self::export_backup`] does.
    ///
    /// A contact is whoever the user has a private chat with, or has asked for
    /// one, and has not blocked. Whoever still waits for the user's answer is
    /// none. Nor is a member of a community who has not accepted the user's
    /// request, whose account ID the app does not show either.
    ///
    /// Fails with `USIR_CLIENT_NO_SESSION` when there is no account here.
    pub async fn export_contacts(&self, path: String, words: ContactsWords) -> Result<ContactsReport, UsirError> {
        let written = self.core.online.write_contacts(path.into(), words.into());
        Ok(written.await?.into())
    }
}
