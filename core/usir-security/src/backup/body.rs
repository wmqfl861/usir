// SPDX-License-Identifier: AGPL-3.0-only

//! The items of a backup: the manifest, the identity's seed and chain, the
//! secrets, room keys, the archive and the files of its messages.
//!
//! What stands in the wrong place, a manifest that cannot be read and a tar
//! file that is not as the format says stop a reader. Anything else that it
//! cannot read costs only itself, because the old phone may be gone and part
//! of the content comes from other people; [`LeftOut`] says what is missing.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;

use serde_json::Value as Json;
use usir_types::time::Timestamp;
use usir_types::{Rng, UserId};
use zeroize::{Zeroize as _, Zeroizing};

use super::file::{FileReader, FileWriter, NewFileError};
use super::files::{self, Description, FileItem};
use super::{BackupError, tar};
use crate::account_id::{self, AccountKind};
use crate::b64;
use crate::canonical_json::{self, Object, Value};
use crate::declaration::DeclarationError;
use crate::own_chain::{self, OwnChain};
use crate::password::{KdfParams, Password};
use crate::seed::{IdentitySeed, SEED_BYTES};

pub mod index;

/// The version of the content.
const VERSION: i64 = 1;

/// The most a known item holds: a reader keeps a whole one in memory.
const MAX_ITEM_BYTES: usize = 8 * 1024 * 1024;

/// A writer starts the next item of lines once one has this much.
const FULL_ITEM_BYTES: usize = 1024 * 1024;

/// How many different unknown names [`LeftOut`] keeps of each sort.
const MAX_NAMES: usize = 100;

const MANIFEST: &str = "manifest.json";
const IDENTITY: &str = "identity.json";
const SECRETS: &str = "secrets.json";

// ---------------------------------------------------------------------------
// What a backup holds

/// What a backup begins with: whose it is and when it was written, and the
/// seed and the secrets that came with it. They tell who wrote it, see
/// [`super::origin`].
#[derive(Debug, PartialEq, Eq)]
pub struct Front {
    /// The account the backup says it is of. Anybody can write that.
    pub user_id: UserId,
    /// When it was exported, as it says.
    pub created: Timestamp,
    /// The seed of a key identity and its chain, checked against `user_id`.
    pub identity: Option<BackupIdentity>,
    /// The secrets, without the ones that are missing.
    pub secrets: BackupSecrets,
}

/// The identity in a backup of a key identity.
#[derive(Debug, PartialEq, Eq)]
pub struct BackupIdentity {
    /// The seed of the key that was the current one.
    pub seed: IdentitySeed,
    /// The chain from the root key to that key.
    pub chain: OwnChain,
    /// The latest declaration of this chain that the phone has had, as it was.
    /// Not checked: only its `ts` counts, and only if the declaration is one
    /// that this seed's key signed for this chain.
    pub declaration: Option<Value>,
}

/// Secrets of Matrix secret storage, each as secret storage holds it.
/// Wiped when dropped; `Debug` only tells which ones there are.
#[derive(Default, PartialEq, Eq)]
pub struct BackupSecrets {
    /// The private master key of cross-signing.
    pub master: Option<Zeroizing<String>>,
    /// The private self-signing key.
    pub self_signing: Option<Zeroizing<String>>,
    /// The private user-signing key.
    pub user_signing: Option<Zeroizing<String>>,
    /// The key that decrypts the room keys in the server's backup.
    pub key_backup: Option<Zeroizing<String>>,
    /// The version of the server's backup that `key_backup` belongs to.
    pub key_backup_version: Option<String>,
    /// The record key with the master key it belongs to
    /// ([`crate::record_key::BoundRecordKey::read_secret`] reads it).
    pub record_key: Option<Zeroizing<String>>,
}

impl BackupSecrets {
    /// The secrets by their names in secret storage, sorted by name.
    pub fn by_name(&self) -> [(&'static str, &Option<Zeroizing<String>>); 5] {
        [
            ("m.cross_signing.master", &self.master),
            ("m.cross_signing.self_signing", &self.self_signing),
            ("m.cross_signing.user_signing", &self.user_signing),
            ("m.megolm_backup.v1", &self.key_backup),
            ("org.usir.record_key", &self.record_key),
        ]
    }

    /// The place of the secret with this name, if this version knows it.
    fn slot(&mut self, name: &str) -> Option<&mut Option<Zeroizing<String>>> {
        match name {
            "m.cross_signing.master" => Some(&mut self.master),
            "m.cross_signing.self_signing" => Some(&mut self.self_signing),
            "m.cross_signing.user_signing" => Some(&mut self.user_signing),
            "m.megolm_backup.v1" => Some(&mut self.key_backup),
            "org.usir.record_key" => Some(&mut self.record_key),
            _ => None,
        }
    }

    fn is_empty(&self) -> bool {
        self.by_name().iter().all(|(_, value)| value.is_none())
    }
}

impl fmt::Debug for BackupSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let there = self.by_name().into_iter().filter(|(_, value)| value.is_some());
        f.debug_list().entries(there.map(|(name, _)| name)).finish()
    }
}

/// What a line of the archive is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LineKind {
    /// A setting.
    Setting,
    /// A module's own record.
    Record,
    /// A conversation. Its unread count and its messages follow it.
    Conversation,
    /// The unread count of the conversation before it.
    Unread,
    /// A message of the conversation before it.
    Message,
}

impl LineKind {
    /// The name in the file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Setting => "setting",
            Self::Record => "record",
            Self::Conversation => "conversation",
            Self::Unread => "unread",
            Self::Message => "message",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [
            Self::Setting,
            Self::Record,
            Self::Conversation,
            Self::Unread,
            Self::Message,
        ]
        .into_iter()
        .find(|kind| kind.name() == name)
    }
}

/// An object as the file has it.
pub type JsonObject = serde_json::Map<String, Json>;

/// One entry of a backup, in the order of the file.
#[derive(Debug, PartialEq)]
pub enum Entry {
    /// Always the first one.
    Front(Box<Front>),
    /// A room key, as in the Matrix key export (`ExportedSessionData`).
    RoomKey(JsonObject),
    /// A line of the archive.
    Archive(LineKind, JsonObject),
    /// A file of a message. Its content follows. When something else than an
    /// [`Self::Piece`] comes before all of its bytes were there, the rest of it
    /// is lost.
    File(Box<FileItem>),
    /// The next bytes of that file, in the order of the file. When they are
    /// its last ones, it is whole.
    Piece(Vec<u8>),
    /// The backup is complete. Without this entry it was cut short.
    End,
}

/// What a reader could not use. The user is told, because the old phone may
/// still be there, or a newer app may read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Why the seed and the chain, and with them the secrets, are not used.
    pub identity: Option<DeclarationError>,
    /// The secrets are not used: they cannot be read, or they came without a
    /// seed to go with.
    pub secrets: bool,
    /// Room keys that cannot be read.
    pub room_keys: u64,
    /// Lines of the archive that cannot be read.
    pub archive: u64,
    /// Files that cannot be read, or not all of them.
    pub files: u64,
    /// Items that a later version wrote, at most a hundred of them.
    pub unknown_items: BTreeSet<String>,
    /// Secrets that a later version wrote, at most a hundred of them.
    pub unknown_secrets: BTreeSet<String>,
    /// Kinds of lines that a later version wrote, at most a hundred of them.
    pub unknown_kinds: BTreeSet<String>,
    /// What files are to their messages in a later version, at most a hundred
    /// such roles.
    pub unknown_roles: BTreeSet<String>,
}

fn remember(names: &mut BTreeSet<String>, name: &str) {
    if names.len() < MAX_NAMES {
        names.insert(name.chars().take(MAX_NAMES).collect());
    }
}

// ---------------------------------------------------------------------------
// The rules for lines, which a writer applies to what it writes

/// How many levels of arrays and objects a line may have, the object on it
/// included.
const MAX_LEVELS: usize = 127;

/// The object on a line, or `None` if it is not one or has too many levels.
/// `serde_json` reads no more of them by itself, but it starts counting anew
/// where the text of a string is read as JSON (its own mark for raw JSON,
/// with the feature `raw_value`).
pub(super) fn read_object(line: &[u8]) -> Option<JsonObject> {
    fn nests_within(value: &Json, levels: usize) -> bool {
        match value {
            Json::Array(items) => levels > 0 && items.iter().all(|item| nests_within(item, levels - 1)),
            Json::Object(fields) => levels > 0 && fields.values().all(|field| nests_within(field, levels - 1)),
            _ => true,
        }
    }
    let object: JsonObject = serde_json::from_slice(line).ok()?;
    let readable = object.values().all(|field| nests_within(field, MAX_LEVELS - 1));
    readable.then_some(object)
}

/// Which conversation the lines of the archive are at.
#[derive(Default)]
struct ArchiveLines {
    conversation: Option<String>,
}

impl ArchiveLines {
    /// Whether a line can be used at this place.
    fn accept(&mut self, kind: LineKind, value: &JsonObject) -> bool {
        let text = |field: &str| value.get(field).and_then(Json::as_str);
        match kind {
            LineKind::Setting | LineKind::Record => true,
            LineKind::Conversation => match text("id") {
                Some(id) => {
                    self.conversation = Some(id.to_owned());
                    true
                }
                None => false,
            },
            LineKind::Unread | LineKind::Message => {
                self.conversation.is_some() && text("conversation") == self.conversation.as_deref()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The three small items

/// Strict JSON within the limits of canonical JSON. Not wiped: what the parser
/// leaves behind when a string grows while it is read.
fn read_small(content: &[u8]) -> Option<Object> {
    match canonical_json::parse(std::str::from_utf8(content).ok()?).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

fn read_manifest(content: &[u8]) -> Result<(UserId, Timestamp), BackupError> {
    let manifest = read_small(content).ok_or(BackupError::Malformed)?;
    let number = |field: &str| manifest.get(field).and_then(Value::as_integer);
    match number("v") {
        Some(VERSION) => {}
        Some(later) if later > VERSION => return Err(BackupError::UnsupportedVersion),
        _ => return Err(BackupError::Malformed),
    }
    let user_id = manifest.get("user_id").and_then(Value::as_str);
    let user_id = user_id.filter(|user_id| account_id::parse(user_id).is_ok());
    let created = number("created_ts").map(Timestamp::from_millis);
    let created = created.filter(|created| *created >= Timestamp::UNIX_EPOCH && created.has_date());
    match (user_id, created) {
        (Some(user_id), Some(created)) => Ok((UserId::new(user_id), created)),
        _ => Err(BackupError::Malformed),
    }
}

fn write_manifest(user_id: &UserId, created: Timestamp) -> String {
    let created = created.clamp(Timestamp::UNIX_EPOCH, Timestamp::LAST_DATE).as_millis();
    let user_id = Value::from(user_id.as_str());
    let user_id = user_id.to_canonical().expect("an account ID is canonical JSON");
    format!(r#"{{"created_ts":{created},"user_id":{user_id},"v":{VERSION}}}"#)
}

fn read_identity(content: &[u8], user_id: &UserId) -> Result<BackupIdentity, DeclarationError> {
    let mut item = read_small(content).ok_or(DeclarationError::Malformed)?;
    let seed = match item.remove("seed") {
        Some(Value::String(text)) => Zeroizing::new(text),
        _ => return Err(DeclarationError::Malformed),
    };
    let chain = item.remove("chain").filter(|chain| chain.as_array().is_some());
    let chain = chain.ok_or(DeclarationError::Malformed)?;
    let seed = b64::decode_array::<SEED_BYTES>(&seed).ok_or(DeclarationError::Malformed)?;
    let seed = IdentitySeed::from_bytes(*Zeroizing::new(seed));
    let current = seed.identity_key().public_key();
    let chain = if chain.as_array().is_some_and(<[_]>::is_empty) {
        let id = account_id::parse(user_id.as_str());
        let own = id.is_ok_and(|id| id.kind == AccountKind::Key && id.id_part == account_id::root_id(&current));
        if !own {
            return Err(DeclarationError::RootKeyMismatch);
        }
        OwnChain::unrotated(current)
    } else {
        own_chain::verify_own_chain(&chain, user_id.as_str(), &current)?
    };
    let declaration = item.remove("declaration").filter(|value| value.as_object().is_some());
    Ok(BackupIdentity {
        seed,
        chain,
        declaration,
    })
}

/// Canonical JSON. The seed is written last, into memory that is wiped.
fn write_identity(identity: &BackupIdentity) -> Zeroizing<String> {
    let chain = Value::Array(identity.chain.statements().to_vec()).to_canonical();
    let chain = chain.expect("a chain that passed its checks is canonical JSON");
    let declaration = identity
        .declaration
        .as_ref()
        .and_then(|value| value.to_canonical().ok());
    let seed = Zeroizing::new(b64::encode(identity.seed.expose()));
    let parts = [r#"{"chain":"#, &chain].into_iter();
    let parts = parts.chain(declaration.iter().flat_map(|text| [r#","declaration":"#, text]));
    let parts: Vec<&str> = parts.chain([r#","seed":""#, &seed, r#""}"#]).collect();
    join(&parts)
}

/// Reads the secrets. `None` if the item is not written as it should be.
/// The names that this version does not know go into `unknown`.
fn read_secrets(content: &[u8], unknown: &mut BTreeSet<String>) -> Option<BackupSecrets> {
    let mut item = read_small(content)?;
    let mut found = BackupSecrets::default();
    let mut usable = true;
    match item.remove("key_backup_version") {
        None => {}
        Some(Value::String(version)) if !version.is_empty() => found.key_backup_version = Some(version),
        Some(_) => usable = false,
    }
    let Some(Value::Object(secrets)) = item.remove("secrets") else {
        return None;
    };
    let mut later = Vec::new();
    for (name, mut value) in secrets {
        match (&mut value, found.slot(&name)) {
            (Value::String(secret), Some(slot)) => *slot = Some(Zeroizing::new(std::mem::take(secret))),
            (Value::String(secret), None) => {
                secret.zeroize();
                later.push(name);
            }
            (_, _) => usable = false,
        }
    }
    if !usable {
        return None;
    }
    later.iter().for_each(|name| remember(unknown, name));
    Some(found)
}

/// Canonical JSON, in memory that is wiped.
fn write_secrets(secrets: &BackupSecrets) -> Zeroizing<String> {
    let quoted = |text: &str| Zeroizing::new(serde_json::to_string(text).expect("a string is JSON"));
    let mut parts = Vec::new();
    if let Some(version) = &secrets.key_backup_version {
        parts.push(join(&[r#"{"key_backup_version":"#, &quoted(version), r#","secrets":"#]));
    } else {
        parts.push(join(&[r#"{"secrets":"#]));
    }
    let mut before = "{";
    for (name, secret) in secrets.by_name() {
        if let Some(secret) = secret {
            parts.push(join(&[before, &quoted(name), ":", &quoted(secret)]));
            before = ",";
        }
    }
    parts.push(join(&["}}"]));
    join(&parts.iter().map(|part| part.as_str()).collect::<Vec<_>>())
}

/// The parts one after the other, in memory that is wiped.
fn join(parts: &[&str]) -> Zeroizing<String> {
    let mut whole = Zeroizing::new(String::with_capacity(parts.iter().map(|part| part.len()).sum()));
    parts.iter().for_each(|part| whole.push_str(part));
    whole
}

// ---------------------------------------------------------------------------
// Reading

/// The known items, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Manifest,
    Identity,
    Secrets,
    RoomKeys,
    Archive,
    Files,
}

/// Which known item it is.
#[derive(Clone, Copy, Debug)]
struct Place {
    stage: Stage,
    /// From 1 on.
    number: u32,
    /// Of a file: from 1 on for the pieces of its content, and `None` for what
    /// comes before them.
    piece: Option<u32>,
}

impl Place {
    /// The one with this name, `None` for a name of a later version.
    fn of(name: &str) -> Option<Self> {
        fn number(digits: &str, len: usize) -> Option<u32> {
            let is_one = digits.len() == len && digits.bytes().all(|b| b.is_ascii_digit());
            is_one.then(|| digits.parse().expect("nine digits at most"))
        }
        let (stage, number, piece) = match name.split_once('/') {
            None if name == MANIFEST => (Stage::Manifest, 1, None),
            None if name == IDENTITY => (Stage::Identity, 1, None),
            None if name == SECRETS => (Stage::Secrets, 1, None),
            Some(("room-keys", rest)) => (Stage::RoomKeys, number(rest.strip_suffix(".jsonl")?, 6)?, None),
            Some(("archive", rest)) => (Stage::Archive, number(rest.strip_suffix(".jsonl")?, 6)?, None),
            Some(("attachments", rest)) => match rest.split_once('/') {
                None => (Stage::Files, number(rest.strip_suffix(".json")?, 9)?, None),
                Some((file, piece)) => (Stage::Files, number(file, 9)?, Some(number(piece, 6)?)),
            },
            _ => return None,
        };
        Some(Self { stage, number, piece })
    }

    /// Whether it can come after `before`, which is `None` at the beginning.
    fn follows(self, before: Option<Self>) -> bool {
        let Some(before) = before else {
            return self.stage == Stage::Manifest;
        };
        match self.piece {
            Some(piece) => {
                let of = (before.stage, before.number);
                of == (self.stage, self.number) && piece == before.piece.unwrap_or(0) + 1
            }
            None if self.stage == before.stage => self.number == before.number + 1,
            None => self.stage > before.stage && self.number == 1,
        }
    }
}

enum Source {
    File(FileReader),
    Body {
        waiting: VecDeque<Zeroizing<Vec<u8>>>,
        ended: bool,
    },
}

impl Source {
    fn next_chunk(&mut self) -> Result<Option<Zeroizing<Vec<u8>>>, BackupError> {
        match self {
            Self::File(file) => file.next_chunk(),
            Self::Body { waiting, .. } => Ok(waiting.pop_front()),
        }
    }

    /// Whether there is no chunk after the ones that were handed out.
    fn is_complete(&self) -> bool {
        match self {
            Self::File(file) => file.is_complete(),
            Self::Body { waiting, ended } => *ended && waiting.is_empty(),
        }
    }
}

/// A known item while its content comes in.
struct Item {
    place: Place,
    size: usize,
    content: Zeroizing<Vec<u8>>,
}

/// The file whose content comes in.
#[derive(Clone, Copy, Default)]
enum OpenFile {
    /// It is left out, and what is still to come of it with it.
    #[default]
    LeftOut,
    /// So many of its bytes are still to come.
    Missing(u64),
}

/// Follows the items of a backup: whether each may stand where it does, and
/// which files are whole.
#[derive(Default)]
struct Items {
    /// Where the known ones have come to.
    place: Option<Place>,
    file: OpenFile,
    left_out: LeftOut,
}

impl Items {
    /// The next one begins. `None` when nobody needs its content: a later
    /// version wrote it, or it is a piece of a file that is lost.
    fn next(&mut self, name: &str, size: u64) -> Result<Option<(Place, usize)>, BackupError> {
        let Some(place) = Place::of(name) else {
            self.place.ok_or(BackupError::Malformed)?;
            remember(&mut self.left_out.unknown_items, name);
            return Ok(None);
        };
        let size = usize::try_from(size).ok().filter(|&size| size <= MAX_ITEM_BYTES);
        let (true, Some(size)) = (place.follows(self.place), size) else {
            return Err(BackupError::Malformed);
        };
        self.place = Some(place);
        let is_needed = match (place.stage, place.piece) {
            (Stage::Files, None) => {
                self.end_file();
                true
            }
            (Stage::Files, Some(_)) => self.needs_piece(size),
            _ => true,
        };
        Ok(is_needed.then_some((place, size)))
    }

    /// There are no more.
    fn end(&mut self) -> Result<(), BackupError> {
        self.place.ok_or(BackupError::Malformed)?;
        self.end_file();
        Ok(())
    }

    /// Reads what comes before the content of a file. `None` when that is of
    /// no use, and the content neither.
    fn file(&mut self, description: &[u8]) -> Option<FileItem> {
        match Description::read(description) {
            Description::Of(file) => {
                self.file = OpenFile::Missing(file.size);
                return Some(file);
            }
            Description::Later(role) => remember(&mut self.left_out.unknown_roles, &role),
            Description::Unreadable => self.left_out.files += 1,
        }
        None
    }

    /// Whether the piece that begins, of `size` bytes, is the next one of a
    /// file that can be read. With one that is not, the rest of the file is
    /// lost, and what there is after its last byte.
    fn needs_piece(&mut self, size: usize) -> bool {
        let OpenFile::Missing(missing) = self.file else {
            return false;
        };
        let is_next = size > 0 && size == files::next_piece(missing);
        if !is_next {
            self.left_out.files += 1;
            self.file = OpenFile::LeftOut;
        }
        is_next
    }

    /// All of such a piece is there.
    fn piece(&mut self, size: usize) {
        if let OpenFile::Missing(missing) = &mut self.file {
            *missing -= size as u64;
        }
    }

    /// Whether all of the last file is there.
    fn is_whole(&self) -> bool {
        matches!(self.file, OpenFile::Missing(0))
    }

    /// Nothing more comes of a file. If it is not whole, it is lost.
    fn end_file(&mut self) {
        if let OpenFile::Missing(1..) = std::mem::take(&mut self.file) {
            self.left_out.files += 1;
        }
    }
}

/// The content of an item of lines, and how far it has been handed out.
struct Lines {
    stage: Stage,
    content: Zeroizing<Vec<u8>>,
    at: usize,
}

impl Lines {
    fn next(&mut self) -> Option<&[u8]> {
        let rest = &self.content[self.at..];
        if rest.is_empty() {
            return None;
        }
        // The last line may lack its newline.
        let end = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
        self.at += rest.len().min(end + 1);
        Some(&rest[..end])
    }
}

/// Reads a backup. Give it the bytes with [`BackupReader::push`] as they
/// come, [`BackupReader::end`] after the last ones, and take the entries with
/// [`BackupReader::next_entry`].
pub struct BackupReader {
    source: Source,
    /// The plaintext that is being read; everything before `at` is done.
    chunk: Zeroizing<Vec<u8>>,
    at: usize,
    tar: tar::Reader,
    items: Items,
    item: Option<Item>,
    lines: Option<Lines>,
    /// Kept back until every item that belongs to it has been read.
    front: Option<Box<Front>>,
    begun: bool,
    archive: ArchiveLines,
    /// The bytes of the line that the last entry is from.
    line_bytes: usize,
    outcome: Option<Result<(), BackupError>>,
}

impl BackupReader {
    /// Reads a backup file whose header was unlocked with its password. Push
    /// the file from byte [`super::file::HEADER_BYTES`] on.
    pub fn from_file(file: FileReader) -> Self {
        Self::new(Source::File(file))
    }

    /// Reads the bare content, as the other phone sends it in a face-to-face
    /// migration.
    pub fn from_body() -> Self {
        Self::new(Source::Body {
            waiting: VecDeque::new(),
            ended: false,
        })
    }

    fn new(source: Source) -> Self {
        Self {
            source,
            chunk: Zeroizing::default(),
            at: 0,
            tar: tar::Reader::new(),
            items: Items::default(),
            item: None,
            lines: None,
            front: None,
            begun: false,
            archive: ArchiveLines::default(),
            line_bytes: 0,
            outcome: None,
        }
    }

    /// More bytes. Take the entries in between, so that they do not pile up.
    pub fn push(&mut self, bytes: &[u8]) {
        match &mut self.source {
            Source::File(file) => file.push(bytes),
            Source::Body { waiting, .. } if !bytes.is_empty() => waiting.push_back(Zeroizing::new(bytes.to_vec())),
            Source::Body { .. } => {}
        }
    }

    /// There are no more bytes.
    pub fn end(&mut self) {
        match &mut self.source {
            Source::File(file) => file.end(),
            Source::Body { ended, .. } => *ended = true,
        }
    }

    /// The next entry: [`Entry::Front`] first, [`Entry::End`] last. `None`
    /// when more bytes are needed, or after the end. An error stays: nothing
    /// after it can be read, and what came before it is still good.
    pub fn next_entry(&mut self) -> Result<Option<Entry>, BackupError> {
        if let Some(outcome) = self.outcome {
            return outcome.map(|()| None);
        }
        let next = self.advance(true);
        match &next {
            Ok(Some(Entry::End)) => self.outcome = Some(Ok(())),
            Err(error) => self.outcome = Some(Err(*error)),
            Ok(_) => {}
        }
        next
    }

    /// Reads on as far as the bytes go and keeps nothing, to find out whether
    /// the backup is whole. After [`Self::end`], `Ok` says that it is. Does not
    /// look at the lines and the files: each that cannot be read costs only
    /// itself.
    pub fn read_through(&mut self) -> Result<(), BackupError> {
        if let Some(outcome) = self.outcome {
            return outcome;
        }
        loop {
            match self.advance(false) {
                Ok(Some(Entry::End)) => {
                    self.outcome = Some(Ok(()));
                    return Ok(());
                }
                Ok(Some(_)) => {}
                Ok(None) => return Ok(()),
                Err(error) => {
                    self.outcome = Some(Err(error));
                    return Err(error);
                }
            }
        }
    }

    /// Whether [`Entry::Front`] came. From then on an error costs only what
    /// is after it in the backup.
    pub fn has_begun(&self) -> bool {
        self.begun
    }

    /// What was left out so far.
    pub fn left_out(&self) -> &LeftOut {
        &self.items.left_out
    }

    /// How many bytes the last entry has in the backup, for one that is a
    /// line: whoever gathers entries keeps their memory in bounds by it.
    pub fn line_bytes(&self) -> usize {
        self.line_bytes
    }

    /// The next entry; without `all`, none of the lines and the files.
    fn advance(&mut self, all: bool) -> Result<Option<Entry>, BackupError> {
        loop {
            if let Some(entry) = self.finish_item()? {
                return Ok(Some(entry));
            }
            self.lines.take_if(|_| !all);
            if let Some(entry) = self.next_line() {
                return Ok(Some(entry));
            }
            if self.at == self.chunk.len() {
                match self.source.next_chunk()? {
                    Some(chunk) => (self.chunk, self.at) = (chunk, 0),
                    None if self.source.is_complete() => {
                        self.tar.end()?;
                        self.items.end()?;
                        return Ok(Some(self.take_front().unwrap_or(Entry::End)));
                    }
                    None => return Ok(None),
                }
            }
            let (used, step) = self.tar.step(&self.chunk[self.at..])?;
            let bytes = &self.chunk[self.at..self.at + used];
            self.at += used;
            match step {
                tar::Step::Passed => {}
                tar::Step::Content => {
                    if let Some(item) = &mut self.item {
                        item.content.extend_from_slice(bytes);
                    }
                }
                tar::Step::Item { name, size } => {
                    let item = self.items.next(&name, size)?;
                    let item = item.filter(|(place, _)| all || place.stage != Stage::Files);
                    self.item = item.map(|(place, size)| Item {
                        place,
                        size,
                        content: Zeroizing::new(Vec::with_capacity(size)),
                    });
                    let is_past_the_front = self.items.place.is_some_and(|place| place.stage > Stage::Secrets);
                    if is_past_the_front && let Some(front) = self.take_front() {
                        return Ok(Some(front));
                    }
                }
            }
        }
    }

    fn take_front(&mut self) -> Option<Entry> {
        let front = self.front.take()?;
        self.begun = true;
        Some(Entry::Front(front))
    }

    /// Reads an item once all of its content is there. Gives an entry when it
    /// is one of a file.
    fn finish_item(&mut self) -> Result<Option<Entry>, BackupError> {
        let Some(item) = self.item.take_if(|item| item.content.len() == item.size) else {
            return Ok(None);
        };
        let Item { place, mut content, .. } = item;
        let stage = place.stage;
        match (stage, &mut self.front) {
            (Stage::RoomKeys | Stage::Archive, _) => self.lines = Some(Lines { stage, content, at: 0 }),
            (Stage::Files, _) if place.piece.is_some() => {
                self.items.piece(content.len());
                return Ok(Some(Entry::Piece(std::mem::take(&mut content))));
            }
            (Stage::Files, _) => {
                let file = self.items.file(&content);
                return Ok(file.map(|file| Entry::File(Box::new(file))));
            }
            (Stage::Identity, Some(front)) => match read_identity(&content, &front.user_id) {
                Ok(identity) => front.identity = Some(identity),
                Err(reason) => self.items.left_out.identity = Some(reason),
            },
            (Stage::Secrets, Some(front)) => {
                // Those of a key identity go with its seed: without it nobody
                // can tell who wrote them, or whether they are from before a
                // rotation.
                let regular = account_id::parse(front.user_id.as_str()).is_ok_and(|id| id.kind == AccountKind::Regular);
                let alone = regular && self.items.left_out.identity.is_none();
                let secrets = (alone || front.identity.is_some())
                    .then(|| read_secrets(&content, &mut self.items.left_out.unknown_secrets))
                    .flatten();
                self.items.left_out.secrets = secrets.is_none();
                front.secrets = secrets.unwrap_or_default();
            }
            (Stage::Manifest | Stage::Identity | Stage::Secrets, front) => {
                let (user_id, created) = read_manifest(&content)?;
                *front = Some(Box::new(Front {
                    user_id,
                    created,
                    identity: None,
                    secrets: BackupSecrets::default(),
                }));
            }
        }
        Ok(None)
    }

    /// The next line that can be used.
    fn next_line(&mut self) -> Option<Entry> {
        let lines = self.lines.as_mut()?;
        let room_keys = lines.stage == Stage::RoomKeys;
        while let Some(line) = lines.next() {
            self.line_bytes = line.len();
            let object = read_object(line);
            if room_keys {
                match object {
                    Some(key) => return Some(Entry::RoomKey(key)),
                    None => self.items.left_out.room_keys += 1,
                }
                continue;
            }
            let mut fields = object.into_iter().flatten();
            match (fields.next(), fields.next()) {
                (Some((name, value)), None) => match (LineKind::from_name(&name), value) {
                    (None, _) => remember(&mut self.items.left_out.unknown_kinds, &name),
                    (Some(kind), Json::Object(value)) if self.archive.accept(kind, &value) => {
                        return Some(Entry::Archive(kind, value));
                    }
                    _ => self.items.left_out.archive += 1,
                },
                _ => self.items.left_out.archive += 1,
            }
        }
        self.lines = None;
        None
    }
}

impl fmt::Debug for BackupReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BackupReader({:?})", self.items.place)
    }
}

// ---------------------------------------------------------------------------
// Writing

/// Writes a backup: first what it begins with, then the room keys, then the
/// archive in the order that [`LineKind`] tells, then the files of its
/// messages. Take the bytes with [`BackupWriter::take`] as they become ready.
pub struct BackupWriter {
    /// `None` for the bare content of a migration.
    file: Option<FileWriter>,
    ready: Zeroizing<Vec<u8>>,
    stage: Stage,
    /// The number of the item that is being filled with `lines`, or that of
    /// the last file, whose last piece is `piece` and which misses `missing`
    /// bytes.
    number: u32,
    lines: Zeroizing<Vec<u8>>,
    piece: u32,
    missing: u64,
    archive: ArchiveLines,
}

impl BackupWriter {
    /// Starts a backup file. `rng` must be a secure random source. Takes
    /// about a second with [`KdfParams::EXPORT`], so it is not for an async
    /// thread.
    pub fn to_file(front: &Front, password: &Password, params: KdfParams, rng: &dyn Rng) -> Result<Self, NewFileError> {
        let mut ready = Vec::new();
        let file = FileWriter::new(password, params, rng, &mut ready)?;
        Ok(Self::new(Some(file), ready, front))
    }

    /// Starts the bare content for a face-to-face migration, whose
    /// connection encrypts it.
    pub fn to_body(front: &Front) -> Self {
        Self::new(None, Vec::new(), front)
    }

    fn new(file: Option<FileWriter>, ready: Vec<u8>, front: &Front) -> Self {
        let mut writer = Self {
            file,
            ready: Zeroizing::new(ready),
            stage: Stage::RoomKeys,
            number: 1,
            lines: Zeroizing::default(),
            piece: 0,
            missing: 0,
            archive: ArchiveLines::default(),
        };
        writer.item(MANIFEST, write_manifest(&front.user_id, front.created).as_bytes());
        if let Some(identity) = &front.identity {
            writer.item(IDENTITY, write_identity(identity).as_bytes());
        }
        if !front.secrets.is_empty() {
            writer.item(SECRETS, write_secrets(&front.secrets).as_bytes());
        }
        writer
    }

    /// Adds a room key, as in the Matrix key export. False if a reader could
    /// not read it: it is left out, and the user is told.
    ///
    /// # Panics
    ///
    /// After the first line of the archive.
    pub fn room_key(&mut self, key: &JsonObject) -> bool {
        assert!(self.stage == Stage::RoomKeys, "room keys come before the archive");
        let line = serde_json::to_vec(key).expect("a JSON object can be written");
        self.line(line, |_| true)
    }

    /// Adds a line of the archive. False if a reader could not read it, for
    /// example because the sender of a message nested it too deep: it is
    /// left out, and the user is told.
    ///
    /// # Panics
    ///
    /// After the first file.
    pub fn archive(&mut self, kind: LineKind, value: &JsonObject) -> bool {
        assert!(self.stage <= Stage::Archive, "the archive comes before the files");
        if self.stage == Stage::RoomKeys {
            self.end_item();
            (self.stage, self.number) = (Stage::Archive, 1);
        }
        let mut line = format!("{{\"{}\":", kind.name()).into_bytes();
        serde_json::to_writer(&mut line, value).expect("a JSON object can be written");
        line.push(b'}');
        self.line(line, |archive| archive.accept(kind, value))
    }

    /// No more lines come, only files.
    pub fn end_archive(&mut self) {
        if self.stage != Stage::Files {
            self.end_item();
            (self.stage, self.number) = (Stage::Files, 0);
        }
    }

    /// Adds a file of a message. All of its content comes next, one
    /// [`Self::piece`] after the other; if the rest of it cannot be had, go on
    /// with the next file: a reader leaves out the one that is not whole. False
    /// if a reader could not read this one, because it has more pieces than
    /// there are numbers: it is left out, and the user is told.
    pub fn file(&mut self, file: &FileItem) -> bool {
        let description = file.to_json();
        if description.len() > MAX_ITEM_BYTES || !files::has_numbers(file.size) {
            return false;
        }
        self.end_archive();
        self.number += 1;
        assert!(self.number < 1_000_000_000, "a billion files");
        (self.piece, self.missing) = (0, file.size);
        self.item(&format!("attachments/{:09}.json", self.number), description.as_bytes());
        true
    }

    /// Adds the next bytes of the last [`Self::file`]:
    /// [`PIECE_BYTES`](files::PIECE_BYTES) of them, or all that it has left.
    ///
    /// # Panics
    ///
    /// When they are more or fewer.
    pub fn piece(&mut self, bytes: &[u8]) {
        let is_next = !bytes.is_empty() && bytes.len() == files::next_piece(self.missing);
        assert!(is_next, "not the next piece of the file");
        self.missing -= bytes.len() as u64;
        self.piece += 1;
        self.item(&format!("attachments/{:09}/{:06}", self.number, self.piece), bytes);
    }

    /// The bytes that are ready, in order. Append them to the file, or send
    /// them.
    pub fn take(&mut self) -> Zeroizing<Vec<u8>> {
        std::mem::take(&mut self.ready)
    }

    /// Ends the backup and gives the last bytes.
    pub fn finish(mut self) -> Zeroizing<Vec<u8>> {
        self.end_item();
        self.write(&tar::END);
        if let Some(file) = self.file.take() {
            file.finish(&mut self.ready);
        }
        self.ready
    }

    fn line(&mut self, line: Vec<u8>, accept: impl FnOnce(&mut ArchiveLines) -> bool) -> bool {
        let mut line = Zeroizing::new(line);
        let readable = line.len() < MAX_ITEM_BYTES && read_object(&line).is_some();
        if !readable || !accept(&mut self.archive) {
            return false;
        }
        line.push(b'\n');
        if self.lines.len() >= FULL_ITEM_BYTES || self.lines.len() + line.len() > MAX_ITEM_BYTES {
            self.end_item();
        }
        self.lines.extend_from_slice(&line);
        true
    }

    fn end_item(&mut self) {
        if self.lines.is_empty() {
            return;
        }
        let folder = if self.stage == Stage::RoomKeys {
            "room-keys"
        } else {
            "archive"
        };
        assert!(self.number < 1_000_000, "a backup of more than a terabyte");
        let name = format!("{folder}/{:06}.jsonl", self.number);
        let lines = std::mem::take(&mut self.lines);
        self.item(&name, &lines);
        self.number += 1;
    }

    fn item(&mut self, name: &str, content: &[u8]) {
        let size = content.len() as u64;
        self.write(&tar::header(name, size));
        self.write(content);
        self.write(&tar::END[..tar::padding(size)]);
    }

    fn write(&mut self, bytes: &[u8]) {
        match &mut self.file {
            Some(file) => file.write(bytes, &mut self.ready),
            None => self.ready.extend_from_slice(bytes),
        }
    }
}

impl fmt::Debug for BackupWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BackupWriter({:?} {})", self.stage, self.number)
    }
}
