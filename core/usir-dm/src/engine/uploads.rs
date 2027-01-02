// SPDX-License-Identifier: AGPL-3.0-only

//! The files of this side's messages on their way through the server.
//!
//! It gets them first, and the message that shows them after that. When a
//! channel takes the message meanwhile, the rest of its files stays here.
//! [`Uploads`](usir_types::Uploads) carries them, and knows which ones the
//! server has. For each of them the server hears later which event shows it,
//! or that none does: it keeps a file for a day without either.

use serde_json::Value;
use usir_types::archive::{MessageRecord, Mutation};
use usir_types::content::files_of;
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, Result};

use super::state::{Core, Kept};
use super::tasks::Task;
use crate::delivery::{Delivery, IncomingMsg, Path};

impl Core {
    /// Has the server get the files of the messages in a chat that can only
    /// go there after them.
    pub fn schedule_uploads(&mut self, id: &ConversationId) {
        let now = self.now();
        if let Some(line) = self.lines.get(id) {
            for message in line.to_upload(line.server_use()) {
                self.tasks.ensure(Task::Upload(id.clone(), message.clone()), now);
            }
        }
    }

    /// Ends the uploads that are for nothing now: a channel took the message,
    /// or the user took it back, or it may not go through the server.
    pub fn stop_uploads(&mut self) {
        let is_over = |(id, message): &(&ConversationId, &MessageId)| {
            let server = self.server_use_without_channel(id);
            let line = self.lines.get(*id);
            !line.is_some_and(|line| line.is_to_upload(message, server))
        };
        let over = self.tasks.uploads().filter(is_over);
        let over: Vec<_> = over
            .map(|(id, message)| Task::Upload(id.clone(), message.clone()))
            .collect();
        for upload in over {
            self.tasks.cancel(&upload);
        }
    }

    /// Whether the message that is to go to the server next can go there. When
    /// the server has let go of its files, they have to go there again first.
    pub async fn has_its_files_there(&mut self, id: &ConversationId) -> Result<bool> {
        let post = self.lines.get(id).and_then(Delivery::posting);
        let Some(post) = post.filter(|post| !files_of(&post.content).is_empty()) else {
            return Ok(true);
        };
        let Some(content) = self.uploaded(id, &post.id).await? else {
            self.deliver(id, |line, _| line.not_uploaded(&post.id));
            return Ok(false);
        };
        // By the time that anybody may see them. The server hears later of
        // files that the archive says to be shown.
        if let Some(record) = self.message(id, &post.id).await?
            && record.content != content
        {
            self.write(id, [Mutation::PutMessage(MessageRecord { content, ..record })]);
        }
        Ok(true)
    }

    /// A message with where its files are on the server; `None` when some of
    /// them are not there, or another event shows them already.
    async fn uploaded(&self, id: &ConversationId, message: &MessageId) -> Result<Option<Value>> {
        match self.deps.uploads.uploaded(id, message).await {
            Err(error) if error.kind == ErrorKind::NotFound => Ok(None),
            uploaded => uploaded,
        }
    }

    /// The server took a message as `event`.
    pub fn on_posted(&mut self, id: &ConversationId, attempt: u64, message: MessageId, event: EventId) {
        let has_files = self.lines.get(id).is_some_and(|line| line.has_files(&message));
        self.deliver(id, |line, now| line.server_sent(attempt, &event, now.on_server()));
        if has_files {
            self.unsaved.insert(Kept::Shown(id.clone(), message, event));
        }
    }

    /// The server has `event`, a copy of a message of this account, which this
    /// phone may not have heard yet: then the files that are there for the
    /// message belong to this copy.
    pub async fn on_shown(&mut self, id: &ConversationId, msg: &IncomingMsg, event: &EventId) {
        let content = msg.archived();
        if files_of(&content).is_empty() {
            // As with most messages. The archive has nothing to look up.
            return;
        }
        // When the archive cannot tell, the server keeps them for a day.
        if self.uploaded(id, &msg.id).await.ok().flatten() != Some(content) {
            return;
        }
        let shown = Kept::Shown(id.clone(), msg.id.clone(), event.clone());
        self.unsaved.insert(shown);
        let line = self.lines.get(id);
        if !line.is_some_and(|line| line.has_files(&msg.id)) {
            // The peer has the message by now, and this was still open.
            self.unsaved.insert(Kept::Given(id.clone(), msg.id.clone()));
        }
    }

    /// Notes that the server has to hear of the event that shows the files of
    /// a message.
    pub async fn note_shown(&self, id: &ConversationId, message: &MessageId, event: &EventId) -> Result<Vec<Mutation>> {
        match self.chats.get(id) {
            Some(chat) => self.deps.uploads.shown(id, message, &chat.room_id, event).await,
            None => Ok(Vec::new()),
        }
    }

    /// The peer has the files of a message, or does without them: the user may
    /// clear them from now on, and the server lets go of those that no event
    /// shows. While nobody knows whether one does, both have to wait: until
    /// this phone hears of it, or else for the first start of the app after the
    /// server has let go of them.
    pub async fn note_given(&self, id: &ConversationId, message: &MessageId) -> Result<Vec<Mutation>> {
        let mut mutations = self.note_all(&(id.clone(), message.clone()), false).await?;
        let is_same = |kept: &Kept| matches!(kept, Kept::Shown(chat, shown, _) if chat == id && shown == message);
        if self.unsaved.iter().any(is_same) {
            return Ok(mutations);
        }
        let status = self.outgoing_status(id, message).await?;
        let may_be_there = status.is_some_and(|status| status.paths.contains(&Path::Server));
        if may_be_there && self.uploaded(id, message).await?.is_some() {
            return Ok(Vec::new());
        }
        let upload = Task::Upload(id.clone(), message.clone());
        debug_assert!(!self.tasks.is_running(&upload), "this would wait for it for good");
        mutations.extend(self.deps.uploads.let_go(id, message).await?);
        Ok(mutations)
    }
}
