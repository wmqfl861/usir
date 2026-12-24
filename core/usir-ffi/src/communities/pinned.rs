// SPDX-License-Identifier: AGPL-3.0-only

//! The pinned announcements of a community: messages of its announcements
//! channel, each as the conversation there shows it.

use std::future::ready;

use futures::channel::mpsc;
use futures::stream::{BoxStream, once, select, select_all};
use futures::{FutureExt, SinkExt, StreamExt};
use usir_community::{ChannelKind, Update};
use usir_core::online::{InUse, Modules, Present, changes_only};
use usir_types::archive::{Archive, ArchiveChange};
use usir_types::{CommunityRef, ConversationId, EventId, MessageId, RoomId, UsirError};

use super::live::{READ_AGAIN, places};
use crate::api::conversation::{MessageContent, MessageView};
use crate::conversation::timeline::Timeline;
use crate::conversation::{Messages, Phone};
use crate::core::Core;

/// The pinned announcements of one community, the one pinned last first: now,
/// and again after every change. None without a login: the phone keeps the
/// messages, but not which of them are pinned.
pub(crate) fn pinned(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<MessageView>> {
    let (community, phone) = (community.clone(), Phone::of(core));
    changes_only(core.online.follow(move |present| match present {
        Present::AtWork(modules) => at_work(modules, community.clone(), phone.clone()),
        Present::Kept(_) | Present::Nothing => once(ready(Vec::new())).boxed(),
    }))
}

fn at_work(modules: Modules, community: CommunityRef, phone: Phone) -> BoxStream<'static, Vec<MessageView>> {
    // The work goes on only when whoever reads asks for the next list, and so
    // has shown the last one: who changes something waits for that.
    let (lists, read) = mpsc::channel(0);
    let work = tell(modules, community, phone, lists).into_stream();
    select(read, work.filter_map(|_| ready(None))).boxed()
}

/// Hands over one list after the other, for as long as somebody reads them.
async fn tell(
    modules: Modules,
    community: CommunityRef,
    phone: Phone,
    mut lists: mpsc::Sender<Vec<MessageView>>,
) -> Option<()> {
    let present = Present::AtWork(modules.clone());
    let mut places = places(present, &community, ChannelKind::Announcement, &phone.clock);
    let place = loop {
        match places.next().await? {
            Some(place) => break place,
            None => lists.send(Vec::new()).await.ok()?,
        }
    };
    drop(places);
    // From before the first look, which so misses nothing.
    let updates = modules.communities.updates();
    let engine = modules.communities.engine().await;
    let space = community.space_id;
    let messages = Messages::of(Present::AtWork(modules), place, phone.clone()).await?;
    let (others, ours) = (Update::Pinned(space.clone()), messages.conversation().clone());
    let mut news = select_all([
        updates
            .filter(move |updates| ready(updates.contains(&others)))
            .map(drop)
            .boxed(),
        messages
            .archive()
            .changes()
            .filter(move |changes| ready(changes.iter().any(|change| is_of(change, &ours))))
            .map(drop)
            .boxed(),
        messages.news().map(drop).boxed(),
    ]);
    loop {
        let list = loop {
            match look(&engine, &space, &messages).await {
                Ok(list) => break list,
                Err(_) => phone.clock.sleep(READ_AGAIN).await,
            }
        };
        lists.send(list).await.ok()?;
        news.next().await?;
    }
}

/// Those that are pinned now.
async fn look(engine: &InUse, space: &RoomId, messages: &Messages) -> Result<Vec<MessageView>, UsirError> {
    let mut shown = Vec::new();
    for event in engine.pinned(space).await? {
        // One that the archive does not have comes from the server, a little
        // later. It does not go into the archive, which would then have to
        // have everything after it as well.
        let Some(message) = messages.of_event(&event).await? else {
            continue;
        };
        let view = messages.view(&message);
        if !matches!(view.content, MessageContent::Recalled { .. }) {
            shown.push(view);
        }
    }
    Ok(shown)
}

/// Whether a change is about messages of the conversation `ours`.
fn is_of(change: &ArchiveChange, ours: &ConversationId) -> bool {
    match change {
        ArchiveChange::MessageAdded { conversation, .. }
        | ArchiveChange::MessageUpdated { conversation, .. }
        | ArchiveChange::MessageDeleted { conversation, .. } => conversation == ours,
        ArchiveChange::ConversationDeleted { id } => id == ours,
        ArchiveChange::ConversationPut { .. }
        | ArchiveChange::UnreadChanged { .. }
        | ArchiveChange::SettingChanged { .. }
        | ArchiveChange::RecordChanged { .. } => false,
    }
}

/// Pins the announcement that the app calls `id`, or takes it off the pinned
/// ones. The list has that when this returns.
pub(crate) async fn pin(core: &Core, space: RoomId, id: String, pins: bool) -> Result<(), UsirError> {
    let work = |modules: Modules| async move {
        let engine = modules.communities.engine().await;
        let event = event_of(&*modules.archive, &engine, &space, id).await?;
        match pins {
            true => engine.pin(&space, &event).await?,
            false => engine.unpin(&space, &event).await?,
        }
        modules.communities.show(vec![Update::Pinned(space)]).await;
        Ok(())
    };
    core.online.with(work).await
}

/// The event of the announcement `id`. One that this phone sent has an ID of
/// its own here.
async fn event_of(archive: &dyn Archive, engine: &InUse, space: &RoomId, id: String) -> Result<EventId, UsirError> {
    let message = match engine.fixed_channel(space, ChannelKind::Announcement) {
        Some(room) => {
            let (channel, id) = (ConversationId::of_channel(&room), MessageId::new(&*id));
            archive.message(&channel, &id).await?
        }
        None => None,
    };
    match message {
        Some(message) => message
            .event_id
            .ok_or_else(|| UsirError::not_found("the announcement has not left this phone")),
        None => Ok(EventId::new(id)),
    }
}
