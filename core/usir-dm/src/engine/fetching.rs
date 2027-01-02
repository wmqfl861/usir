// SPDX-License-Identifier: AGPL-3.0-only

//! The files that come from a server, and the images that lists show.
//!
//! A file that is wanted comes over a channel when there is one that takes
//! it. Otherwise it comes from the server, if the message says where it is
//! there: [`Downloads`](usir_types::Downloads) brings it. When the one does
//! not have it any more, the other may.
//!
//! The small versions of images that a server has come from there without the
//! engine, once somebody looks at them. It gets them only from the peer's
//! phone.

use serde_json::Value;
use usir_types::archive::FileRole;
use usir_types::content::{MAX_SMALL_BYTES, SaidFile, files_of, has_place};
use usir_types::{ConversationId, ErrorKind, MessageId, Result, UsirError};

use super::Reply;
use super::files::{FileState, Hitch, Key, Want, part_of};
use super::jobs::Done;
use super::slow::Way;
use super::state::{Core, Kept};
use crate::delivery::IncomingMsg;
use crate::frame::FilePart;

/// Somebody who waits for the image that a list shows for a message, which is
/// this one of its files.
pub(super) type Look = (Key, FilePart, Reply<()>);

/// A file that is coming from a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fetch {
    /// Which attempt this is of all to have one come.
    number: u64,
    /// How large the file is.
    bytes: u64,
}

impl Core {
    /// Has the files that are wanted come from the server, if it has them and
    /// no channel brings them, or only slowly.
    pub fn fetch_files(&mut self) {
        if !self.network.is_online() {
            // Nobody can tell which way there will be.
            return;
        }
        let is_due = |want: &&Want| {
            let is_wanted = want.is_for_server() && !self.is_fetched(want);
            is_wanted && (!self.comes_on_channel(want) || self.is_worth_it(want))
        };
        let due = self
            .wants
            .values()
            .filter(is_due)
            .map(|want| (want.key(), want.own_size()));
        for (key, bytes) in due.collect::<Vec<_>>() {
            self.fetched += 1;
            let (number, downloads) = (self.fetched, self.deps.downloads.clone());
            let fetch = Fetch { number, bytes };
            self.fetches.insert(key.clone(), fetch);
            self.jobs.push(async move {
                let result = downloads.download(&key.0, &key.1).await;
                Done::Downloaded(key, fetch, result)
            });
        }
    }

    /// How many bytes the channel has to bring until it is done with the file
    /// of a message. The one with the least to come goes first.
    pub fn to_come(&self, want: &Want) -> u64 {
        let left = |want: &Want| self.moving.left(&want.key()).unwrap_or(want.own_size());
        let place = (left(want), &want.message);
        let others = self.wants_of(&want.chat).filter(|other| self.comes_on_channel(other));
        let before = others.map(|other| (left(other), &other.message));
        let before = before.filter(|other| *other < place).map(|(left, _)| left);
        place.0 + before.sum::<u64>()
    }

    /// Whether the file of a message is coming from the server.
    pub fn is_fetched(&self, want: &Want) -> bool {
        self.fetches.contains_key(&want.key())
    }

    /// The messages of a chat whose files are coming from there.
    pub fn fetched_in(&self, id: &ConversationId) -> impl Iterator<Item = &MessageId> {
        let fetches = self.fetches.keys().filter(move |(chat, _)| chat == id);
        fetches.map(|(_, message)| message)
    }

    /// Whether a channel brings the file of a message, or may in a moment.
    fn comes_on_channel(&self, want: &Want) -> bool {
        let (Some(file), Some(line)) = (want.own_file(), self.lines.get(&want.chat)) else {
            return false;
        };
        let may_take = match line.channel() {
            Some(_) => line.file_limit().is_none_or(|limit| file.size <= limit),
            None => self.waits_for_channel(&want.chat),
        };
        may_take && !want.gone && want.hitch.is_none()
    }

    /// The server gave a file, or it did not.
    pub async fn on_downloaded(&mut self, key: Key, fetch: Fetch, result: Result<()>) {
        if self.fetches.get(&key) != Some(&fetch) {
            // Nobody wanted it any more, or somebody does again.
            return;
        }
        self.fetches.remove(&key);
        if result.is_ok() {
            self.has_gone_beside(&key.0, &key.1, Way::Comes, fetch.bytes);
        }
        let Some(want) = self.wants.get_mut(&key) else {
            return;
        };
        want.on_server = false;
        match result {
            Ok(()) => self.on_updated(vec![key]).await,
            Err(error) => match error.kind {
                ErrorKind::NotFound if want.gone => self.is_settled(&key, FilePart::Whole, Some(FileState::Gone)),
                // The peer's phone may have it.
                ErrorKind::NotFound => {}
                // Somebody else stopped it, as the user could here.
                ErrorKind::Cancelled => drop(self.cancel_download(&key.0, &key.1)),
                _ => want.failed = Some(error),
            },
        }
    }

    /// The file of a message need not come from the server.
    pub fn stop_fetching(&mut self, key: &Key) {
        if self.fetches.remove(key).is_some() {
            self.deps.downloads.cancel(&key.0, &key.1);
        }
    }

    /// A message has come from the server, which has its files as well.
    pub fn came_from_server(&mut self, id: &ConversationId, msg: &IncomingMsg) {
        let key = (id.clone(), msg.id.clone());
        if !has_place(&Value::Object(msg.content.clone())) {
            return;
        }
        if self.wants.get(&key).is_some_and(|want| want.lost.is_some()) {
            // The user can ask for it again.
            self.wants.remove(&key);
        }
        self.server_has(&key);
    }

    /// The user hears from the peer of a chat again, whose server can have
    /// what is still to come.
    pub async fn ask_server_again(&mut self, id: &ConversationId) {
        for key in self.wants_of(id).map(Want::key).collect::<Vec<_>>() {
            let message = self.message(&key.0, &key.1).await.ok().flatten();
            if message.is_some_and(|message| has_place(&message.content)) {
                self.server_has(&key);
            }
        }
    }

    /// The server has the files of a message, if any are still to come.
    /// Whoever looks at a list has the small version come from there.
    pub fn server_has(&mut self, key: &Key) {
        if let Some(want) = self.wants.get_mut(key) {
            (want.on_server, want.failed) = (true, None);
            want.open.retain(|file| file.role != FileRole::Small);
            self.see_whether_all_is_here(key);
        }
    }

    /// Somebody wants to show the image of a message in a list.
    pub async fn look(&mut self, id: ConversationId, message: MessageId, reply: Reply<()>) {
        let key = (id, message);
        // Nobody waits any more when the caller gave up.
        match self.want_look(&key).await {
            Ok(Some(part)) => self.looks.push((key, part, reply)),
            Ok(None) => drop(reply.send(Ok(()))),
            Err(error) => drop(reply.send(Err(error))),
        }
    }

    /// Has the peer's phone give what a list shows for a message, and says
    /// which of its files that is; `None` when it is here.
    async fn want_look(&mut self, key: &Key) -> Result<Option<FilePart>> {
        self.chat(&key.0)?;
        let record = self.message(&key.0, &key.1).await?;
        let content = record.as_ref().map(|record| &record.content);
        let look = content.and_then(|content| look_of(&files_of(content)));
        let (Some(record), Some(look)) = (&record, look) else {
            return Err(UsirError::unsupported("no image that can stand in a list"));
        };
        if !self.lacks(key, &record.content).await?.contains(&look) {
            return Ok(None);
        }
        if !self.peer_gives(&key.0, record) {
            return Err(UsirError::not_found("nobody has the image any more"));
        }
        let want = self.wants.entry(key.clone());
        want.or_insert_with(|| Want::new(key, false, Vec::new())).look_for(look);
        self.unsaved.insert(Kept::Want(key.0.clone(), key.1.clone()));
        Ok(Some(part_of(look.role)))
    }

    /// Answers those who wait for an image that is here now, or that does not
    /// come any more.
    pub fn show_looks(&mut self) {
        for (key, part, reply) in std::mem::take(&mut self.looks) {
            if !self.wants.get(&key).is_some_and(|want| want.brings(part)) {
                drop(reply.send(Ok(())));
            } else if !reply.is_canceled() {
                self.looks.push((key, part, reply));
            }
        }
    }
}

impl Want {
    /// Whether the server is to give its own file, unless a channel does.
    fn is_for_server(&self) -> bool {
        self.on_server && self.own_file().is_some() && !self.has_failed()
    }

    /// The image `look` is to come.
    fn look_for(&mut self, look: SaidFile) {
        if !self.open.contains(&look) {
            self.open.push(look);
        }
        if look.role != FileRole::Small {
            // The peer's phone may have it again.
            (self.whole, self.gone, self.lost) = (true, false, None);
        }
        self.hitch.take_if(|hitch| matches!(hitch, Hitch::Failed(_)));
    }

    /// Whether this file of the message is still to come.
    fn brings(&self, part: FilePart) -> bool {
        let is_it = |file: &SaidFile| part_of(file.role) == part;
        let from_peer = !self.has_failed() && self.for_peer().any(is_it);
        from_peer || (part == FilePart::Whole && self.is_for_server())
    }
}

/// Which file of a message a list shows: the small version of its image, or
/// the image itself when that is no larger.
fn look_of(files: &[SaidFile]) -> Option<SaidFile> {
    let small = files.iter().find(|file| file.role == FileRole::Small);
    let is_small = |file: &&SaidFile| file.role == FileRole::Picture && file.size <= MAX_SMALL_BYTES;
    small.or_else(|| files.iter().find(is_small)).copied()
}
