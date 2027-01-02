// SPDX-License-Identifier: AGPL-3.0-only

//! What the user does not want to hear of: the private chats and the
//! communities that they have muted. The server has push rules for these, so
//! that it does not even wake the phone. This phone knows them as well
//! ([`QuietRooms`]), for what comes all the same and for the number on the
//! app's icon.
//!
//! A choice counts here at once. The server gets it as soon as it is there,
//! also when the app was closed in between ([`Rooms`]).

mod rooms;

use std::collections::{BTreeMap, BTreeSet};
use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::{BoxStream, once};
use tokio::select;
use tokio::sync::{Mutex, Notify, watch};
use usir_community::view::Hint;
use usir_community::{CommunityState, CommunityView, Update};
use usir_store::SqlArchive;
use usir_types::archive::{ArchiveChange, Mutation};
use usir_types::clock::timeout;
use usir_types::error::codes;
use usir_types::{Archive, Clock, ConversationId, ErrorKind, Result, RoomId, UsirError};

pub use self::rooms::Quiet;
use self::rooms::{Entry, Order, Rooms};
use super::modules::Turn;
use super::present::changes_only;
use super::set_up::Contact;
use super::unstored::insist;
use super::{Communities, Online};
use crate::account::{Account, Login};

/// Where it is in the archive: a record for each room, named after that.
const MODULE: &str = "notices";
const PREFIX: &str = "quiet/";

/// How long the server has for what is to be changed about one room.
const LIMIT: Duration = Duration::from_secs(10);

/// How long to wait when it could not do it, although it was there.
const PAUSE: Duration = Duration::from_secs(60);

/// What the user does not want to hear of, as far as this phone knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuietRooms(BTreeMap<RoomId, Entry>);

impl QuietRooms {
    /// As `archive` has it.
    pub async fn read(archive: &dyn Archive) -> Result<Self> {
        let kept = archive.records(MODULE, PREFIX).await?;
        let rooms = kept.into_iter().filter_map(|(key, entry)| {
            let room = RoomId::new(key.strip_prefix(PREFIX)?);
            // Another version of the app may have written it.
            Some((room, serde_json::from_slice(&entry).ok()?))
        });
        Ok(Self(rooms.collect()))
    }

    /// Whether they can be others after `change` of the archive.
    pub fn are_in(change: &ArchiveChange) -> bool {
        matches!(change, ArchiveChange::RecordChanged { module, .. } if module == MODULE)
    }

    /// What they do not want to hear of in `room`: that of a private chat or
    /// of a channel, or the space of a community, which stands for all of it.
    /// `None` when they want to hear of everything.
    pub fn of(&self, room: &RoomId) -> Option<Quiet> {
        self.0.get(room)?.quiet
    }

    /// Whether they want to hear of messages that mention them, while the
    /// community `space` is muted or once it is. Only the server of an open
    /// one can tell.
    pub fn hears_of_mentions(&self, space: &RoomId) -> bool {
        let entry = self.0.get(space);
        !entry.is_some_and(|entry| entry.without_mentions || entry.quiet == Some(Quiet::All))
    }

    /// How many messages of all these rooms are unread.
    pub(super) async fn unread(&self, archive: &dyn Archive) -> Result<u64> {
        let mut unread = 0;
        for room in self.0.keys().filter(|room| self.of(room).is_some()) {
            for conversation in [ConversationId::of_direct_chat(room), ConversationId::of_channel(room)] {
                unread += u64::from(archive.unread(&conversation).await?);
            }
        }
        Ok(unread)
    }
}

impl Online {
    /// What the user does not want to hear of: now, then every change.
    pub fn quiet_rooms(&self) -> BoxStream<'static, QuietRooms> {
        changes_only(self.follow(|present| match present.archive() {
            Some(archive) => quiet_rooms(archive),
            None => once(ready(QuietRooms::default())).boxed(),
        }))
    }

    /// Mutes the private chat `chat`, or takes that back. It counts at once,
    /// and the server gets it as soon as it can. Fails with
    /// `USIR_CLIENT_NOT_FOUND` when there is no such chat, and as
    /// [`Self::with`] does.
    pub async fn mute_chat(&self, chat: &ConversationId, is_muted: bool) -> Result<()> {
        self.with(|modules| async move {
            let is_there = modules.archive.conversation(chat).await?.is_some();
            let room = chat.room_of_direct_chat().filter(|_| is_there);
            let room = room.ok_or_else(|| UsirError::not_found("no such private chat"))?;
            let mute = |rooms: &mut Rooms| {
                rooms.mute_chat(&room, is_muted);
                Ok(())
            };
            modules.quiet.change(mute).await
        })
        .await
    }

    /// Mutes the community `space` with all its channels, or takes that back.
    /// While an open one is muted the user still hears of messages that
    /// mention them, unless they do not want that either
    /// ([`Self::hear_of_mentions`]). Like [`Self::mute_chat`]; it fails with
    /// `M_FORBIDDEN` where they are not a member.
    pub async fn mute_community(&self, space: &RoomId, is_muted: bool) -> Result<()> {
        let mute = |rooms: &mut Rooms, is_encrypted| {
            rooms.mute_community(space, is_muted, is_encrypted);
            Ok(())
        };
        self.change_community(space, mute).await
    }

    /// Whether the user hears of messages that mention them while the
    /// community `space` is muted. That can be said before as well. Fails with
    /// `USIR_CLIENT_UNSUPPORTED` in an encrypted one, whose servers cannot see
    /// whom a message mentions, and like [`Self::mute_community`].
    pub async fn hear_of_mentions(&self, space: &RoomId, wants_to: bool) -> Result<()> {
        let hear = |rooms: &mut Rooms, is_encrypted| {
            if is_encrypted {
                return Err(UsirError::unsupported("the servers cannot see whom a message mentions"));
            }
            rooms.hear_of_mentions(space, wants_to);
            Ok(())
        };
        self.change_community(space, hear).await
    }

    /// `change` learns whether the community is encrypted.
    async fn change_community(
        &self,
        space: &RoomId,
        change: impl FnOnce(&mut Rooms, bool) -> Result<()>,
    ) -> Result<()> {
        self.with(|modules| async move {
            let engine = modules.communities.engine().await;
            let change = |rooms: &mut Rooms| {
                let view = engine.view(space).filter(is_member);
                let view = view.ok_or_else(|| {
                    let text = "not a member of the community";
                    UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, text)
                })?;
                change(rooms, view.hints.contains(&Hint::Encryption { encrypted: true }))?;
                rooms.follow(space, Some(&channels(&view)));
                Ok(())
            };
            modules.quiet.change(change).await
        })
        .await
    }
}

fn is_member(view: &CommunityView) -> bool {
    view.state == CommunityState::Member
}

/// The rooms of its channels.
fn channels(view: &CommunityView) -> BTreeSet<RoomId> {
    view.channels
        .iter()
        .filter_map(|channel| channel.room.clone())
        .collect()
}

/// What `archive` has: now, and after each change.
fn quiet_rooms(archive: &Arc<SqlArchive>) -> BoxStream<'static, QuietRooms> {
    let is_other = |changes: &Vec<ArchiveChange>| ready(changes.iter().any(QuietRooms::are_in));
    let changes = archive.changes().filter(is_other);
    let archive = archive.clone();
    once(ready(()))
        .chain(changes.map(drop))
        .then(move |()| {
            let archive = archive.clone();
            async move { QuietRooms::read(&*archive).await.unwrap_or_default() }
        })
        .boxed()
}

/// Settles it between this phone and the server.
pub(super) struct QuietKeeper {
    login: Login,
    archive: Arc<SqlArchive>,
    clock: Arc<dyn Clock>,
    contact: watch::Receiver<Contact>,
    /// As they are in the archive. Held while that changes.
    rooms: Mutex<Rooms>,
    /// The last sync may have other push rules.
    other_rules: Notify,
    /// Another sync has ended.
    synced: Notify,
    /// The server has to be told something more.
    changed: Notify,
}

impl QuietKeeper {
    pub(super) async fn new(
        login: Login,
        archive: Arc<SqlArchive>,
        clock: Arc<dyn Clock>,
        contact: watch::Receiver<Contact>,
    ) -> Self {
        let QuietRooms(kept) = QuietRooms::read(&*archive).await.unwrap_or_default();
        Self {
            rooms: Mutex::new(Rooms::new(login.device_id.clone(), kept)),
            login,
            archive,
            clock,
            contact,
            other_rules: Notify::new(),
            synced: Notify::new(),
            changed: Notify::new(),
        }
    }

    /// The last sync has brought other push rules.
    pub(super) fn has_other_rules(&self) {
        self.other_rules.notify_one();
    }

    /// Another sync has ended, which [`Contact`] counts by now.
    pub(super) fn has_synced(&self) {
        self.synced.notify_one();
    }

    /// Goes by what the syncs say, and by what becomes of the communities and
    /// the private chats, once this phone has the account.
    pub(super) async fn follow(self: Arc<Self>, turn: Turn, communities: Communities) {
        if !turn.comes().await {
            return;
        }
        // From before the first look, which so misses nothing.
        let mut updates = communities.updates_aside();
        let mut deleted = self.archive.changes().map(deleted_chats);
        self.take_over().await;
        self.look_for_chats().await;
        self.follow_all(&communities).await;
        loop {
            select! {
                biased;
                () = self.other_rules.notified() => self.look(&communities).await,
                () = self.synced.notified() => {
                    if self.rooms.lock().await.wait_for_a_sync() {
                        self.look(&communities).await;
                    }
                }
                Some(updates) = updates.next() => {
                    for update in updates {
                        if let Update::Changed(space) = update {
                            self.follow_one(&communities, &space).await;
                        }
                    }
                }
                Some(rooms) = deleted.next() => {
                    for room in rooms {
                        self.adjust(|quiet| quiet.chat_is_gone(&room)).await;
                    }
                }
            }
        }
    }

    /// Tells the server whatever it does not have yet: at once, else when it
    /// turns out to be there.
    pub(super) async fn keep_telling(self: Arc<Self>, turn: Turn, account: Account) {
        if !turn.clone().comes().await {
            return;
        }
        let mut contact = self.contact.clone();
        // The first time that the server allows, and when to try again. Not by
        // the time of day, which the user can set meanwhile.
        let (mut allowed, mut due) = (self.clock.uptime(), self.clock.uptime());
        loop {
            let is_there = select! {
                still_open = contact.changed() => match still_open {
                    Ok(()) => true,
                    Err(_) => return,
                },
                () = self.changed.notified() => {
                    due = allowed;
                    false
                }
            };
            if self.clock.uptime() < due {
                continue;
            }
            if let Err(refusal) = self.tell().await {
                account.refused(turn.device(), &refusal).await;
                let now = self.clock.uptime();
                let asked = Duration::from_millis(refusal.retry_after_ms.unwrap_or_default());
                allowed = now.saturating_add(asked);
                due = allowed.max(now.saturating_add(if is_there { PAUSE } else { Duration::ZERO }));
            }
        }
    }

    /// Everything that it has to be told, unless one of that has to wait.
    async fn tell(&self) -> Result<()> {
        loop {
            let order = self.rooms.lock().await.next_order();
            let Some(order) = order else {
                return Ok(());
            };
            let done = timeout(&*self.clock, LIMIT, self.carry_out(&order)).await;
            if let Err(refusal) = done.unwrap_or_else(|elapsed| Err(elapsed.into()))
                && (refusal.is_retryable() || refusal.is_login_over())
            {
                return Err(refusal);
            }
            let syncs = self.contact.borrow().times;
            self.rooms.lock().await.answered(&order, syncs);
        }
    }

    async fn carry_out(&self, order: &Order) -> Result<()> {
        let rules = &self.login.device.push_rules;
        if let Some(quiet) = order.set {
            rules.set_push_rule(&quiet.rule(&order.room)).await?;
        }
        for quiet in &order.remove {
            let (kind, id) = quiet.rule_name(&order.room);
            rules.remove_push_rule(kind, &id).await?;
        }
        Ok(())
    }

    /// Goes by the last sync, and has the channels follow their communities.
    async fn look(&self, communities: &Communities) {
        if self.take_over().await {
            self.follow_all(communities).await;
        }
    }

    /// What the last sync says of the push rules. Returns whether that is
    /// something new.
    async fn take_over(&self) -> bool {
        let take_over = || async {
            // Whatever is read after this is from that sync or a later one.
            let mut rooms = self.rooms.lock().await;
            let syncs = self.contact.borrow().times;
            let Some(rules) = self.login.device.push_rules.synced_push_rules().await? else {
                return Ok(false);
            };
            let mut changed = rooms.clone();
            let has_news = changed.take_over(&rules, syncs);
            self.keep(&mut rooms, changed).await?;
            Ok(has_news)
        };
        insist(&*self.clock, take_over).await.unwrap_or(false)
    }

    /// Those that were deleted when the app ended before it got to this.
    async fn look_for_chats(&self) {
        let chats = self.rooms.lock().await.muted_chats();
        for room in chats {
            let chat = ConversationId::of_direct_chat(&room);
            if matches!(self.archive.conversation(&chat).await, Ok(None)) {
                self.adjust(|rooms| rooms.chat_is_gone(&room)).await;
            }
        }
    }

    async fn follow_all(&self, communities: &Communities) {
        let engine = communities.engine().await;
        self.adjust(|rooms| {
            let mut others = rooms.communities();
            for view in engine.communities() {
                let space = &view.community.space_id;
                others.remove(space);
                rooms.follow(space, is_member(&view).then(|| channels(&view)).as_ref());
            }
            for space in others {
                rooms.follow(&space, None);
            }
        })
        .await;
    }

    async fn follow_one(&self, communities: &Communities, space: &RoomId) {
        if self.rooms.lock().await.entries().is_empty() {
            return;
        }
        let engine = communities.engine().await;
        self.adjust(|rooms| {
            let view = engine.view(space).filter(is_member);
            rooms.follow(space, view.as_ref().map(channels).as_ref());
        })
        .await;
    }

    /// [`Self::change`] for what nobody waits for.
    async fn adjust(&self, change: impl Fn(&mut Rooms)) {
        let change = &change;
        let adjust = || {
            self.change(move |rooms| {
                change(rooms);
                Ok(())
            })
        };
        // The next change may do.
        let _ = insist(&*self.clock, adjust).await;
    }

    /// Changes something about them, here and in the archive.
    async fn change(&self, change: impl FnOnce(&mut Rooms) -> Result<()>) -> Result<()> {
        let mut rooms = self.rooms.lock().await;
        let mut changed = rooms.clone();
        change(&mut changed)?;
        self.keep(&mut rooms, changed).await
    }

    async fn keep(&self, rooms: &mut Rooms, changed: Rooms) -> Result<()> {
        let (before, now) = (rooms.entries(), changed.entries());
        let all: BTreeSet<&RoomId> = before.keys().chain(now.keys()).collect();
        let others = all.into_iter().filter(|room| before.get(room) != now.get(room));
        let changes = others.map(|room| {
            let value = now.get(room).map(serde_json::to_vec).transpose();
            Ok(Mutation::SetRecord {
                module: MODULE.to_owned(),
                key: format!("{PREFIX}{room}"),
                value: value.map_err(|_| UsirError::internal("an entry is always JSON"))?,
            })
        });
        let changes = changes.collect::<Result<Vec<_>>>()?;
        if !changes.is_empty() {
            self.archive.commit(changes).await?;
        }
        let is_more = changed.say_more_than(rooms);
        *rooms = changed;
        if is_more {
            self.changed.notify_one();
        }
        Ok(())
    }
}

/// The rooms of the private chats that were deleted with `changes`.
fn deleted_chats(changes: Vec<ArchiveChange>) -> Vec<RoomId> {
    let deleted = changes.iter().filter_map(|change| match change {
        ArchiveChange::ConversationDeleted { id } => id.room_of_direct_chat(),
        _ => None,
    });
    deleted.collect()
}
