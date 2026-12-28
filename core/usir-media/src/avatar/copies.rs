// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures of accounts and communities that the app shows. This phone
//! has a small copy of each, for as long as there is room.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::future::{BoxFuture, Shared, WeakShared};
use futures::{FutureExt, StreamExt, TryStreamExt};
use tokio::sync::oneshot;
use usir_types::archive::{FileOwner, Mutation};
use usir_types::clock::timeout;
use usir_types::error::codes::CANCELLED;
use usir_types::media::{MediaDownload, MediaUri};
use usir_types::{ErrorKind, Result, Timestamp, UsirError};

use super::{QUALITY, SIZE};
use crate::bare::Bare;
use crate::expected::wait_after;
use crate::here;
use crate::image::unpacked;
use crate::intake::blocking;
use crate::media::{FIRST_BYTES, Media, NO_MORE_BYTES, Parts};
use crate::picture::Picture;

/// How many bytes one has at most on its server. Not every program makes them
/// small.
const MOST_BYTES: u64 = 10 << 20;

/// How many bytes one can have to stay as it is: as many as [`SIZE`] takes
/// without any packing.
const LIGHT_BYTES: u64 = 1 << 20;

/// How many bytes all copies on this phone have together at most.
const ALL_BYTES: u64 = 50 << 20;

/// How many come at a time.
const AT_ONCE: usize = 4;

/// How many wait at most. The user has scrolled past the older ones long ago.
const MOST_WAITING: usize = 60;

/// For how long nobody asks the server again for one that it does not have.
const MISSING_FOR: Duration = Duration::from_secs(5 * 60);

/// The pictures that are on their way to this phone, and those that do not
/// come.
#[derive(Default)]
pub(crate) struct Avatars {
    coming: Mutex<BTreeMap<MediaUri, WeakShared<Coming>>>,
    /// What was wrong with each, and when.
    missing: Mutex<BTreeMap<MediaUri, (Timestamp, UsirError)>>,
    turns: Turns,
}

/// One for which everybody waits who has asked for it. It goes on as long as
/// somebody does.
type Coming = BoxFuture<'static, Result<Vec<u8>>>;

impl Avatars {
    /// Why there is no picture at `uri`, if the server has said so just now.
    fn is_missing(&self, uri: &MediaUri, now: Timestamp) -> Option<UsirError> {
        let missing = lock(&self.missing);
        let (since, why) = missing.get(uri)?;
        is_recent(*since, now).then(|| why.clone())
    }

    fn note_missing(&self, uri: &MediaUri, now: Timestamp, why: UsirError) {
        let mut missing = lock(&self.missing);
        missing.retain(|_, (since, _)| is_recent(*since, now));
        missing.insert(uri.clone(), (now, why));
    }
}

fn is_recent(since: Timestamp, now: Timestamp) -> bool {
    // Somebody may have set the clock back.
    now.checked_duration_since(since)
        .is_some_and(|since| since < MISSING_FOR)
}

impl Media {
    /// The picture of an account or of a community at `uri`: an image file of
    /// at most 512 pixels a side, which does not move. It comes from the
    /// account's server when it is not here ([`here::avatar`]).
    ///
    /// # Errors
    ///
    /// `NotFound` when there is none there, or none that the app can show,
    /// `Cancelled` when the app has asked for many others since, and otherwise
    /// what the server says when it does not come.
    pub async fn avatar(&self, uri: &MediaUri) -> Result<Vec<u8>> {
        self.coming(uri).await
    }

    fn coming(&self, uri: &MediaUri) -> Shared<Coming> {
        let mut coming = lock(&self.avatars.coming);
        // Somebody may not have heard yet that one has failed.
        let has_failed = |picture: &Shared<Coming>| picture.peek().is_some_and(Result::is_err);
        if let Some(picture) = coming.get(uri).and_then(WeakShared::upgrade)
            && !has_failed(&picture)
        {
            return picture;
        }
        coming.retain(|_, picture| picture.upgrade().is_some());
        let (media, address) = (self.clone(), uri.clone());
        let picture = async move { media.bring_avatar(&address).await }.boxed().shared();
        coming.extend(picture.downgrade().map(|picture| (uri.clone(), picture)));
        picture
    }

    async fn bring_avatar(&self, uri: &MediaUri) -> Result<Vec<u8>> {
        let Parts { archive, clock, .. } = &self.parts;
        // Without the archive it is only a longer way.
        if let Ok(Some(copy)) = here::avatar(&**archive, uri).await {
            return Ok(copy);
        }
        if let Some(why) = self.avatars.is_missing(uri, clock.now()) {
            return Err(why);
        }
        let mut failures = 0;
        loop {
            let answer = {
                let _turn = self.avatars.turns.next().await?;
                self.is_online().await;
                self.download_avatar(uri).await
            };
            let Err(why) = answer else {
                return answer;
            };
            failures += 1;
            match wait_after(failures, &why) {
                Some(wait) => clock.sleep(wait).await,
                None => {
                    if !why.is_retryable() {
                        self.avatars.note_missing(uri, clock.now(), why.clone());
                    }
                    return Err(why);
                }
            }
        }
    }

    /// Waits until there is a network.
    async fn is_online(&self) {
        let mut network = self.parts.connectivity.subscribe();
        while network.next().await.is_some_and(|state| !state.is_online()) {}
    }

    /// Tries once to get it from the server.
    async fn download_avatar(&self, uri: &MediaUri) -> Result<Vec<u8>> {
        let Parts { matrix, clock, .. } = &self.parts;
        let answer = timeout(&**clock, FIRST_BYTES, matrix.download_media(uri)).await?;
        let MediaDownload { size, mut bytes } = match answer {
            Err(error) if error.kind == ErrorKind::NotFound => return Err(none_there()),
            answer => answer?,
        };
        let mut file = Vec::new();
        let mut is_too_large = size.is_some_and(|size| size > MOST_BYTES);
        while !is_too_large && let Some(piece) = timeout(&**clock, NO_MORE_BYTES, bytes.try_next()).await?? {
            file.extend(piece);
            is_too_large = file.len() as u64 > MOST_BYTES;
        }
        if is_too_large {
            return Err(none_there());
        }
        let copy = {
            let _alone = self.places.picture().await;
            blocking(move || copy_of(file).ok_or_else(none_there)).await?
        };
        self.keep_avatar(uri, &copy).await;
        Ok(copy)
    }

    /// Keeps a copy of the picture at `uri`, if there is room on this phone.
    /// The oldest ones make way for it.
    pub(super) async fn keep_avatar(&self, uri: &MediaUri, copy: &[u8]) {
        // The app shows it all the same.
        let _ = self.put_avatar(uri, copy).await;
    }

    async fn put_avatar(&self, uri: &MediaUri, copy: &[u8]) -> Result<()> {
        let archive = &self.parts.archive;
        let mut writer = archive.create_file(Some(copy.len() as u64)).await?;
        writer.write(copy).await?;
        writer.finish().await?;
        let id = writer.id().clone();
        let owner = FileOwner::Copy {
            name: here::name_of_avatar(uri),
        };
        let put = Mutation::PutFile { id: id.clone(), owner };
        let trim = Mutation::TrimCopies { bytes: ALL_BYTES };
        let kept = archive.commit(vec![put, trim]).await;
        if kept.is_err() {
            // Otherwise it goes when the archive is opened next.
            archive.commit(vec![Mutation::DeleteFile { id }]).await?;
        }
        Ok(())
    }
}

/// What this phone keeps of the picture in `file`, and shows. One that is
/// small already keeps its pixels as they are.
fn copy_of(file: Vec<u8>) -> Option<Vec<u8>> {
    let mut bare = Bare::of(Cursor::new(file)).ok()?;
    let Picture { width, height, .. } = bare.picture();
    if SIZE.holds((width, height)) && bare.size() <= LIGHT_BYTES && !bare.moves() {
        let mut copy = Vec::new();
        bare.read_to_end(&mut copy).ok()?;
        return Some(copy);
    }
    let copy = unpacked(&mut bare, SIZE)?.pack(QUALITY).ok()?;
    Some(copy.bytes)
}

fn none_there() -> UsirError {
    UsirError::not_found("no picture that the app can show")
}

/// Who may ask the server now: so many at a time, and then whoever has come
/// last, as the user looks at that one now.
#[derive(Clone, Default)]
struct Turns(Arc<Mutex<Queue>>);

#[derive(Default)]
struct Queue {
    /// How many have their turn.
    at_work: usize,
    waiting: VecDeque<oneshot::Sender<Turn>>,
}

/// It ends when this is dropped, and the next one has it.
struct Turn(Turns);

impl Turns {
    /// Waits for a turn. Fails with `Cancelled` when too many others have come
    /// since.
    async fn next(&self) -> Result<Turn> {
        let turn = {
            let mut queue = lock(&self.0);
            if queue.at_work < AT_ONCE {
                queue.at_work += 1;
                return Ok(Turn(self.clone()));
            }
            let (calls, turn) = oneshot::channel();
            queue.waiting.retain(|calls| !calls.is_closed());
            queue.waiting.push_back(calls);
            if queue.waiting.len() > MOST_WAITING {
                queue.waiting.pop_front();
            }
            turn
        };
        turn.await
            .map_err(|_| UsirError::new(ErrorKind::Cancelled, CANCELLED, "others came first"))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let next = {
            let mut queue = lock(&self.0.0);
            let next = queue.waiting.pop_back();
            if next.is_none() {
                queue.at_work -= 1;
            }
            next
        };
        if let Some(next) = next {
            // If nobody waits there any more, this ends at once, and the one
            // after that has its turn.
            drop(next.send(Self(self.0.clone())));
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
