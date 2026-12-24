// SPDX-License-Identifier: AGPL-3.0-only

//! The items of a backup: the manifest, the identity's seed and chain, the
//! secrets, room keys and the archive.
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
use super::{BackupError, tar};
use crate::account_id::{self, AccountKind};
use crate::b64;
use crate::canonical_json::{self, Object, Value};
use crate::declaration::DeclarationError;
use crate::own_chain::{self, OwnChain};
use crate::password::{KdfParams, Password};
use crate::seed::{IdentitySeed, SEED_BYTES};

/// The version of the content.
const VERSION: i64 = 1;

/// The last moment that a date of the app can be, in milliseconds after 1970;
/// the first is as long before. A page that shows a later one breaks.
pub(super) const LAST_DATE: i64 = 8_640_000_000_000_000;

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
    /// The declaration that the phone signed last, as it was. Not checked:
    /// only its `ts` counts, and only if the declaration is one that this
    /// seed's key signed for this chain.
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
    /// Items that a later version wrote, at most a hundred of them.
    pub unknown_items: BTreeSet<String>,
    /// Secrets that a later version wrote, at most a hundred of them.
    pub unknown_secrets: BTreeSet<String>,
    /// Kinds of lines that a later version wrote, at most a hundred of them.
    pub unknown_kinds: BTreeSet<String>,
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
fn read_object(line: &[u8]) -> Option<JsonObject> {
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
    let created = number("created_ts").filter(|created| (0..=LAST_DATE).contains(created));
    match (user_id, created) {
        (Some(user_id), Some(created)) => Ok((UserId::new(user_id), Timestamp::from_millis(created))),
        _ => Err(BackupError::Malformed),
    }
}

fn write_manifest(user_id: &UserId, created: Timestamp) -> String {
    let created = created.as_millis().clamp(0, LAST_DATE);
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

/// The places of the known items, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Manifest,
    Identity,
    Secrets,
    RoomKeys,
    Archive,
}

impl Stage {
    /// The place and the number that a name says, `None` for a name of a
    /// later version.
    fn of(name: &str) -> Option<(Self, u32)> {
        let (stage, number) = match name.split_once('/') {
            None if name == MANIFEST => return Some((Self::Manifest, 1)),
            None if name == IDENTITY => return Some((Self::Identity, 1)),
            None if name == SECRETS => return Some((Self::Secrets, 1)),
            Some(("room-keys", number)) => (Self::RoomKeys, number),
            Some(("archive", number)) => (Self::Archive, number),
            _ => return None,
        };
        let digits = number.strip_suffix(".jsonl").filter(|digits| digits.len() == 6)?;
        let all_digits = digits.bytes().all(|b| b.is_ascii_digit());
        all_digits.then(|| (stage, digits.parse().expect("six digits")))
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
    stage: Stage,
    size: usize,
    content: Zeroizing<Vec<u8>>,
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
    /// Where the known items have come to.
    place: Option<(Stage, u32)>,
    item: Option<Item>,
    lines: Option<Lines>,
    /// Kept back until every item that belongs to it has been read.
    front: Option<Box<Front>>,
    begun: bool,
    archive: ArchiveLines,
    /// The bytes of the line that the last entry is from.
    line_bytes: usize,
    left_out: LeftOut,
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
            place: None,
            item: None,
            lines: None,
            front: None,
            begun: false,
            archive: ArchiveLines::default(),
            line_bytes: 0,
            left_out: LeftOut::default(),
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
    /// look at the lines: each that cannot be read costs only itself.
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
        &self.left_out
    }

    /// How many bytes the last entry has in the backup, for one that is a
    /// line: whoever gathers entries keeps their memory in bounds by it.
    pub fn line_bytes(&self) -> usize {
        self.line_bytes
    }

    /// The next entry; with `lines` off, none of the ones that are lines.
    fn advance(&mut self, lines: bool) -> Result<Option<Entry>, BackupError> {
        loop {
            self.finish_item()?;
            self.lines.take_if(|_| !lines);
            if let Some(entry) = self.next_line() {
                return Ok(Some(entry));
            }
            if self.at == self.chunk.len() {
                match self.source.next_chunk()? {
                    Some(chunk) => (self.chunk, self.at) = (chunk, 0),
                    None if self.source.is_complete() => {
                        self.tar.end()?;
                        self.place.ok_or(BackupError::Malformed)?;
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
                    self.start_item(&name, size)?;
                    if self.place > Some((Stage::Secrets, 1))
                        && let Some(front) = self.take_front()
                    {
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

    fn start_item(&mut self, name: &str, size: u64) -> Result<(), BackupError> {
        let Some((stage, number)) = Stage::of(name) else {
            self.place.ok_or(BackupError::Malformed)?;
            remember(&mut self.left_out.unknown_items, name);
            return Ok(());
        };
        let follows = match self.place {
            None => stage == Stage::Manifest,
            Some((before, last)) if before == stage => number == last + 1,
            Some((before, _)) => before < stage && number == 1,
        };
        let size = usize::try_from(size).ok().filter(|&size| size <= MAX_ITEM_BYTES);
        let (true, Some(size)) = (follows, size) else {
            return Err(BackupError::Malformed);
        };
        self.place = Some((stage, number));
        self.item = Some(Item {
            stage,
            size,
            content: Zeroizing::new(Vec::with_capacity(size)),
        });
        Ok(())
    }

    /// Reads an item once all of its content is there.
    fn finish_item(&mut self) -> Result<(), BackupError> {
        let Some(item) = self.item.take_if(|item| item.content.len() == item.size) else {
            return Ok(());
        };
        let Item { stage, content, .. } = item;
        match (stage, &mut self.front) {
            (Stage::RoomKeys | Stage::Archive, _) => self.lines = Some(Lines { stage, content, at: 0 }),
            (Stage::Identity, Some(front)) => match read_identity(&content, &front.user_id) {
                Ok(identity) => front.identity = Some(identity),
                Err(reason) => self.left_out.identity = Some(reason),
            },
            (Stage::Secrets, Some(front)) => {
                // Those of a key identity go with its seed: without it nobody
                // can tell who wrote them, or whether they are from before a
                // rotation.
                let regular = account_id::parse(front.user_id.as_str()).is_ok_and(|id| id.kind == AccountKind::Regular);
                let alone = regular && self.left_out.identity.is_none();
                let secrets = (alone || front.identity.is_some())
                    .then(|| read_secrets(&content, &mut self.left_out.unknown_secrets))
                    .flatten();
                self.left_out.secrets = secrets.is_none();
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
        Ok(())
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
                    None => self.left_out.room_keys += 1,
                }
                continue;
            }
            let mut fields = object.into_iter().flatten();
            match (fields.next(), fields.next()) {
                (Some((name, value)), None) => match (LineKind::from_name(&name), value) {
                    (None, _) => remember(&mut self.left_out.unknown_kinds, &name),
                    (Some(kind), Json::Object(value)) if self.archive.accept(kind, &value) => {
                        return Some(Entry::Archive(kind, value));
                    }
                    _ => self.left_out.archive += 1,
                },
                _ => self.left_out.archive += 1,
            }
        }
        self.lines = None;
        None
    }
}

impl fmt::Debug for BackupReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BackupReader({:?})", self.place)
    }
}

// ---------------------------------------------------------------------------
// Writing

/// Writes a backup: first what it begins with, then the room keys, then the
/// archive in the order that [`LineKind`] tells. Take the bytes with
/// [`BackupWriter::take`] as they become ready.
pub struct BackupWriter {
    /// `None` for the bare content of a migration.
    file: Option<FileWriter>,
    ready: Zeroizing<Vec<u8>>,
    /// The item that is being filled: its place, its number and its lines.
    stage: Stage,
    number: u32,
    lines: Zeroizing<Vec<u8>>,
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
    pub fn archive(&mut self, kind: LineKind, value: &JsonObject) -> bool {
        if self.stage == Stage::RoomKeys {
            self.end_item();
            (self.stage, self.number) = (Stage::Archive, 1);
        }
        let mut line = format!("{{\"{}\":", kind.name()).into_bytes();
        serde_json::to_writer(&mut line, value).expect("a JSON object can be written");
        line.push(b'}');
        self.line(line, |archive| archive.accept(kind, value))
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
