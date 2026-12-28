// SPDX-License-Identifier: AGPL-3.0-only

//! The channels of a community that the user deletes from this phone.

use usir_types::archive::{ConversationKind, Mutation};
use usir_types::{ConversationId, Result, RoomId};

use super::kept::{self, About};
use super::{Channels, Inner};

impl Channels {
    /// Has `delete` take everything about the channels of the community
    /// `space` out of the archive, with the changes that it gets for that,
    /// and the community along with them. Nobody else changes the messages of
    /// any channel meanwhile.
    pub(crate) async fn forget<T, F>(&self, space: &RoomId, delete: impl FnOnce(Vec<Mutation>) -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let _writing = self.inner.writing.lock().await;
        let (mut rooms, mut changes) = (Vec::new(), Vec::new());
        for conversation in self.inner.archive.conversations().await? {
            let is_channel = conversation.kind == ConversationKind::Channel;
            let is_of_it = is_channel && About::of(&conversation).space.as_ref() == Some(space);
            if let Some(room) = conversation.room_id.filter(|_| is_of_it) {
                changes.append(&mut self.inner.without(&room).await?);
                rooms.push(room);
            }
        }
        let deleted = delete(changes).await?;
        for room in &rooms {
            self.inner.queue.forget(room);
        }
        Ok(deleted)
    }
}

impl Inner {
    /// What takes everything about the channel `room` out of the archive.
    /// Whoever writes that has the queue forget it as well.
    pub(super) async fn without(&self, room: &RoomId) -> Result<Vec<Mutation>> {
        // Nobody reads there later what is not in the archive any more.
        let (outs, _) = self.queue.of(&*self.archive, room).await?;
        let id = ConversationId::of_channel(room);
        let mut changes = Vec::new();
        for out in outs.iter().filter(|out| out.tried.is_none()) {
            changes.append(&mut self.media.let_go(&id, &out.message).await?);
        }
        changes.push(Mutation::DeleteConversation(id));
        changes.append(&mut kept::without(&*self.archive, room).await?);
        Ok(changes)
    }
}
