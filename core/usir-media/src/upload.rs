// SPDX-License-Identifier: AGPL-3.0-only

//! Takes the files of messages to the account's server.
//!
//! How far a file is the archive has with the file itself ([`Address`]). So
//! this can end anywhere, also with the app: whoever calls it again goes on
//! from there, and says the same about the file as before.

use std::future::pending;
use std::pin::pin;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use futures::future::{Abortable, Either, OptionFuture, select};
use futures::stream::try_unfold;
use futures::{StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};
use usir_types::archive::{FileReader, FileRecord, FileRole, Mutation};
use usir_types::clock::{Elapsed, timeout};
use usir_types::content::{is_shown_image, role_of};
use usir_types::error::codes::{CANCELLED, M_CANNOT_OVERWRITE_MEDIA, M_NOT_YET_UPLOADED, NETWORK, TIMEOUT};
use usir_types::error_codes::USIR_MEDIA_ADDRESS_INVALID;
use usir_types::media::{MediaDeclaration, MediaStream, MediaUri, MediaUse};
use usir_types::{Clock, Connectivity, ConversationId, ErrorKind, FileId, MessageId, Result, Timestamp, UsirError};

use crate::cipher::{Encryption, Key};
use crate::claims::{Claim, release};
use crate::content::{file_of, small_of};
use crate::expected::{Lane, Leaving, Progress, Which};
use crate::here;
use crate::media::{FIRST_BYTES, Media, NO_MORE_BYTES};
use crate::names::ANYTHING;

/// The module under which the archive has what this keeps.
pub(crate) const MODULE: &str = "media";

/// How much of a file is encrypted at a time.
const PIECE: usize = 64 << 10;

/// How long the server has for its answer once the network has taken the end
/// of a file, all of which may still be on its way: this, and what a slow
/// network needs for so many bytes in a second, up to the longest.
const LAST_BYTES: Duration = Duration::from_secs(20);
const BYTES_PER_SECOND: u64 = 12 << 10;
const LONGEST_LAST_BYTES: Duration = Duration::from_secs(180);

/// Where on the server a file is, or is to go. Notes of the archive have this.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Address {
    uri: MediaUri,
    /// What it is encrypted with there; `None` when it is not. Each address
    /// has its own.
    key: Option<Key>,
    /// What the server keeps space for, once it knows about the file.
    pub(crate) claim: Option<Claim>,
    /// The SHA-256 of what is there, once all of it is.
    sha256: Option<String>,
}

impl Address {
    /// What the archive has noted of a file; `None` when that is nothing yet.
    pub(crate) fn of(file: &FileRecord) -> Option<Self> {
        serde_json::from_value(file.notes.get(MODULE)?.clone()).ok()
    }

    fn note(&self, file: &FileId) -> Result<Mutation> {
        let value = serde_json::to_value(self).map_err(|e| UsirError::internal(format!("note a file: {e}")))?;
        Ok(note(file.clone(), Some(value)))
    }

    /// Whether `load` can go there, or be there, at `now`.
    fn is_good_for(&self, load: &Load<'_>, now: Timestamp) -> bool {
        // One that a message shows which may be out stays for as long as it
        // can: if the server has that message, nobody can change it any more.
        let is_shown = load.is_shown_at(&self.uri);
        let is_kept = |claim: &Claim| now < if is_shown { claim.until } else { claim.send_by };
        self.key.is_some() == load.is_encrypted && self.claim.as_ref().is_none_or(is_kept)
    }

    /// What a message says about it, once all of it is there.
    fn says(&self) -> Option<There> {
        let sha256 = self.sha256.as_ref()?;
        Some(match &self.key {
            Some(key) => There::Encrypted(key.file(&self.uri, sha256)),
            None => There::Open(self.uri.clone()),
        })
    }
}

/// Notes that a file is to go to the server, and that nothing is done yet.
pub(crate) fn begin(file: FileId) -> Mutation {
    note(file, Some(json!({})))
}

pub(crate) fn note(id: FileId, value: Option<Value>) -> Mutation {
    let module = MODULE.to_owned();
    Mutation::SetFileNote { id, module, value }
}

/// Where a file is on the server, as a message says it.
enum There {
    Open(MediaUri),
    /// The `EncryptedFile`.
    Encrypted(Value),
}

impl There {
    /// Has `says` say it in one of these fields, the first one if it is not
    /// encrypted.
    fn write(self, says: &mut Value, [open, encrypted]: [&str; 2]) {
        let Some(says) = says.as_object_mut() else {
            return;
        };
        let (field, value, other) = match self {
            Self::Open(uri) => (open, uri.as_str().into(), encrypted),
            Self::Encrypted(file) => (encrypted, file, open),
        };
        says.remove(other);
        says.insert(field.to_owned(), value);
    }
}

/// A message that the user sends, and those of its files that are here.
struct Outgoing {
    content: Value,
    files: Vec<FileRecord>,
}

impl Outgoing {
    /// Its own file, and the small version of an image.
    ///
    /// Fails when the file is not on this phone.
    fn loads(&self, is_encrypted: bool) -> Result<(Load<'_>, Option<Load<'_>>)> {
        let (content, info) = (&self.content, &self.content["info"]);
        let is_shown = is_shown_image(content);
        let find = |is_small| {
            let mut files = self.files.iter();
            files.find(|file| here::message_of(file, is_small).is_some())
        };
        let own = Load {
            file: find(false).ok_or_else(|| UsirError::not_found("the file of the message is not on this phone"))?,
            media_type: info["mimetype"].as_str(),
            lane: match is_shown || role_of(content) == Some(FileRole::Voice) {
                true => Lane::InSight,
                false => Lane::Other,
            },
            is_encrypted,
            shown_at: file_of(content).map(|file| file.uri),
        };
        let small = find(true).filter(|_| is_shown).map(|file| Load {
            file,
            media_type: info["thumbnail_info"]["mimetype"].as_str(),
            lane: Lane::InSight,
            is_encrypted,
            shown_at: small_of(content).map(|small| small.uri),
        });
        Ok((own, small))
    }

    /// What it says when they are there.
    fn says(self, own: There, small: Option<There>) -> Value {
        let mut content = self.content;
        own.write(&mut content, ["url", "file"]);
        if let Some((small, info)) = small.zip(content.get_mut("info")) {
            small.write(info, ["thumbnail_url", "thumbnail_file"]);
        }
        content
    }
}

/// A file that goes to the server.
struct Load<'a> {
    file: &'a FileRecord,
    media_type: Option<&'a str>,
    lane: Lane,
    is_encrypted: bool,
    /// Where its message has said so far that it is. The server may have that
    /// message, when nobody has heard its answer.
    shown_at: Option<MediaUri>,
}

impl Load<'_> {
    fn is_shown_at(&self, uri: &MediaUri) -> bool {
        self.shown_at.as_ref() == Some(uri)
    }

    /// `None` for one that is encrypted: nobody but those with the key is to
    /// know what it is.
    fn media_type(&self) -> Option<&str> {
        let media_type = self.media_type.unwrap_or(ANYTHING);
        (!self.is_encrypted).then_some(media_type)
    }

    /// Where it is, when a message can go out with that at `now`.
    fn there(&self, now: Timestamp) -> Option<There> {
        Address::of(self.file).filter(|at| at.is_good_for(self, now))?.says()
    }
}

/// A [`Load`] whose turn it is.
struct Trip<'a> {
    load: Load<'a>,
    used_for: &'a MediaUse,
    /// Also when the message goes meanwhile this has all of the file.
    reader: Arc<dyn FileReader>,
    leaving: Leaving,
}

/// Why a file did not get there.
enum Trouble {
    /// It cannot go to this address, but perhaps to another one.
    Address(UsirError),
    Other(UsirError),
}

impl From<UsirError> for Trouble {
    fn from(error: UsirError) -> Self {
        Self::Other(error)
    }
}

impl Media {
    /// Has the files of a message on the account's server, `used_for` that
    /// message. The answer is the content of the message with where they are,
    /// and how to read them if they are encrypted; everything else in it stays
    /// as it is in the archive. For a message without a file that is all.
    ///
    /// It can be called as often as it takes to send the message, and dropped
    /// anywhere, but not twice at the same time. It answers at once when
    /// everything is there, as [`Self::uploaded`] does, and says the same as
    /// long as the server keeps it. [`Self::state`] and [`Self::progress`] say
    /// how it goes.
    ///
    /// [`Self::let_go`] knows of it from this call on, also before anybody
    /// waits for the answer. So whoever finds that the message is still to go,
    /// and calls this before anybody else can take it back, is never too late
    /// to hear of that.
    ///
    /// When the message goes out what this has answered has to be its content
    /// in the archive already. The server may have the message then without
    /// anybody hearing of it, and those who see it need the files that it
    /// shows; what no message has shown makes room for the next attempt.
    ///
    /// # Errors
    ///
    /// - `NotFound` when the message or its file is not on this phone any
    ///   more;
    /// - `Cancelled` when [`Self::let_go`] has stopped this;
    /// - what the server refuses it with ([`ServerApi::declare_media`]);
    /// - what the archive fails with.
    ///
    /// Whoever sends the message tries again later when the error is
    /// retryable.
    ///
    /// [`ServerApi::declare_media`]: usir_types::ServerApi::declare_media
    pub fn upload(
        &self,
        conversation: &ConversationId,
        message: &MessageId,
        used_for: &MediaUse,
        is_encrypted: bool,
    ) -> impl Future<Output = Result<Value>> + Send {
        let (uploading, stopped) = self.expected.upload(conversation, message);
        let upload = async move {
            let out = self.outgoing(conversation, message).await?;
            if role_of(&out.content).is_none() {
                return Ok(out.content);
            }
            let which = |is_small| Which::of(conversation, message, is_small);
            let (own, small) = out.loads(is_encrypted)?;
            let own = self.carry(which(false), own, used_for);
            let small = OptionFuture::from(small.map(|small| self.carry(which(true), small, used_for)));
            let small = async { small.await.transpose() };
            let (own, small) = futures::try_join!(own, small)?;
            Ok(out.says(own, small))
        };
        async move {
            let _uploading = uploading;
            match Abortable::new(upload, stopped).await {
                Ok(content) => content,
                Err(_) => {
                    let text = "the message was taken back";
                    Err(UsirError::new(ErrorKind::Cancelled, CANCELLED, text))
                }
            }
        }
    }

    /// What [`Self::upload`] answers when it has nothing to do any more;
    /// `None` when it has. This never waits for the network.
    ///
    /// # Errors
    ///
    /// `NotFound` when the message or its file is not on this phone any more,
    /// and what the archive fails with.
    pub async fn uploaded(
        &self,
        conversation: &ConversationId,
        message: &MessageId,
        is_encrypted: bool,
    ) -> Result<Option<Value>> {
        let out = self.outgoing(conversation, message).await?;
        if role_of(&out.content).is_none() {
            return Ok(Some(out.content));
        }
        let (own, small) = out.loads(is_encrypted)?;
        let now = self.parts.clock.now();
        let (own, small) = (own.there(now), small.map(|small| small.there(now)));
        Ok(match (own, small) {
            (Some(own), None) => Some(out.says(own, None)),
            (Some(own), Some(Some(small))) => Some(out.says(own, Some(small))),
            _ => None,
        })
    }

    fn spare(&self) -> MutexGuard<'_, Vec<MediaUri>> {
        self.spare.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn outgoing(&self, conversation: &ConversationId, message: &MessageId) -> Result<Outgoing> {
        let content = self.content(conversation, message).await?;
        let messages = std::slice::from_ref(message);
        let files = self.parts.archive.files_of(conversation, messages).await?;
        Ok(Outgoing { content, files })
    }

    /// Has one file on the server.
    async fn carry(&self, which: Which, load: Load<'_>, used_for: &MediaUse) -> Result<There> {
        let clock = &*self.parts.clock;
        if let Some(there) = load.there(clock.now()) {
            return Ok(there);
        }
        let mut address = Address::of(load.file);
        let leaving = self.expected.leave(which, load.file.size);
        let _place = self.places.of(load.lane).await;
        let mut old = address.take_if(|at| !at.is_good_for(&load, clock.now()));
        let trip = Trip {
            reader: self.parts.archive.open_file(&load.file.id).await?,
            load,
            used_for,
            leaving,
        };
        let mut is_second = false;
        loop {
            match self.bring_there(&trip, &mut address, old.take()).await {
                Ok(there) => return Ok(there),
                Err(Trouble::Address(_)) if !is_second => {
                    // Those from before may be of no use either.
                    self.spare().clear();
                    (is_second, old) = (true, address.take());
                }
                Err(Trouble::Address(error) | Trouble::Other(error)) => return Err(error),
            }
        }
    }

    /// Goes on from what is noted of a file: it needs an address, the server
    /// has to know what will be there, and then the file goes there. `old` is
    /// the address that it does not go to any more.
    async fn bring_there(
        &self,
        trip: &Trip<'_>,
        noted: &mut Option<Address>,
        old: Option<Address>,
    ) -> Result<There, Trouble> {
        let (parts, load) = (&self.parts, &trip.load);
        let (id, now) = (&load.file.id, parts.clock.now());
        let at = match noted {
            Some(at) => at,
            None => {
                let spare = self.spare().pop();
                let uri = match spare {
                    Some(uri) => uri,
                    None => parts.matrix.reserve_media().await?,
                };
                let at = noted.insert(Address {
                    uri,
                    key: load.is_encrypted.then(|| Key::generate(&*parts.rng)),
                    claim: None,
                    sha256: None,
                });
                let mut mutations = vec![at.note(id)?];
                // Nobody will ever see what is there.
                let unseen = old.filter(|old| !load.is_shown_at(&old.uri));
                if let Some(claim) = unseen.and_then(|old| old.claim).filter(|claim| claim.until > now) {
                    mutations.push(release(&claim)?);
                }
                if let Err(error) = parts.archive.commit(mutations).await {
                    self.spare().push(at.uri.clone());
                    return Err(error.into());
                }
                at
            }
        };

        // An answer may have got lost since the server knows about it.
        let may_be_there = at.claim.is_some();
        if at.claim.is_none() {
            let declaration = MediaDeclaration {
                uri: at.uri.clone(),
                used_for: trip.used_for.clone(),
                size: trip.reader.size(),
                media_type: load.media_type().map(str::to_owned),
            };
            let claim = match parts.server.declare_media(&declaration).await {
                Err(error) if error.code == USIR_MEDIA_ADDRESS_INVALID => return Err(Trouble::Address(error)),
                claim => claim?,
            };
            at.claim = Some(Claim::new(claim, now));
            parts.archive.commit(vec![at.note(id)?]).await?;
        }

        at.sha256 = Some(self.fill(trip, at, may_be_there).await?);
        if let Some(claim) = &mut at.claim {
            claim.has_its_file(parts.clock.now());
        }
        parts.archive.commit(vec![at.note(id)?]).await?;
        let is_kept = |claim: &Claim| parts.clock.now() < claim.until;
        match at.says().filter(|_| at.claim.as_ref().is_some_and(is_kept)) {
            Some(there) => Ok(there),
            None => {
                let text = "the file took longer than the server waits for its message";
                Err(Trouble::Address(UsirError::new(ErrorKind::Network, TIMEOUT, text)))
            }
        }
    }

    /// Has all of the file at this address, and gives the SHA-256 of what is
    /// there. It `may_be_there` already.
    async fn fill(&self, trip: &Trip<'_>, at: &Address, may_be_there: bool) -> Result<String, Trouble> {
        if !may_be_there || !self.is_there(&at.uri).await? {
            match self.send(trip, at).await {
                Ok(sha256) => return Ok(sha256),
                // An earlier attempt has got through, or is about to.
                Err(error) if error.code == M_CANNOT_OVERWRITE_MEDIA => {
                    if !self.is_there(&at.uri).await? {
                        let text = "an earlier upload is still going on";
                        return Err(UsirError::new(ErrorKind::Unavailable, M_NOT_YET_UPLOADED, text).into());
                    }
                }
                Err(error) if matches!(error.kind, ErrorKind::NotFound | ErrorKind::InvalidInput) => {
                    return Err(Trouble::Address(error));
                }
                Err(error) => return Err(error.into()),
            }
        }
        // What went then has the same bytes.
        let (mut bytes, sha256) = pieces(trip.reader.clone(), at.key.as_ref(), Arc::default());
        while bytes.try_next().await?.is_some() {}
        Ok(sha256.await.map_err(|_| UsirError::internal("a file without an end"))?)
    }

    /// Whether the server has all of the file at `uri`, which is one of the
    /// account's own.
    async fn is_there(&self, uri: &MediaUri) -> Result<bool, Trouble> {
        let parts = &self.parts;
        let answer = timeout(&*parts.clock, FIRST_BYTES, parts.matrix.download_media(uri)).await;
        match answer.map_err(UsirError::from)? {
            Ok(_) => Ok(true),
            Err(error) if error.code == M_NOT_YET_UPLOADED => Ok(false),
            Err(error) if error.kind == ErrorKind::NotFound => Err(Trouble::Address(error)),
            Err(error) => Err(Trouble::Other(error)),
        }
    }

    /// Uploads a file, and gives the SHA-256 of what went.
    async fn send(&self, trip: &Trip<'_>, at: &Address) -> Result<String> {
        let (parts, size) = (&self.parts, trip.reader.size());
        let progress = trip.leaving.progress();
        let (bytes, sha256) = pieces(trip.reader.clone(), at.key.as_ref(), progress.clone());
        let media_type = trip.load.media_type().unwrap_or(ANYTHING);
        let upload = parts.matrix.upload_media(&at.uri, media_type, size, bytes);
        let stalls = pin!(stalls(&*parts.clock, progress.subscribe(), size));
        let changes = pin!(changes(&*parts.connectivity));
        match select(upload, select(stalls, changes)).await {
            Either::Left((taken, _)) => taken?,
            Either::Right((Either::Left((elapsed, _)), _)) => return Err(elapsed.into()),
            Either::Right((Either::Right((error, _)), _)) => return Err(error),
        }
        let early = |_| UsirError::internal("the server took a file before it had all of it");
        sha256.await.map_err(early)
    }
}

/// The bytes of a file as they go to the server, and the SHA-256 of them all
/// once they are gone.
fn pieces(
    reader: Arc<dyn FileReader>,
    key: Option<&Key>,
    progress: Arc<watch::Sender<Progress>>,
) -> (MediaStream, oneshot::Receiver<String>) {
    let (ends, sha256) = oneshot::channel();
    let size = reader.size();
    let gone = move |done| {
        progress.send_replace(Progress {
            done,
            total: Some(size),
            leaves: true,
        })
    };
    gone(0);
    let begin = (Encryption::new(key), ends);
    let next = move |(at, sealing): (u64, Option<(Encryption, oneshot::Sender<String>)>)| {
        let (reader, gone) = (reader.clone(), gone.clone());
        async move {
            let Some((mut encryption, ends)) = sealing else {
                return Ok(None);
            };
            let mut piece = reader.read_at(at, PIECE).await?;
            encryption.seal(&mut piece);
            let at = at + piece.len() as u64;
            gone(at);
            // Whoever knows how many there are does not ask for more.
            let sealing = match at < size {
                true => Some((encryption, ends)),
                false => {
                    let _ = ends.send(encryption.sha256());
                    None
                }
            };
            Ok(Some((piece, (at, sealing))))
        }
    };
    (try_unfold((0, Some(begin)), next).boxed(), sha256)
}

/// Ends when the phone has another network than it had at first, or none. What
/// is on its way over the last one may never get there, and nothing says so.
async fn changes(connectivity: &dyn Connectivity) -> UsirError {
    let mut later = connectivity.subscribe().skip(1);
    if later.next().await.is_none() {
        pending::<()>().await;
    }
    UsirError::new(ErrorKind::Network, NETWORK, "the phone has another network")
}

/// How long after the network has taken the end of a file of so many bytes the
/// server has to have answered.
pub(crate) fn last_bytes_within(size: u64) -> Duration {
    let all = LAST_BYTES.saturating_add(Duration::from_secs(size / BYTES_PER_SECOND));
    all.min(LONGEST_LAST_BYTES)
}

/// Ends when a file of so many bytes does not go on any more.
async fn stalls(clock: &dyn Clock, mut progress: watch::Receiver<Progress>, size: u64) -> Elapsed {
    loop {
        let within = match progress.borrow_and_update().done < size {
            true => NO_MORE_BYTES,
            false => last_bytes_within(size),
        };
        match timeout(clock, within, progress.changed()).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => pending().await,
            Err(elapsed) => return elapsed,
        }
    }
}
