// SPDX-License-Identifier: AGPL-3.0-only

//! The files of the messages that the user writes in the channels, on their
//! way to the server. They have to be there before the message goes out that
//! shows them.
//!
//! That can take minutes. So several go side by side, as many as
//! [`Media`](usir_media::Media) lets, and each is tried again by itself. How
//! far they are the archive has with them, so that nothing is uploaded twice.

use serde_json::Value;
use usir_types::archive::MessageRecord;
use usir_types::media::{InCommunity, MediaUse};
use usir_types::{CommunityRef, ConversationId, ErrorKind, MessageId, Result, RoomId, UsirError};

use super::queue::Outlook;
use super::work::Work;
use super::{Channel, Inner, not_there};

impl Channel {
    /// What the files of its messages are for.
    fn used_for(&self) -> MediaUse {
        // Whoever created both is the community's server itself.
        let server = self.creator.server_name().unwrap_or_default();
        let community = CommunityRef {
            server_name: server.to_owned(),
            space_id: self.space.clone(),
        };
        MediaUse::Community(community, InCommunity::Channel(self.key.clone()))
    }
}

impl Inner {
    /// Has the files of `message` in `room` on the server, for as long as they
    /// are to go there. `look` and `pause` are as for
    /// [`Self::keep_sending`](super::Channels::keep_sending).
    pub(super) async fn upload<T, F>(
        &self,
        room: &RoomId,
        message: &MessageId,
        look: &impl Fn() -> T,
        pause: &impl Fn(T, UsirError, u32) -> F,
    ) where
        F: Future<Output = ()>,
    {
        let mut failures = 0;
        loop {
            let seen = look();
            let Err(e) = self.try_to_upload(room, message).await else {
                return;
            };
            failures += 1;
            pause(seen, e, failures).await;
        }
    }

    /// Makes one attempt. Fails when there is to be another one later; when
    /// there is not, the message does not go either.
    async fn try_to_upload(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let Err(error) = self.bring_files(room, message).await else {
            return Ok(());
        };
        if !self.queue.is_without_files(room, message, &error) {
            return Err(error);
        }
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, None).await?;
        let out = work.outs.iter_mut().find(|out| out.message == *message);
        if let Some(out) = out.filter(|out| out.waits()) {
            out.failed = Some(error);
        }
        work.finish().await
    }

    async fn bring_files(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let id = ConversationId::of_channel(room);
        let mut has_come_back = false;
        loop {
            let is_encrypted = self.is_encrypted(room).await?;
            let used_for = self.channel(room).await?.ok_or_else(not_there)?.used_for();
            let upload = {
                // Whoever takes the message back has this as well, and stops
                // from here on what goes on with its files.
                let _writing = self.writing.lock().await;
                if !self.queue.is_to_upload(room, message) {
                    return Ok(());
                }
                self.media.upload(&id, message, &used_for, is_encrypted)
            };
            match upload.await {
                Ok(_) => {
                    self.queue.has_files(room, message);
                    return Ok(());
                }
                // Somebody takes it back. When that fails it is still to go.
                Err(e) if e.kind == ErrorKind::Cancelled => {}
                // As for a message ([`Self::request`]).
                Err(e) if !has_come_back && Outlook::of(&e) == Outlook::Never => {
                    has_come_back = self.people.come_back(room).await?;
                    if !has_come_back {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// What `message` says now that its files are on the server, encrypted there
    /// if it is itself. `None` when they are not there like that.
    pub(super) async fn with_files(&self, message: &MessageRecord, is_encrypted: bool) -> Result<Option<Value>> {
        let uploaded = self.media.uploaded(&message.conversation, &message.id, is_encrypted);
        match uploaded.await {
            // They are not on this phone either.
            Err(e) if e.kind == ErrorKind::NotFound => Ok(None),
            uploaded => uploaded,
        }
    }
}
