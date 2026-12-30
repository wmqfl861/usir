// SPDX-License-Identifier: AGPL-3.0-only

//! How far the user has seen a channel.

use usir_types::archive::{MessageRecord, Mutation, Window};
use usir_types::{Archive, ConversationId, MessageId, Result, RoomId, Timestamp, UserId, UsirError};

use super::kept::About;
use super::{counts_as_unread, messages};

/// How many messages are read from the archive at once.
const AT_ONCE: usize = 100;

/// Marks the messages of the channel `room` up to `message` as seen by the
/// user `me`, whose login is over: no [`Channels`](super::Channels) work for
/// them that could do that ([`mark_read`](super::Channels::mark_read)), and
/// what waits to be read is in `archive`.
pub async fn mark_read(archive: &dyn Archive, me: &UserId, room: &RoomId, message: &MessageId) -> Result<()> {
    let id = ConversationId::of_channel(room);
    let message = archive.message(&id, message).await?;
    let (Some(message), Some(conversation)) = (message, archive.conversation(&id).await?) else {
        return Err(UsirError::not_found("no such message"));
    };
    let mut about = About::of(&conversation);
    let Some(place) = place_seen(archive, &id, me, message).await? else {
        return Ok(());
    };
    if about.read.is_some_and(|read| place <= read) {
        return Ok(());
    }
    about.read = Some(place);
    let mut count = 0_u32;
    let mut window = Window::Since {
        position: place,
        limit: AT_ONCE,
    };
    loop {
        let page = messages(archive, &id, window).await?;
        let Some(last) = page.last() else {
            break;
        };
        window = Window::After {
            anchor: last.id.clone(),
            limit: AT_ONCE,
        };
        let is_new = |message: &&MessageRecord| message.timestamp > place && counts_as_unread(message, me);
        count = count.saturating_add(u32::try_from(page.iter().filter(is_new).count()).unwrap_or(u32::MAX));
    }
    let mutations = vec![
        Mutation::PutConversation(about.into_record(room, conversation.last_activity)?),
        Mutation::SetUnread {
            conversation: id,
            count,
        },
    ];
    archive.commit(mutations).await.map(drop)
}

/// The place up to which the user `me` has seen everything once they have
/// seen `message`; `None` when that is before all that has a place.
pub(super) async fn place_seen(
    archive: &dyn Archive,
    id: &ConversationId,
    me: &UserId,
    message: MessageRecord,
) -> Result<Option<Timestamp>> {
    // Where the phone itself has put a message, others can still come before
    // it.
    let is_unplaced = |message: &MessageRecord| {
        let has_place = message.event_id.is_some() && !message.marks().unplaced;
        is_by(me, message) && !has_place
    };
    let mut page = vec![message];
    loop {
        if let Some(seen) = page.iter().rfind(|message| !is_unplaced(message)) {
            return Ok(Some(seen.timestamp));
        }
        let Some(first) = page.first() else {
            return Ok(None);
        };
        let window = Window::Before {
            anchor: first.id.clone(),
            limit: AT_ONCE,
        };
        page = messages(archive, id, window).await?;
    }
}

/// Whether `user` has written `message`. Gaps and lines between the messages
/// are of nobody.
pub(super) fn is_by(user: &UserId, message: &MessageRecord) -> bool {
    message.sender == *user && !message.is_note() && message.marks().gap.is_none()
}
