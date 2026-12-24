// SPDX-License-Identifier: AGPL-3.0-only

//! What a window needs to know of the conversation that it is on. A private
//! chat, a channel and what a backup file holds each have their own
//! [`Timeline`]; the window is the same for all.

use std::future::{Future, ready};

use futures::StreamExt;
use futures::stream::{BoxStream, pending};
use usir_types::archive::{Archive, ArchiveChange, MessageRecord, Window};
use usir_types::{ConversationId, ErrorKind, MessageId, Timestamp, UsirError};

use crate::api::conversation::{HistoryStart, TimelineItem};

/// The messages of one conversation, as this phone has them, and how each of
/// them shows.
///
/// It is made anew whenever there is something else of the account
/// (`usir_core::online::Present`), and lasts only as long as that. So it may
/// keep the archive and the modules, which nobody else in a conversation may.
///
/// Every message is in the archive before anybody hears of it, with the lines
/// and the gaps between the messages, which are messages of a kind of their
/// own. What the window shows of them follows from the record in the archive,
/// and from whatever else [`Self::show`] goes by: when some of that is another
/// one, [`Self::about`] or [`Self::news`] says which items are to be made
/// anew. They may name too many, since an item that comes out the same changes
/// nothing. Only whether a message is the first one in the archive needs no
/// word: the window looks at that itself.
pub(crate) trait Timeline: Send + Sync {
    /// The archive that has the messages.
    fn archive(&self) -> &dyn Archive;

    /// The conversation in it.
    fn conversation(&self) -> &ConversationId;

    /// What the app shows of a message; `None` for one that it leaves out.
    /// Fails only when the archive cannot be read: the window then stays as it
    /// is until that works again. Whatever else goes wrong is part of what
    /// shows.
    fn show(&self, record: &MessageRecord) -> impl Future<Output = Result<Option<Shown>, UsirError>> + Send;

    /// Whether a message is unread until the user has seen it: one of others,
    /// and no line between messages. It goes by what counts them, which is
    /// what [`Archive::unread`] gives.
    fn is_unread_at_first(&self, record: &MessageRecord) -> bool;

    /// How far the user has read, when messages can be missing after that:
    /// then what [`Archive::unread`] gives are only some of the unread ones.
    /// `None` where there are no gaps, and while nobody knows.
    fn read_up_to(&self) -> impl Future<Output = Result<Option<Timestamp>, UsirError>> + Send {
        ready(Ok(None))
    }

    /// Whether it stands for messages that are missing there.
    fn is_gap(&self, _record: &MessageRecord) -> bool {
        false
    }

    /// Whether it mentions the user, which none of their own does.
    fn mentions_me(&self, _record: &MessageRecord) -> bool {
        false
    }

    /// What is to be made anew because of a change in the archive, besides
    /// the message that changed and those that quote it.
    fn about(&self, _change: &ArchiveChange) -> Anew {
        Anew::Nothing
    }

    /// The same for what is not in the archive, such as how far a message is
    /// on its way. It counts from this call on, and goes on for as long as
    /// this lasts.
    fn news(&self) -> BoxStream<'static, Anew> {
        pending().boxed()
    }

    /// The message that the app calls `message_id`: looks for it on the server
    /// too, if it can be there, and brings it into the archive.
    fn find(&self, message_id: &str) -> impl Future<Output = Result<Option<MessageRecord>, UsirError>> + Send {
        let id = MessageId::new(message_id);
        async move { self.archive().message(self.conversation(), &id).await }
    }

    /// Why there is nothing before the first message in the archive; `None`
    /// when the server may have more.
    fn start(&self) -> impl Future<Output = Result<Option<HistoryStart>, UsirError>> + Send {
        ready(Ok(Some(HistoryStart::Beginning)))
    }

    /// Asks the server for what comes before the first message in the
    /// archive. Afterwards the archive has some of it, or [`Self::start`] says
    /// why there is none.
    fn fetch_older(&self) -> impl Future<Output = Result<(), UsirError>> + Send {
        ready(Err(UsirError::unsupported("nothing older can be fetched")))
    }

    /// Asks the server for the latest of what is missing at a gap. Afterwards
    /// it is in the archive, which has no such gap any more when that was all.
    fn fill_gap(&self, _gap_id: &str) -> impl Future<Output = Result<(), UsirError>> + Send {
        ready(Err(UsirError::unsupported("there are no gaps")))
    }
}

/// What a window shows of a message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    /// The item. A gap is always [`GapState::Open`]: the window knows how far
    /// it is. Its ID stays the same for as long as a window is open, also when
    /// the message gets another one in the archive.
    ///
    /// [`GapState::Open`]: crate::api::conversation::GapState::Open
    pub(crate) item: TimelineItem,
    /// The message that it quotes, by its ID in the archive. When that one
    /// changes, comes or goes, this item is made anew.
    pub(crate) quotes: Option<MessageId>,
}

/// Which items of a window are to be made anew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Anew {
    /// None.
    Nothing,
    /// That of this message, and those that quote it.
    Message(MessageId),
    /// All, for example because somebody has another name.
    All,
}

/// Goes through the messages that the user has not read, from the latest one
/// on: as many of those that are unread at first as the archive counts.
pub(crate) async fn each_unread<T: Timeline>(
    timeline: &T,
    batch: usize,
    mut each: impl FnMut(MessageRecord) + Send,
) -> Result<(), UsirError> {
    let (archive, ours) = (timeline.archive(), timeline.conversation());
    let mut left = archive.unread(ours).await?;
    let mut part = Window::Latest { limit: batch };
    while left > 0 {
        let records = none_if_gone(archive.messages(ours, part).await)?;
        let Some(oldest) = records.first() else {
            break;
        };
        part = Window::Before {
            anchor: oldest.id.clone(),
            limit: batch,
        };
        for record in records.into_iter().rev() {
            if left > 0 && timeline.is_unread_at_first(&record) {
                left -= 1;
                each(record);
            }
        }
    }
    Ok(())
}

/// Nothing, when what was looked for or from is not there any more.
pub(crate) fn none_if_gone(records: Result<Vec<MessageRecord>, UsirError>) -> Result<Vec<MessageRecord>, UsirError> {
    match records {
        Err(error) if error.kind == ErrorKind::NotFound => Ok(Vec::new()),
        records => records,
    }
}
