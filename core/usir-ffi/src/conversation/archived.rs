// SPDX-License-Identifier: AGPL-3.0-only

//! What a backup file holds of a conversation, for the user to read. It shows
//! as on a phone that is not logged in to the account any more, except that
//! nothing leads out of the archive. The pictures and files that the backup
//! has are there. The others are gone, and so are the pictures of the members:
//! the writer of the file chose their addresses.

use std::future::ready;
use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::{BoxStream, once};
use usir_core::backup_files::FileArchive;
use usir_core::online::{Kept, Present};
use usir_media::here;
use usir_types::archive::{Archive, ConversationKind, MessageRecord};
use usir_types::{CommunityRef, ConversationId, RoomId, UsirError};

use super::channel::{self, Phone, Place};
use super::content::file_of;
use super::files::Origin;
use super::timeline::{Shown, Timeline};
use super::window::Window;
use super::{Backend, chat};
use crate::api::conversation::{
    AttachmentState, ConversationState, Draft, HistoryStart, MuteState, NoSendReason, TimelineItem, WindowStart,
};
use crate::backup;
use crate::core::Core;

/// Opens the conversation `id` of a file.
pub(crate) async fn open(
    core: &Arc<Core>,
    contents: &Arc<FileArchive>,
    id: ConversationId,
) -> Result<Arc<dyn Backend>, UsirError> {
    let archive = contents.archive();
    let record = archive.conversation(&id).await?;
    let record = record.ok_or_else(|| UsirError::not_found("no such conversation in the archive"))?;
    let (clock, present) = (
        Arc::clone(&core.clock),
        Present::Kept(Kept {
            user_id: contents.user_id().clone(),
            archive: Arc::clone(archive),
        }),
    );
    match record.kind {
        ConversationKind::Direct => {
            let messages = chat::Messages::of(present, id, clock).await;
            Archived::open(core, contents, messages)
        }
        ConversationKind::Channel => {
            let known = backup::channels(&**archive, contents.user_id(), clock.now())
                .await?
                .remove(&id);
            let place = match known {
                Some(channel) => Place {
                    community: channel.community,
                    key: channel.key,
                    room: channel.room,
                    id,
                },
                // Its messages are there all the same, and nobody has a name.
                None => Place {
                    community: CommunityRef {
                        server_name: String::new(),
                        space_id: RoomId::new(""),
                    },
                    key: String::new(),
                    room: RoomId::new(""),
                    id,
                },
            };
            let connection = core.online.connection();
            let messages = channel::Messages::of(present, place, Phone { clock, connection }).await;
            Archived::open(core, contents, messages)
        }
    }
}

/// A conversation of a file that the app has open. All that would send or
/// change something fails.
struct Archived<T> {
    core: Arc<Core>,
    timeline: ReadOnly<T>,
}

impl<T: Timeline + Clone + 'static> Archived<T> {
    fn open(core: &Arc<Core>, contents: &Arc<FileArchive>, messages: Option<T>) -> Result<Arc<dyn Backend>, UsirError> {
        let messages = messages.ok_or_else(|| UsirError::internal("an archive without messages"))?;
        Ok(Arc::new(Self {
            core: Arc::clone(core),
            timeline: ReadOnly {
                messages,
                contents: Arc::clone(contents),
            },
        }))
    }
}

#[async_trait]
impl<T: Timeline + Clone + 'static> Backend for Archived<T> {
    fn state(&self) -> BoxStream<'static, ConversationState> {
        let state = ConversationState {
            no_send: Some(NoSendReason::Archive),
            unread: 0,
            unread_mentions: 0,
            mute: MuteState {
                muted: false,
                mentions: None,
            },
            may_mention_everyone: false,
            other_accounts: Vec::new(),
        };
        once(ready(state)).boxed()
    }

    async fn open_window(&self, start: WindowStart) -> Result<Window, UsirError> {
        Window::open_kept(&self.core, start, self.timeline.clone()).await
    }

    async fn message(&self, _message_id: &str) -> Result<MessageRecord, UsirError> {
        Err(UsirError::unsupported("nothing goes from an archive to somebody else"))
    }

    async fn draft(&self) -> Result<Option<Draft>, UsirError> {
        Ok(None)
    }

    fn conversation(&self) -> &ConversationId {
        self.timeline.conversation()
    }

    fn origin(&self) -> Origin<'_> {
        Origin::Backup(self.timeline.contents.with_files())
    }
}

/// The messages of an archive that stays as it is.
#[derive(Clone)]
struct ReadOnly<T> {
    messages: T,
    /// Has their files, and goes after them: the archive that they read goes
    /// with it.
    contents: Arc<FileArchive>,
}

impl<T: Timeline> Timeline for ReadOnly<T> {
    fn archive(&self) -> &dyn Archive {
        self.messages.archive()
    }

    fn conversation(&self) -> &ConversationId {
        self.messages.conversation()
    }

    async fn show(&self, record: &MessageRecord) -> Result<Option<Shown>, UsirError> {
        let mut shown = self.messages.show(record).await?;
        if let Some(Shown {
            item: TimelineItem::Message { message },
            ..
        }) = &mut shown
        {
            message.actions.clear();
            // How far it was on its way then says nothing about today.
            message.sending = None;
            if let Some(sender) = &mut message.sender {
                sender.avatar = None;
            }
            if let Some(file) = file_of(&mut message.content) {
                let here = here::file(&**self.contents.with_files(), &record.conversation, &record.id);
                file.state = match here.await? {
                    Some(_) => AttachmentState::Local,
                    None => AttachmentState::Gone,
                };
            }
        }
        Ok(shown)
    }

    fn is_unread_at_first(&self, record: &MessageRecord) -> bool {
        self.messages.is_unread_at_first(record)
    }

    fn mentions_me(&self, record: &MessageRecord) -> bool {
        self.messages.mentions_me(record)
    }

    async fn find(&self, message_id: &str) -> Result<Option<MessageRecord>, UsirError> {
        self.messages.find(message_id).await
    }

    async fn start(&self) -> Result<Option<HistoryStart>, UsirError> {
        Ok(Some(HistoryStart::Archive))
    }
}

#[cfg(test)]
mod tests;
