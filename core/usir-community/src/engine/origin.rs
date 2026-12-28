// SPDX-License-Identifier: AGPL-3.0-only

//! Which rooms are a community's channels.
//!
//! What a space says about its community comes from a server. Its status
//! could list any room as a channel: a direct chat of the member, to add a
//! reader to it by the key rule of the community; the channel of another
//! community, whose messages the next approval would then hand over; or a
//! chat channel as the announcements, whose whole history every new member
//! gets. And its settings could say that anyone may join, for messages to go
//! out unencrypted.
//!
//! So the engine goes by what a room was created as. The service account
//! writes that into every room it creates (`org.usir.origin`), the ID of the
//! room proves it, and nobody can change it later
//! ([`usir_types::room_creation`]). A room is a channel of a community if
//! the account that created the space of the community created the room for
//! that space, and the status has it right if it lists the room under the
//! key and as the kind it was created with. How far that goes for the space
//! itself depends on where its ID came from: a server cannot change what a
//! link leads to, or what this device follows already.
//!
//! What the status has wrong is struck off, and what the app had joined on
//! its word it leaves again. As long as the engine cannot tell, which is
//! until the sync after joining a room, it sets no key rule there, so that
//! the member can write nothing, hands over nothing in it and shows no
//! nickname there. With an invitation nothing comes that proves anything:
//! the app accepts one when the servers say that it is to a channel of the
//! community, and looks again once it is in.
//!
//! One room created encrypted, the space or a channel, makes the community
//! encrypted for good, whatever the settings say now (R09-11).

use usir_types::clock::timeout;

use super::*;

/// A room that was created as a channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Created {
    /// The account that created it.
    by: UserId,
    /// Which channel it is, of which community.
    channel: ChannelMarker,
    /// Whether the community was encrypted by then.
    encrypted: bool,
}

impl Created {
    /// The channel that `creation` says a room is; `None` if it says
    /// something else.
    pub(super) fn from_creation(creation: RoomCreation) -> Option<Self> {
        let origin = events::parse_origin(&creation.content)?;
        Some(Self {
            by: creation.creator,
            channel: origin.channel?,
            encrypted: origin.encrypted,
        })
    }
}

/// What a room is to a community, for all this device knows.
enum Is<'a> {
    /// This channel of the community.
    Channel(&'a Created),
    /// No channel of the community.
    Other,
    /// This device cannot tell (yet).
    Unknown,
}

impl<'a> Is<'a> {
    /// What `room` is to the community with this space, which `service`
    /// created.
    fn of(
        created: &'a BTreeMap<RoomId, Option<Created>>,
        space: &RoomId,
        service: Option<&UserId>,
        room: &RoomId,
    ) -> Self {
        let Some(found) = created.get(room) else {
            return Self::Unknown;
        };
        let Some(created) = found.as_ref().filter(|c| c.channel.space_id == *space) else {
            return Self::Other;
        };
        match service {
            Some(service) if created.by == *service => Self::Channel(created),
            Some(_) => Self::Other,
            None => Self::Unknown,
        }
    }
}

/// The state of a space that shows what the community is
/// ([`SpaceState::apply`]).
const SPACE_STATE: [&str; 14] = [
    "m.room.name",
    "m.room.avatar",
    "m.room.topic",
    "m.room.member",
    events::SETTINGS,
    events::ROLES,
    events::CHANNELS,
    events::STATUS,
    events::MUTE,
    events::MUTE_ALL,
    events::DISSOLVED,
    events::FROZEN,
    events::LISTING,
    events::JOIN_QUESTION,
];

/// The creation of the space `space` in `state`, all of its state as a server
/// shows it; `None` if the ID of the space does not prove it, or says that
/// it is a channel.
fn space_creation(space: &RoomId, state: &[RoomEvent]) -> Option<RoomCreation> {
    let event = state.iter().find(|e| e.event_type == "m.room.create")?;
    let creation = RoomCreation::proven(space, &event.sender, event.origin_server_ts, &event.content)?;
    is_of_a_space(&creation).then_some(creation)
}

fn is_of_a_space(creation: &RoomCreation) -> bool {
    events::parse_origin(&creation.content).is_none_or(|origin| origin.channel.is_none())
}

/// The space `space` as `state` has it, all of its state as a server shows
/// it.
pub(super) fn read_space(space: &RoomId, state: &[RoomEvent]) -> SpaceState {
    let mut read = SpaceState::from_entries(state.iter().filter_map(StateEntry::from_event));
    if let Some(creation) = space_creation(space, state) {
        read.created(&creation);
    }
    read
}

impl Inner {
    /// The community that has `room` for a channel, if this device can prove
    /// it, and which one it is.
    fn channel(&self, room: &RoomId) -> Option<(&Followed, &ChannelMarker)> {
        let of = &self.created.get(room)?.as_ref()?.channel.space_id;
        let f = self.followed.get(of)?;
        match Is::of(&self.created, of, f.space.service.as_ref(), room) {
            Is::Channel(created) => Some((f, &created.channel)),
            Is::Other | Is::Unknown => None,
        }
    }

    /// Corrects what the followed communities have for their channels by
    /// what this device knows of the rooms.
    pub(super) fn correct(&mut self) {
        let created = &self.created;
        let mut misplaced = Vec::new();
        for (space, f) in &mut self.followed {
            let service = f.space.service.clone();
            let is = |room: &RoomId| Is::of(created, space, service.as_ref(), room);
            let SpaceState { channels, status, .. } = &mut f.space;
            let of_kind = |key: &str, kind| channels.iter().all(|spec| spec.key != key || spec.kind == kind);
            let before = status.as_ref().map(|s| s.channels.len());
            if let Some(status) = status {
                status.channels.retain(|key, room| match is(room) {
                    Is::Channel(c) => c.channel.key == *key && of_kind(key, c.channel.kind),
                    Is::Other => false,
                    Is::Unknown => true,
                });
            }
            let struck_off = status.as_ref().map(|s| s.channels.len()) != before;
            let before = misplaced.len();
            misplaced.extend(f.channels.extract_if(.., |room, _| matches!(is(room), Is::Other)));
            if struck_off || misplaced.len() > before {
                self.corrected.insert(space.clone());
            }
        }
        for (room, state) in misplaced {
            // The community that it belongs to asks for itself whether the
            // member is there.
            self.probed.remove(&room);
            let joined = state.membership == Some(Membership::Join) && state.joined_via != JoinedVia::Reconciler;
            let elsewhere = self.followed.iter().any(|(space, f)| {
                let is = Is::of(created, space, f.space.service.as_ref(), &room);
                !matches!(is, Is::Other)
            });
            if joined && !elsewhere {
                self.to_leave.insert(room);
            }
        }
        for channel in created.values().flatten().filter(|c| c.encrypted) {
            let space = &channel.channel.space_id;
            let f = self.followed.get_mut(space);
            if let Some(f) = f.filter(|f| f.space.service.as_ref() == Some(&channel.by))
                && !std::mem::replace(&mut f.space.seen_encrypted, true)
            {
                self.corrected.insert(space.clone());
            }
        }
    }
}

impl Engine {
    /// The space `space` as this device has it itself since the last sync,
    /// maybe with only some of its members ([`Self::member_events`]); `None`
    /// unless that shows a community's space with the account in it.
    pub(super) async fn space_here(&self, space: &RoomId) -> Result<Option<SpaceState>> {
        let creation = match self.matrix.room_creation(space).await {
            Ok(creation) => creation.filter(is_of_a_space),
            Err(e) if e.code == ROOM_CREATION_UNPROVEN => None,
            Err(e) => return Err(e),
        };
        let Some(creation) = creation else {
            return Ok(None);
        };
        let mut read = SpaceState::default();
        for event_type in SPACE_STATE {
            let events = match event_type {
                "m.room.member" => self.member_events(space).await?,
                _ => self.matrix.state_events(space, event_type).await?,
            };
            events
                .iter()
                .filter_map(StateEntry::from_event)
                .for_each(|entry| read.apply(&entry));
        }
        read.created(&creation);
        let is_in = match read.membership_of(&self.me) {
            Some(own) => own == Membership::Join,
            None => self.is_in_by_now(space).await?,
        };
        Ok(is_in.then_some(read))
    }

    /// The member events of `room` as this device has them itself, without
    /// the account's own. By those of a space goes who gets the room keys.
    /// There are none of a room that the account is out of by now, as a sync
    /// will tell.
    pub(super) async fn members_here(&self, room: &RoomId) -> Result<Vec<StateEntry>> {
        let events = match self.member_events(room).await {
            Err(e) if matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => Vec::new(),
            read => read?,
        };
        let entries = events.iter().filter_map(StateEntry::from_event);
        Ok(entries.filter(|entry| entry.state_key != self.me.as_str()).collect())
    }

    /// The member events of `room` as this device has them itself. For those
    /// that no sync has told of it asks the server, and nothing here waits for
    /// long: there are none when that takes more than [`MEMBERS_WITHIN`], and
    /// a [`SyncItem::Members`] says when they have come.
    pub(super) async fn member_events(&self, room: &RoomId) -> Result<Vec<RoomEvent>> {
        let read = self.matrix.state_events(room, "m.room.member");
        let read = timeout(self.clock.as_ref(), MEMBERS_WITHIN, read).await;
        read.unwrap_or_else(|_| Ok(Vec::new()))
    }

    /// The membership of `user` in `space`, also when this device does not
    /// have all members yet: then it asks the server for this one, and fails
    /// without an answer.
    pub(super) async fn find_membership(&self, space: &RoomId, user: &UserId) -> Result<Option<Membership>> {
        let known = self.membership_in(space, user);
        if known.is_some() {
            return Ok(known);
        }
        let told = self.matrix.state(space, "m.room.member", user.as_str()).await?;
        Ok(told.as_ref().and_then(membership))
    }

    /// Finds out what those of `rooms` are of which this device does not
    /// know it yet, and corrects what the communities have for their
    /// channels: leaves again what the app had joined for one, and sets the
    /// key rules of a community anew where something changed.
    pub(super) async fn sort_out(&self, rooms: &[RoomId]) {
        let mut found = BTreeMap::new();
        for room in rooms {
            if self.lock().created.contains_key(room) {
                continue;
            }
            let created = match self.matrix.room_creation(room).await {
                Ok(Some(creation)) => Created::from_creation(creation),
                Err(e) if e.code == ROOM_CREATION_UNPROVEN => None,
                Ok(None) | Err(_) => continue,
            };
            found.insert(room.clone(), created);
        }
        let (leave, corrected) = {
            let mut inner = self.lock();
            if !found.is_empty() {
                inner.created.append(&mut found);
                inner.reindex(self.clock.now());
            }
            (std::mem::take(&mut inner.to_leave), inner.corrected.clone())
        };
        for room in leave {
            let _ = self.matrix.leave(&room).await;
        }
        for space in corrected {
            self.set_key_rules(&self.joined_channels(&space)).await;
        }
    }

    /// Whether the servers say that the invitation to `room` is one to a
    /// channel of this community. They may have made that up.
    pub(super) async fn invited_to_channel(&self, space: &RoomId, room: &RoomId) -> bool {
        let creator = self.matrix.room_creator(room).await.ok().flatten();
        let marker = self.matrix.state(room, events::CHANNEL_MARKER, "").await.ok().flatten();
        let marker = marker.as_ref().and_then(events::parse_channel_marker);
        let inner = self.lock();
        let Some(service) = inner.followed.get(space).and_then(|f| f.space.service.as_ref()) else {
            return false;
        };
        creator.as_ref() == Some(service) && marker.is_none_or(|marker| marker.space_id == *space)
    }

    /// Which channel of this community `room` is. Fails if it is none, or if
    /// this device cannot tell: nothing that is for the community may go
    /// there.
    pub(super) async fn own_channel(&self, space: &RoomId, room: &RoomId) -> Result<ChannelMarker> {
        self.sort_out(std::slice::from_ref(room)).await;
        let inner = self.lock();
        let channel = inner.channel(room).map(|(_, channel)| channel);
        let channel = channel.filter(|channel| channel.space_id == *space).cloned();
        channel.ok_or_else(|| UsirError::not_found("not known for a channel of the community"))
    }

    /// The key rule of a channel; none for a room that is no channel for all
    /// this device knows. The channels of an open community are not
    /// encrypted, unless the server ever showed one as encrypted. While the
    /// settings cannot be read, the channel counts as encrypted.
    pub(super) async fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        let (space, open) = {
            let inner = self.lock();
            let (f, channel) = inner.channel(room)?;
            (channel.space_id.clone(), f.space.unencrypted())
        };
        if open && self.matrix.state(room, "m.room.encryption", "").await.ok()?.is_none() {
            return Some(KeyRule::Unencrypted);
        }
        Some(KeyRule::Community { space })
    }

    /// Sets the key rules of those of `rooms` that are channels, unless they
    /// have the right ones. Where this fails, sending does so too; the next
    /// event of the room tries again.
    async fn set_key_rules(&self, rooms: &[RoomId]) {
        for room in rooms {
            let Some(rule) = self.key_rule(room).await else {
                continue;
            };
            if self.matrix.key_rule(room).as_ref() != Some(&rule) {
                let _ = self.matrix.set_key_rule(room, rule).await;
            }
        }
    }

    /// Sets the key rule of one channel.
    pub(super) async fn ensure_key_rule(&self, room: &RoomId) {
        self.set_key_rules(std::slice::from_ref(room)).await;
    }

    /// Sets the key rule of every channel of `space` the member is in, after
    /// another look at what the rooms are.
    pub(super) async fn ensure_all_key_rules(&self, space: &RoomId) {
        self.sort_out(&self.joined_channels(space)).await;
        self.set_key_rules(&self.joined_channels(space)).await;
    }

    /// The rooms that the member is in as channels of `space`.
    pub(super) fn joined_channels(&self, space: &RoomId) -> Vec<RoomId> {
        let inner = self.lock();
        let channels = inner.followed.get(space).into_iter().flat_map(|f| &f.channels);
        channels
            .filter(|(_, state)| state.membership == Some(Membership::Join))
            .map(|(room, _)| room.clone())
            .collect()
    }
}
