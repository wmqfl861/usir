// SPDX-License-Identifier: AGPL-3.0-only

//! Brings the files of messages from the servers. How they get there is in
//! [`crate::upload`].

use std::future::pending;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::{Abortable, join};
use futures::stream::{BoxStream, FuturesUnordered, empty, iter, unfold};
use futures::{StreamExt, TryStreamExt};
use serde_json::Value;
use tokio::sync::{Semaphore, SemaphorePermit, watch};
use usir_types::archive::{Archive, ArchiveChange, FileRole, MessageRecord};
use usir_types::clock::timeout;
use usir_types::content::{MAX_SHOWN_BYTES, MAX_SMALL_BYTES, is_shown_image, role_of};
use usir_types::error::codes::CANCELLED;
use usir_types::media::{MediaDownload, MediaUri};
use usir_types::{
    Clock, Connectivity, ConversationId, ErrorKind, FileId, MatrixGateway, MessageId, Result, Rng, ServerApi, UsirError,
};

use crate::avatar::Avatars;
use crate::cipher::Decryption;
use crate::codes::NOT_AS_SENT;
use crate::content::{RemoteFile, file_of, small_of};
use crate::expected::{Asks, Expected, Files, Job, Lane, Outcome, Progress, State, Which};
use crate::here;
use crate::image::small_version_of;
use crate::intake::{Source, blocking, delete, put_file, unreadable};
use crate::picture::{Kind, Picture};

/// How large a file is at most whose message does not say it: what a server
/// takes by default.
const MAX_FILE_BYTES: u64 = 100 << 20;

/// How long the server has for the first bytes of a small file. It gives none
/// before it has all of them, and they may be on another server.
pub(crate) const FIRST_BYTES: Duration = Duration::from_secs(30);

/// How much more of a file it gets from there in a second at least.
const BYTES_PER_SECOND: u64 = 640 << 10;

/// The longest that it has.
const LONGEST_FIRST_BYTES: Duration = Duration::from_secs(180);

/// How long until a connection counts as broken over which nothing comes.
pub(crate) const NO_MORE_BYTES: Duration = Duration::from_secs(60);

/// How often at most the app hears how far a file is.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// What [`Media`] works with.
#[derive(Clone)]
pub struct Parts {
    /// The account's server.
    pub matrix: Arc<dyn MatrixGateway>,
    /// Our modules there, which know what the files are for.
    pub server: Arc<dyn ServerApi>,
    /// Where the messages are, and their files.
    pub archive: Arc<dyn Archive>,
    /// Time.
    pub clock: Arc<dyn Clock>,
    /// What the keys are made with.
    pub rng: Arc<dyn Rng>,
    /// Whether there is a network at all.
    pub connectivity: Arc<dyn Connectivity>,
}

/// What brings the files of messages for one login, and takes those of the
/// user to the server. A clone is the same.
#[derive(Clone)]
pub struct Media {
    pub(crate) parts: Parts,
    pub(crate) expected: Expected,
    pub(crate) places: Arc<Places>,
    pub(crate) avatars: Arc<Avatars>,
    /// Addresses on the server to which nothing went, because the archive
    /// could not note them. An account can have few of those
    /// (`max_pending_media_uploads` of Synapse), and on a phone without space
    /// there would be one more with each attempt.
    pub(crate) spare: Arc<Mutex<Vec<MediaUri>>>,
}

/// How much happens at a time of what takes a lot of the network or of the
/// memory.
pub(crate) struct Places {
    picture: Arc<Semaphore>,
    in_sight: Semaphore,
    other: Semaphore,
}

impl Places {
    fn new() -> Self {
        Self {
            // An image of the camera takes up to 256 MB to unpack.
            picture: Arc::new(Semaphore::new(1)),
            in_sight: Semaphore::new(Lane::InSight.at_once()),
            other: Semaphore::new(Lane::Other.at_once()),
        }
    }

    /// Runs `work`, which unpacks an image, where that holds nothing up, once
    /// no other one is at that. It comes to its end also when nobody waits for
    /// the answer any more, and has its place until then.
    pub(crate) async fn unpack<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let alone = self.picture.clone().acquire_owned().await;
        blocking(move || {
            let _alone = alone;
            work()
        })
        .await
    }

    /// Waits until there is one for a file that goes to the server. It is free
    /// again when the answer is dropped.
    pub(crate) async fn of(&self, lane: Lane) -> Option<SemaphorePermit<'_>> {
        let places = match lane {
            Lane::InSight => &self.in_sight,
            Lane::Other => &self.other,
        };
        places.acquire().await.ok()
    }
}

impl Media {
    /// Goes on with what is `expected`, once somebody calls [`Self::run`].
    pub fn new(parts: Parts, expected: Expected) -> Self {
        let places = Arc::new(Places::new());
        Self {
            parts,
            expected,
            places,
            avatars: Arc::default(),
            spare: Arc::default(),
        }
    }

    /// Brings what is asked for, and tells the server which events show the
    /// files that went there, until this is dropped. For one caller only.
    /// Without a network everything waits for one.
    pub async fn run(self) {
        join(self.bring_all(), self.keep_telling()).await;
    }

    async fn bring_all(&self) {
        let Parts {
            archive,
            clock,
            connectivity,
            ..
        } = &self.parts;
        let mut network = connectivity.subscribe();
        let mut is_online = connectivity.current().is_online();
        let mut changes = archive.changes();
        self.expected.change(|files| {
            files.begin();
            false
        });
        let mut news = self.expected.follow();
        let mut at_work = FuturesUnordered::new();
        loop {
            news.mark_unchanged();
            if is_online {
                at_work.extend(self.next_ones().into_iter().map(|job| self.work(job)));
            }
            let wait = self.expected.now(|files| files.wait(clock.now()));
            let again = async {
                match wait {
                    Some(wait) => clock.sleep(wait).await,
                    None => pending().await,
                }
            };
            tokio::select! {
                // Whether there is a network has to be known before one begins.
                biased;
                Some(state) = network.next() => {
                    if is_online != state.is_online() {
                        is_online = state.is_online();
                        self.expected.change(|files| {
                            files.begin_anew();
                            false
                        });
                    }
                }
                Some(()) = at_work.next() => {}
                Ok(()) = news.changed() => {}
                Some(changes) = changes.next() => self.give_up_what_went(&changes).await,
                () = again => {}
            }
        }
    }

    /// Stops the files of messages that these changes have deleted, or that
    /// were taken back.
    async fn give_up_what_went(&self, changes: &[ArchiveChange]) {
        for change in changes {
            for which in self.expected.now(|files| files.concerned(change)) {
                if let Ok(None) = self.message(&which.conversation, &which.message).await {
                    self.expected.change(|files| files.give_up(&which));
                }
            }
        }
    }

    /// What there is a place for now.
    fn next_ones(&self) -> Vec<Job> {
        let now = self.parts.clock.now();
        let mut jobs = Vec::new();
        self.expected.change(|files| {
            for lane in Lane::ALL {
                while let Some(job) = files.next(lane, now) {
                    jobs.push(job);
                }
            }
            false
        });
        jobs
    }

    /// Tries once to bring a file.
    async fn work(&self, job: Job) {
        let number = job.number();
        let Job {
            which,
            stopped,
            progress,
            ..
        } = job;
        let tries = async {
            loop {
                // As the message is now: it can have come again since somebody
                // asked, and tell of another place.
                let content = match self.message(&which.conversation, &which.message).await {
                    Ok(Some(record)) => record.content,
                    Ok(None) => return (Value::Null, Outcome::Done),
                    Err(error) => return (Value::Null, Outcome::Failed(error)),
                };
                match self.bring(&which, &content, &progress).await {
                    // That has just happened.
                    Ok(None) => progress.send_replace(Progress::default()),
                    Ok(Some(outcome)) => return (content, outcome),
                    Err(error) => return (content, Outcome::Failed(error)),
                };
            }
        };
        let Ok((content, outcome)) = Abortable::new(tries, stopped).await else {
            return;
        };
        let now = self.parts.clock.now();
        self.expected
            .change(|files| files.settle(&which, number, &content, outcome, now));
    }

    /// Brings `which`, whose message says `content`. `None` when it does not
    /// say so any more by the time that the file is here.
    async fn bring(
        &self,
        which: &Which,
        content: &Value,
        progress: &watch::Sender<Progress>,
    ) -> Result<Option<Outcome>> {
        let Parts {
            matrix, archive, clock, ..
        } = &self.parts;
        let Which {
            conversation,
            message,
            is_small,
        } = which;
        if here::find(&**archive, conversation, message, *is_small)
            .await?
            .is_some()
        {
            return Ok(Some(Outcome::Done));
        }
        let Some(wanted) = Wanted::of(content, *is_small) else {
            return Ok(Some(Outcome::Gone));
        };

        let RemoteFile {
            uri,
            secret,
            size: said,
        } = &wanted.file;
        let answer = timeout(&**clock, first_bytes_within(*said), matrix.download_media(uri)).await?;
        let MediaDownload { size, mut bytes } = match answer {
            Err(error) if error.kind == ErrorKind::NotFound => return Ok(Some(Outcome::Gone)),
            answer => answer?,
        };
        let total = size.or(*said);
        if total.is_some_and(|total| total > wanted.most) {
            return Err(not_as_sent("it is too large"));
        }

        let mut writer = archive.create_file(total).await?;
        let mut decryption = secret.as_ref().map(Decryption::new);
        let mut small = Vec::new();
        let mut done = 0;
        while let Some(mut piece) = timeout(&**clock, NO_MORE_BYTES, bytes.try_next()).await?? {
            done += piece.len() as u64;
            if done > wanted.most {
                return Err(not_as_sent("it is larger than its message says"));
            }
            if let Some(decryption) = &mut decryption {
                decryption.open(&mut piece);
            }
            writer.write(&piece).await?;
            if *is_small {
                small.append(&mut piece);
            }
            progress.send_replace(Progress {
                done,
                total,
                leaves: false,
            });
        }
        if !decryption.is_none_or(Decryption::is_right) {
            return Err(not_as_sent("it has another hash than its message says"));
        }
        if *is_small && !Picture::of(&small).is_some_and(|picture| picture.is_small()) {
            return Err(not_as_sent("it is no small version of an image"));
        }
        writer.finish().await?;
        let mut files = vec![(writer.id().clone(), wanted.role)];
        if wanted.is_image {
            // Without one the app has to say that there is an image.
            let small = self.make_small(which, writer.id()).await.ok().flatten();
            files.extend(small.map(|small| (small, FileRole::Small)));
        }
        self.put(which, &wanted.file, files).await
    }

    /// Makes the small version of the image in the file `id`, which is to be
    /// that of the message of `which`, in a file that is nobody's yet. `None`
    /// when there is one already, or when the image needs none, or cannot be
    /// unpacked.
    async fn make_small(&self, which: &Which, id: &FileId) -> Result<Option<FileId>> {
        let archive = &self.parts.archive;
        let is_here = here::find(&**archive, &which.conversation, &which.message, true);
        if is_here.await?.is_some() {
            return Ok(None);
        }
        let image = archive.open_file(id).await?;
        // For what is no image at all, no other one has to wait.
        if Kind::of(&image.read_at(0, Kind::BEGINNING).await?).is_none() {
            return Ok(None);
        }
        let size = image.size();
        let small = move || small_version_of(Source::Kept(image).open()?, size).map_err(unreadable);
        match self.places.unpack(small).await? {
            Some(small) => self.write(&small.bytes).await.map(Some),
            None => Ok(None),
        }
    }

    /// Writes `bytes` into a new file of the archive that is nobody's yet.
    pub(crate) async fn write(&self, bytes: &[u8]) -> Result<FileId> {
        let mut writer = self.parts.archive.create_file(Some(bytes.len() as u64)).await?;
        writer.write(bytes).await?;
        writer.finish().await?;
        Ok(writer.id().clone())
    }

    /// Has the message of `which` own these `files`, which came of the one
    /// that it `said`. `None` when it tells of another one by now: one that
    /// somebody vouches for can have taken the place of one that nobody did,
    /// and must not get what came with that.
    async fn put(&self, which: &Which, said: &RemoteFile, files: Vec<(FileId, FileRole)>) -> Result<Option<Outcome>> {
        let archive = &self.parts.archive;
        let mut is_its = self.tells_of(which, said).await;
        if let Ok(true) = is_its {
            let put = |(id, role): &(FileId, FileRole)| put_file(id, &which.conversation, &which.message, *role);
            is_its = match archive.commit(files.iter().map(put).collect()).await {
                // That can have happened in between.
                Ok(_) => self.tells_of(which, said).await,
                Err(error) => Err(error),
            };
        }
        if let Ok(true) = is_its {
            return Ok(Some(Outcome::Done));
        }
        // Otherwise they go when the archive is opened next.
        let _ = archive
            .commit(files.into_iter().map(|(id, _)| delete(id)).collect())
            .await;
        match is_its {
            Ok(_) => Ok(None),
            // The message went meanwhile, or was taken back.
            Err(error) if error.kind == ErrorKind::NotFound => Ok(Some(Outcome::Done)),
            Err(error) => Err(error),
        }
    }

    /// Whether the message of `which` is there and says that this is `file`.
    async fn tells_of(&self, which: &Which, file: &RemoteFile) -> Result<bool> {
        let message = self.message(&which.conversation, &which.message).await?;
        let said = message.and_then(|message| which.said_in(&message.content));
        Ok(said.as_ref() == Some(file))
    }

    /// Has the file of a message come to this phone, unless it is here or on
    /// its way. [`Self::state`] says how it goes.
    ///
    /// # Errors
    ///
    /// `NotFound` when there is no such message, or when it has no file on a
    /// server, and when the archive cannot be read.
    pub async fn fetch(&self, conversation: &ConversationId, message: &MessageId) -> Result<()> {
        let archive = &*self.parts.archive;
        let content = self.content(conversation, message).await?;
        let file = Wanted::of(&content, false).ok_or_else(|| UsirError::not_found("no file of it is on a server"))?;
        if here::file(archive, conversation, message).await?.is_none() {
            let which = Which::of(conversation, message, false);
            self.expected.change(|files| files.ask(which, file.lane, Asks::User));
        }
        Ok(())
    }

    /// How many bytes of the file of a message have come so far, or have gone
    /// when it `leaves`; 0 when it does not do so now.
    pub(crate) fn moved(&self, conversation: &ConversationId, message: &MessageId, leaves: bool) -> u64 {
        let which = Which::of(conversation, message, false);
        let progress = self.expected.now(|files| files.progress(&which));
        let progress = progress.map(|progress| *progress.borrow());
        progress
            .filter(|progress| progress.leaves == leaves)
            .map_or(0, |progress| progress.done)
    }

    /// Stops the file of a message that is coming.
    pub fn cancel(&self, conversation: &ConversationId, message: &MessageId) {
        let which = Which::of(conversation, message, false);
        self.expected.change(|files| files.give_up(&which));
    }

    /// How the file of `message` is that is not here, or that is just leaving;
    /// `None` when nobody has asked for it. The same message can come again and
    /// tell of another place on a server: what is wrong with the one before
    /// does not count there.
    pub fn state(&self, message: &MessageRecord) -> Option<State> {
        let which = Which::of(&message.conversation, &message.id, false);
        self.expected.now(|files| files.state(&which, &message.content))
    }

    /// The messages in a conversation whose [`Self::state`] changes from now
    /// on, unless that is because the message itself does. Also one that has
    /// its old state again by the time that this is read: the app may have
    /// shown it as it was in between.
    pub fn news(&self, conversation: &ConversationId) -> BoxStream<'static, MessageId> {
        let conversation = conversation.clone();
        let mut files = self.expected.follow();
        let heard = files.borrow_and_update().changes();
        let next = move |(mut files, heard): (watch::Receiver<Files>, u64)| {
            let conversation = conversation.clone();
            async move {
                files.changed().await.ok()?;
                let (changed, now) = {
                    let files = files.borrow_and_update();
                    (files.changed_since(heard, &conversation), files.changes())
                };
                Some((iter(changed), (files, now)))
            }
        };
        unfold((files, heard), next).flatten().boxed()
    }

    /// How much of the file of a message has come or left: now, and then every
    /// tenth of a second at most. Ends when it is not on its way any more.
    pub fn progress(&self, conversation: &ConversationId, message: &MessageId) -> BoxStream<'static, Progress> {
        let which = Which::of(conversation, message, false);
        let Some(progress) = self.expected.now(|files| files.progress(&which)) else {
            return empty().boxed();
        };
        let clock = self.parts.clock.clone();
        let next = move |(mut progress, is_first): (watch::Receiver<Progress>, bool)| {
            let clock = clock.clone();
            async move {
                if !is_first {
                    clock.sleep(PROGRESS_EVERY).await;
                    progress.changed().await.ok()?;
                }
                let now = *progress.borrow_and_update();
                Some((now, (progress, false)))
            }
        };
        unfold((progress, true), next).boxed()
    }

    /// The bytes of the small version of a message's image
    /// ([`SMALL`](crate::picture::SMALL)). They come from the server when they
    /// are not here. For an image that has none there this phone makes one as
    /// soon as the image itself is here, and that comes for this when it is not
    /// large.
    ///
    /// # Errors
    ///
    /// With what the server says when they do not come, `Unsupported` when
    /// there is none before the user has asked for the image, or none at all,
    /// and `Cancelled` when the app has asked for many others since.
    pub async fn small(&self, conversation: &ConversationId, message: &MessageId) -> Result<Vec<u8>> {
        let archive = &*self.parts.archive;
        if let Some(small) = here::small(archive, conversation, message).await? {
            return Ok(small);
        }
        let content = self.content(conversation, message).await?;
        let has_none = || UsirError::unsupported("a small version of an image that has none");
        let mut error = has_none();
        for is_small in [true, false] {
            let Some(wanted) = Wanted::of(&content, is_small).filter(Wanted::is_for_lists) else {
                continue;
            };
            let which = Which::of(conversation, message, is_small);
            match self.wait_for(which, &content, wanted.lane).await {
                // The image itself may be there all the same.
                Some(State::Gone) => error = UsirError::not_found("the image is not there any more"),
                Some(State::Failed(why)) if why.code == NOT_AS_SENT => error = why,
                Some(State::Failed(why)) => return Err(why),
                Some(State::Coming | State::Leaving) | None => match here::small(archive, conversation, message).await?
                {
                    Some(small) => return Ok(small),
                    // It has come, and can neither stand in a list nor be made
                    // smaller.
                    None if here::find(archive, conversation, message, is_small).await?.is_some() => error = has_none(),
                    // The image itself would only come before those that the
                    // user looks at now.
                    None => return Err(UsirError::new(ErrorKind::Cancelled, CANCELLED, "others came first")),
                },
            }
        }
        Err(error)
    }

    /// Waits until `which` has come, whose message says `content`. Says what
    /// became of it when it has not.
    async fn wait_for(&self, which: Which, content: &Value, lane: Lane) -> Option<State> {
        let state = self.expected.now(|files| files.state(&which, content));
        if state.as_ref().is_some_and(State::is_final) {
            return state;
        }
        self.expected.change(|files| files.ask(which.clone(), lane, Asks::List));
        self.outcome(&which, content).await
    }

    /// Waits until `which`, whose message says `content`, is not coming any
    /// more. Says what became of it when it did not come, or when it is just
    /// leaving.
    pub(crate) async fn outcome(&self, which: &Which, content: &Value) -> Option<State> {
        let mut news = self.expected.follow();
        let files = news.wait_for(|files| !files.is_coming(which)).await.ok()?;
        files.state(which, content)
    }

    /// The message, unless it went or was taken back.
    async fn message(&self, conversation: &ConversationId, message: &MessageId) -> Result<Option<MessageRecord>> {
        let record = self.parts.archive.message(conversation, message).await?;
        Ok(record.filter(|record| record.recalled_by().is_none()))
    }

    pub(crate) async fn content(&self, conversation: &ConversationId, message: &MessageId) -> Result<Value> {
        let record = self.message(conversation, message).await?;
        Ok(record.ok_or_else(|| UsirError::not_found("no such message"))?.content)
    }
}

/// A file on a server that a message tells of, and what it is to that.
struct Wanted {
    file: RemoteFile,
    role: FileRole,
    lane: Lane,
    /// How many bytes it has at most.
    most: u64,
    /// Whether it is an image that the app shows, and not the small version of
    /// one.
    is_image: bool,
}

impl Wanted {
    /// The file of a message with this content, or the small version of its
    /// image. `None` when it does not say where on a server that is.
    fn of(content: &Value, is_small: bool) -> Option<Self> {
        if is_small {
            let file = small_of(content)?;
            let most = file.size.unwrap_or(MAX_SMALL_BYTES);
            return (most <= MAX_SMALL_BYTES).then_some(Self {
                file,
                role: FileRole::Small,
                lane: Lane::InSight,
                most,
                is_image: false,
            });
        }
        let (file, role) = (file_of(content)?, role_of(content)?);
        let is_image = is_shown_image(content);
        let (lane, most) = match is_image || role == FileRole::Voice {
            true => (Lane::InSight, MAX_SHOWN_BYTES),
            false => (Lane::Other, MAX_FILE_BYTES),
        };
        Some(Self {
            most: file.size.unwrap_or(most),
            is_image,
            file,
            role,
            lane,
        })
    }

    /// Whether it comes as soon as a list shows the message: a small version,
    /// and an image with no more bytes than one.
    fn is_for_lists(&self) -> bool {
        let is_light = self.file.size.is_some_and(|size| size <= MAX_SMALL_BYTES);
        self.role == FileRole::Small || self.is_image && is_light
    }
}

/// How long until the first bytes of a file have to come that has so many, as
/// its message says.
fn first_bytes_within(size: Option<u64>) -> Duration {
    let more = size.map(|size| Duration::from_secs(size / BYTES_PER_SECOND));
    let all = more.map(|more| FIRST_BYTES.saturating_add(more));
    all.unwrap_or(LONGEST_FIRST_BYTES).min(LONGEST_FIRST_BYTES)
}

fn not_as_sent(why: &str) -> UsirError {
    let message = format!("the server has another file: {why}");
    UsirError::new(ErrorKind::Internal, NOT_AS_SENT, message)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use futures::FutureExt;

    use super::*;

    /// One that nobody waits for any more takes as much memory.
    #[tokio::test]
    async fn an_image_has_its_place_until_it_is_unpacked() {
        let places = Places::new();
        let (go_on, waits) = channel::<()>();
        let first = places.unpack(move || Ok(waits.recv().is_err()));
        assert_eq!(first.now_or_never(), None);
        assert_eq!(places.picture.available_permits(), 0);
        drop(go_on);
        assert_eq!(places.unpack(|| Ok("the next one")).await, Ok("the next one"));
    }
}
