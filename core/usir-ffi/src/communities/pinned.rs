// SPDX-License-Identifier: AGPL-3.0-only

//! The pinned announcements of a community: messages of its announcements
//! channel, each as the conversation there shows it.

use std::collections::HashSet;
use std::future::ready;

use futures::channel::mpsc;
use futures::stream::{BoxStream, once, select, select_all};
use futures::{FutureExt, SinkExt, StreamExt};
use usir_community::{AnnouncementState, ChannelKind, Update};
use usir_core::channels::{self, Start};
use usir_core::online::{InUse, Modules, Present, changes_only};
use usir_types::archive::{Archive, ArchiveChange, Window};
use usir_types::{CommunityRef, ConversationId, EventId, MessageId, RoomId, UsirError};

use super::live::{READ_AGAIN, places};
use crate::api::conversation::{MessageContent, MessageView};
use crate::conversation::timeline::Timeline;
use crate::conversation::{Messages, Phone, until_answered};
use crate::core::Core;

/// How many times at most the phone fetches older messages for pinned ones
/// that the server does not know, whenever the list is opened.
const PAGES: usize = 10;

/// How many messages are read at first to find a gap.
const BATCH: usize = 100;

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
    let (communities, space) = (modules.communities.clone(), community.space_id);
    let updates = communities.updates();
    let engine = communities.engine().await;
    let messages = Messages::of(Present::AtWork(modules), place, phone.clone()).await?;
    let (others, ours) = (Update::Pinned(space.clone()), messages.conversation().clone());
    // What it brings is a change of the archive.
    let (wanted, wants) = mpsc::unbounded();
    let search = wants.then(|events| {
        let (communities, space) = (communities.clone(), space.clone());
        let (messages, its_phone) = (messages.clone(), phone.clone());
        phone.has_go_on(async move {
            let engine = communities.engine().await;
            look_for(events, &engine, &space, &messages, &its_phone).await;
        })
    });
    let mut asked_for = HashSet::new();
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
        search.filter_map(|_| ready(None)).boxed(),
    ]);
    loop {
        let (list, mut missing) = loop {
            match look(&engine, &space, &messages).await {
                Ok(seen) => break seen,
                Err(_) => phone.clock.sleep(READ_AGAIN).await,
            }
        };
        missing.retain(|event| asked_for.insert(event.clone()));
        wanted.unbounded_send(missing).ok()?;
        lists.send(list).await.ok()?;
        news.next().await?;
    }
}

/// Those that are pinned now, and which of them the archive does not have.
async fn look(
    engine: &InUse,
    space: &RoomId,
    messages: &Messages,
) -> Result<(Vec<MessageView>, Vec<EventId>), UsirError> {
    let (mut pinned, mut missing) = (Vec::new(), Vec::new());
    for event in engine.pinned(space).await? {
        // One that the archive does not have comes from the server, a little
        // later. It does not go into the archive, which would then have to
        // have everything after it as well.
        match messages.of_event(&event).await? {
            Some(message) => pinned.push(message),
            None => missing.push(event),
        }
    }
    let mut shown = messages.views(&pinned.iter().collect::<Vec<_>>()).await?;
    // An encrypted one that the operator deleted stays on the phones that
    // have it, but nobody who comes later can read it.
    let is_gone =
        |view: &MessageView| view.deleted_by_operator || matches!(view.content, MessageContent::Recalled { .. });
    shown.retain(|view| !is_gone(view));
    Ok((shown, missing))
}

/// Has the archive get those of `events` that the account's server does not
/// know, from the latest gap of the channel on back. A server knows nothing of
/// what was written before the first of its accounts came into a community,
/// until somebody asks it for older messages: then it gets them from the
/// others. Ends when all are there, nothing is missing any more, or after
/// [`PAGES`].
async fn look_for(events: Vec<EventId>, engine: &InUse, space: &RoomId, messages: &Messages, phone: &Phone) {
    let state = async |event: &EventId| until_answered(phone, || engine.announcement(space, event)).await;
    let mut unknown = Vec::new();
    for event in events {
        if state(&event).await == Some(AnnouncementState::Unknown) {
            unknown.push(event);
        }
    }
    let (archive, channel) = (messages.archive(), messages.conversation());
    // The channel comes there with the sync that brings it.
    let mut changes = archive.changes();
    while !matches!(archive.conversation(channel).await, Ok(Some(_))) {
        if changes.next().await.is_none() {
            return;
        }
    }
    let mut refused = HashSet::new();
    let mut pages = 0..PAGES;
    while let Some(event) = unknown.last() {
        let kept = archive.message_of_event(channel, event).await;
        if matches!(kept, Ok(Some(_))) || state(event).await == Some(AnnouncementState::Gone) {
            unknown.pop();
            continue;
        }
        let gap = last_gap(archive, channel, &refused).await;
        let (Ok(Some(gap)), Some(_)) = (gap, pages.next()) else {
            return;
        };
        if until_answered(phone, || messages.fill_gap(gap.as_str()))
            .await
            .is_none()
        {
            refused.insert(gap);
        }
    }
}

/// The latest place in `channel` where something is missing, but for those in
/// `refused`.
async fn last_gap(
    archive: &dyn Archive,
    channel: &ConversationId,
    refused: &HashSet<MessageId>,
) -> Result<Option<MessageId>, UsirError> {
    let mut limit = BATCH;
    loop {
        let latest = archive.messages(channel, Window::Latest { limit }).await?;
        let mut gaps = latest.iter().filter(|message| message.marks().gap.is_some());
        let gap = gaps.rfind(|gap| !refused.contains(&gap.id));
        if gap.is_some() || latest.len() < limit {
            return Ok(gap.map(|gap| gap.id.clone()));
        }
        limit *= 2;
    }
}

/// Whether the archive has everything that was ever written in the channel
/// `room`.
async fn has_all(archive: &dyn Archive, room: &RoomId) -> Result<bool, UsirError> {
    if channels::start(archive, room).await? != Some(Start::Beginning) {
        return Ok(false);
    }
    let gap = last_gap(archive, &ConversationId::of_channel(room), &HashSet::new()).await?;
    Ok(gap.is_none())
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
        let archive = &*modules.archive;
        let room = engine.fixed_channel(&space, ChannelKind::Announcement);
        let event = event_of(archive, room.as_ref(), id).await?;
        let has_all = match &room {
            Some(room) if pins => has_all(archive, room).await?,
            _ => false,
        };
        match pins {
            true => engine.pin(&space, &event, has_all).await?,
            false => engine.unpin(&space, &event).await?,
        }
        modules.communities.show(vec![Update::Pinned(space)]).await;
        Ok(())
    };
    core.online.with(work).await
}

/// The event of the announcement `id` in the channel `room`. One that this
/// phone sent has an ID of its own here.
async fn event_of(archive: &dyn Archive, room: Option<&RoomId>, id: String) -> Result<EventId, UsirError> {
    let message = match room {
        Some(room) => {
            let (channel, id) = (ConversationId::of_channel(room), MessageId::new(&*id));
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
