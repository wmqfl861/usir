// SPDX-License-Identifier: AGPL-3.0-only

//! What a device knows of the members of its rooms.
//!
//! As with the real client, a sync names only the account itself and those
//! who wrote what it brings of a room that is new to the device (lazy
//! loading). From then on the syncs tell of everybody who comes and goes, and
//! of each member with the first message from them. Whoever needs all members
//! has the device ask for the whole list, or for the one of a room that no
//! sync has brought yet, after the sync that does. A later sync says that it
//! has come ([`SyncItem::Members`]).
//!
//! What a sync will tell of members counts at once.
//!
//! [`SyncItem::Members`]: usir_types::matrix::SyncItem::Members

use std::collections::{BTreeMap, BTreeSet};
use std::iter::successors;

use usir_types::matrix::{KeyRuleAlert, Membership};
use usir_types::{DeviceId, Result, RoomId, UserId};

use super::{ClientState, Room, Server};

/// How many members Synapse names of a room that has no name itself.
const HEROES: usize = 5;

/// What a device has of the members of a room besides what its syncs tell.
#[derive(Default)]
pub(super) struct MemberList {
    /// Nothing can be missing in it: the next message does not ask for the
    /// whole list again.
    complete: bool,
    /// The position of the event with which the account had come to the room
    /// when the device last heard of that.
    since: Option<usize>,
    /// The whole list has come since then, and the syncs have told of every
    /// change of it.
    is_whole: bool,
    /// It has members from an earlier stay of the account in the room, who may
    /// have left since.
    is_old: bool,
    /// Somebody has gone on without the whole list. The device asks for it
    /// after the next sync that finds or brings the room.
    is_missed: bool,
    /// Somebody has read it since the app was opened, and goes by it and by
    /// what the syncs tell.
    is_read: bool,
    /// The positions of the member events that came with whole lists, or that
    /// it has from an earlier stay, the last one of each account. Like the
    /// SDK's store, it keeps an account that a later list leaves out.
    taken: BTreeMap<UserId, usize>,
    /// The accounts that no sync has told of, each with the position from
    /// which on one would.
    untold: BTreeMap<UserId, usize>,
}

impl MemberList {
    /// Whether a sync has told of the member event of `user` at `position`.
    pub(super) fn is_told(&self, user: &UserId, position: usize) -> bool {
        self.untold.get(user).is_none_or(|from| position >= *from)
    }

    /// The app ends, and with it whoever has read the list.
    pub(super) fn is_put_down(&mut self) {
        self.is_read = false;
    }

    /// The next sync brings the room as if the account had just come there.
    pub(super) fn is_cut_off(&mut self) {
        self.since = None;
    }

    /// The accounts whose member events came with whole lists, with the
    /// positions of those.
    pub(super) fn taken(&self) -> impl Iterator<Item = (&UserId, usize)> {
        self.taken.iter().map(|(user, position)| (user, *position))
    }
}

/// Under which key the state of a room has the membership of `user`.
fn member_key(user: &UserId) -> (String, String) {
    ("m.room.member".to_owned(), user.to_string())
}

impl Room {
    fn membership_at(&self, position: usize) -> Option<Membership> {
        let membership = self.timeline[position].content["membership"].as_str();
        membership.and_then(Membership::parse)
    }

    /// The position of the event with which `user` came to the room, if they
    /// are there.
    fn came(&self, user: &UserId) -> Option<usize> {
        let now = self.positions[&self.state.get(&member_key(user))?.event_id];
        let events = successors(Some(now), |position| self.timeline[*position].replaces);
        // Later ones may only have changed the name.
        let is_in = |position: &usize| self.membership_at(*position) == Some(Membership::Join);
        events.take_while(is_in).last()
    }

    /// The members whom Synapse names to `me` so that an app can call the room
    /// by something, unless the events at the positions `given` do so. When
    /// nobody else is there any more, those are the ones who have left.
    fn heroes(&self, me: &UserId, given: &[usize]) -> Vec<UserId> {
        let has = |event_type: &str, field: &str| {
            let entry = self.state.get(&(event_type.to_owned(), String::new()));
            entry.is_some_and(|entry| entry.content[field].as_str().is_some_and(|text| !text.is_empty()))
        };
        if has("m.room.name", "name") || has("m.room.canonical_alias", "alias") {
            return Vec::new();
        }
        let others = |wanted: Membership| {
            let others = self.members.iter().filter(|(user, _)| *user != me);
            let others = others.filter(|(_, membership)| **membership == wanted);
            let mut others: Vec<(usize, &UserId)> = others
                .filter_map(|(user, _)| Some((self.positions[&self.state.get(&member_key(user))?.event_id], user)))
                .collect();
            others.sort_unstable();
            others
        };
        let mut heroes = [others(Membership::Join), others(Membership::Invite)].concat();
        if heroes.is_empty() {
            heroes = [others(Membership::Leave), others(Membership::Ban)].concat();
        }
        heroes.truncate(HEROES);
        let heroes = heroes.into_iter().filter(|(position, _)| !given.contains(position));
        heroes.map(|(_, user)| user.clone()).collect()
    }
}

impl Server {
    fn list(&self, me: &(UserId, DeviceId), room: &RoomId) -> Option<&MemberList> {
        self.accounts.get(&me.0)?.devices.get(&me.1)?.lists.get(room)
    }

    fn change_list(&mut self, me: &(UserId, DeviceId), room: &RoomId, change: impl FnOnce(&mut MemberList)) {
        if let Some(device) = self.device_mut(me) {
            change(device.lists.entry(room.clone()).or_default());
        }
    }

    /// A sync brings `room`, which is new to the device of `me`, with the
    /// events at the positions `given`. At the positions `earlier` are the
    /// member events that the device has from an earlier stay of the account.
    pub(super) fn introduce(&mut self, me: &(UserId, DeviceId), room: &RoomId, earlier: &[usize], given: &[usize]) {
        let there = &self.rooms[room];
        let mut named: BTreeSet<UserId> = there.heroes(&me.0, given).into_iter().collect();
        for event in given.iter().map(|position| &there.timeline[*position]) {
            named.insert(event.sender.clone());
            let member = event
                .state_key
                .as_deref()
                .filter(|_| event.event_type == "m.room.member");
            named.extend(member.map(UserId::new));
        }
        named.insert(me.0.clone());
        let end = there.timeline.len();
        let members = there
            .state
            .keys()
            .filter(|(event_type, _)| event_type == "m.room.member");
        let members = members.map(|(_, user)| UserId::new(user.as_str()));
        let untold = members
            .filter(|user| !named.contains(user))
            .map(|user| (user, end))
            .collect();
        let came = there.came(&me.0);
        let earlier = earlier.iter().filter_map(|position| {
            let user = there.timeline[*position].state_key.as_deref()?;
            Some((UserId::new(user), *position))
        });
        let earlier: Vec<(UserId, usize)> = earlier.collect();
        self.change_list(me, room, |list| {
            // The room was here when the app ended, before anybody had stored
            // that. Who came since the list was read, no sync says.
            list.is_missed |= list.is_read;
            list.untold = untold;
            if list.since != came {
                list.since = came;
                list.is_whole = false;
                list.is_old = earlier.iter().any(|(user, _)| *user != me.0);
            }
            for (user, position) in earlier {
                let taken = list.taken.entry(user).or_insert(position);
                *taken = position.max(*taken);
            }
        });
    }

    /// A sync brings the device of `me` the events of `room` at the positions
    /// `given`: the positions of the member events that come with them, of the
    /// senders whom it has not told of before.
    pub(super) fn name_senders(&mut self, me: &(UserId, DeviceId), room: &RoomId, given: &[usize]) -> Vec<usize> {
        let there = &self.rooms[room];
        let senders: BTreeSet<UserId> = given
            .iter()
            .map(|position| there.timeline[*position].sender.clone())
            .collect();
        let mut new = Vec::new();
        self.change_list(me, room, |list| {
            new.extend(senders.iter().filter_map(|sender| list.untold.remove_entry(sender)));
        });
        let there = &self.rooms[room];
        let events = new.iter().filter_map(|(sender, from)| {
            let shown = there.shown_to(&me.0, there.state.get(&member_key(sender))?);
            shown.filter(|position| position < from)
        });
        events.collect()
    }

    /// The position of the event that the device of `me` has for `key` in the
    /// state of `room`. Of a member that the server hides that is the last
    /// one before, or the one of the whole list.
    pub(super) fn state_here(&self, me: &(UserId, DeviceId), room: &RoomId, key: &(String, String)) -> Option<usize> {
        let there = self.rooms.get(room)?;
        let shown = there.shown_to(&me.0, there.state.get(key)?);
        let list = self.list(me, room).filter(|_| key.0 == "m.room.member");
        let Some(list) = list else {
            return shown;
        };
        let user = UserId::new(key.1.as_str());
        let told = shown.filter(|position| list.is_told(&user, *position));
        told.max(list.taken.get(&user).copied())
    }

    /// The members of `room` as the device of `me` has them.
    pub(super) fn known_members(&self, me: &(UserId, DeviceId), room: &RoomId) -> Result<BTreeMap<UserId, Membership>> {
        let there = self.room(room)?;
        let mut members = there.members.clone();
        let list = self.list(me, room).into_iter();
        for user in there.hidden.keys().chain(list.flat_map(|list| list.untold.keys())) {
            let last = self.state_here(me, room, &member_key(user));
            match last.and_then(|position| there.membership_at(position)) {
                Some(membership) => members.insert(user.clone(), membership),
                None => members.remove(user),
            };
        }
        Ok(members)
    }

    /// Whether a sync has brought `room` to the device of `me` since the
    /// account came there. Until then the device has nothing of it, or what it
    /// had of an earlier stay.
    pub(super) fn is_brought(&self, me: &(UserId, DeviceId), room: &RoomId) -> bool {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let (Some(device), Some(there)) = (device, self.rooms.get(room)) else {
            return false;
        };
        let since = device.lists.get(room).and_then(|list| list.since);
        device.joined_rooms.contains(room) && since.is_some() && since == there.came(&me.0)
    }

    /// Whether the device of `me` knows everybody who is in `room` or invited
    /// to it, of those whom the server counts.
    pub(super) fn knows_who_is_there(&self, me: &(UserId, DeviceId), room: &RoomId) -> bool {
        let (list, Some(there)) = (self.list(me, room), self.rooms.get(room)) else {
            return true;
        };
        if let Some(list) = list
            && (list.complete || list.is_old)
        {
            return list.complete;
        }
        there.members.keys().all(|user| {
            let key = member_key(user);
            let shown = there.state.get(&key).and_then(|entry| there.shown_to(&me.0, entry));
            let membership = shown.and_then(|position| there.membership_at(position));
            !membership.is_some_and(Membership::is_active) || self.state_here(me, room, &key).is_some()
        })
    }

    /// Whether it also knows those who have left `room` or are banned.
    pub(super) fn knows_everybody(&self, me: &(UserId, DeviceId), room: &RoomId) -> bool {
        let is_whole = self.list(me, room).is_some_and(|list| list.is_whole);
        is_whole && self.knows_who_is_there(me, room)
    }

    /// Whether the device of `me` has the membership of `user` in `room`, and
    /// not only from an earlier stay of its account there.
    pub(super) fn vouches_for(&self, me: &(UserId, DeviceId), room: &RoomId, user: &UserId) -> bool {
        let is_old = self.list(me, room).is_some_and(|list| list.is_old);
        !is_old && self.state_here(me, room, &member_key(user)).is_some()
    }

    /// The device of `me` asks for the whole list of the members of `room`,
    /// unless nothing can be missing in the one that it has. Whether it did.
    pub(super) fn complete_list(&mut self, me: &(UserId, DeviceId), room: &RoomId) -> bool {
        let Some(there) = self.rooms.get(room) else {
            return false;
        };
        let came = there.came(&me.0);
        let members = there.members.keys().filter(|user| !there.unlisted.contains(*user));
        let listed: Vec<(UserId, usize)> = members
            .filter_map(|user| {
                let entry = there.state.get(&member_key(user))?;
                Some((user.clone(), there.positions[&entry.event_id]))
            })
            .collect();
        let mut has_asked = false;
        self.change_list(me, room, |list| {
            has_asked = !std::mem::replace(&mut list.complete, true);
            list.is_missed = false;
            if has_asked {
                (list.since, list.is_whole, list.is_old) = (came, true, false);
                list.taken.extend(listed);
            }
        });
        has_asked
    }

    /// Somebody reads the list that the device of `me` has of the members of
    /// `room`.
    pub(super) fn note_reader(&mut self, me: &(UserId, DeviceId), room: &RoomId) {
        if self.is_brought(me, room) {
            self.change_list(me, room, |list| list.is_read = true);
        }
    }

    /// Something may be missing in the list that the device of `me` has of the
    /// members of `room`: its next message there asks for the whole one.
    pub(super) fn reset_list(&mut self, me: &(UserId, DeviceId), room: &RoomId) {
        self.change_list(me, room, |list| list.complete = false);
    }

    /// Somebody has gone on without the whole list of `room`.
    pub(super) fn miss_list(&mut self, me: &(UserId, DeviceId), room: &RoomId) {
        self.change_list(me, room, |list| list.is_missed = true);
    }

    /// The device of `me` asks for the lists that somebody has gone on
    /// without. The rooms for which it did.
    pub(super) fn catch_up(&mut self, me: &(UserId, DeviceId)) -> Vec<RoomId> {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let lists = device.into_iter().flat_map(|device| &device.lists);
        let missed = lists.filter(|(room, list)| list.is_missed && self.is_brought(me, room));
        let missed: Vec<RoomId> = missed.map(|(room, _)| room.clone()).collect();
        let missed = missed.into_iter().filter(|room| self.complete_list(me, room));
        missed.collect()
    }

    /// The accounts in `channel` that have not been in `space` for a while.
    /// Before it reports anybody the device asks for both lists once more.
    pub(super) fn outside_alerts(
        &mut self,
        me: &(UserId, DeviceId),
        (channel, space): (&RoomId, &RoomId),
        state: &mut ClientState,
    ) -> Vec<KeyRuleAlert> {
        if !self.knows_who_is_there(me, space) {
            self.miss_list(me, space);
            return Vec::new();
        }
        let now = self.clock.now();
        let outside = self.outside(me, channel, space);
        let settled = state
            .outsiders
            .compared(channel, &outside.keys().cloned().collect(), now);
        let new = |outside: &BTreeMap<UserId, Membership>| -> Vec<KeyRuleAlert> {
            let settled = settled.iter().filter_map(|user| outside.get_key_value(user));
            let alerts = settled.map(|(user_id, membership)| KeyRuleAlert::OutsideCommunity {
                room_id: channel.clone(),
                user_id: user_id.clone(),
                membership: *membership,
            });
            alerts.filter(|alert| !state.alerted.contains(alert)).collect()
        };
        if new(&outside).is_empty() {
            return Vec::new();
        }
        for room in [space, channel] {
            self.reset_list(me, room);
            if self.complete_list(me, room) {
                state.replaced.insert(room.clone());
            }
        }
        new(&self.outside(me, channel, space))
    }

    /// The accounts in `channel` that are not in `space`, apart from the
    /// creators of the channel, as far as the device of `me` knows.
    fn outside(&self, me: &(UserId, DeviceId), channel: &RoomId, space: &RoomId) -> BTreeMap<UserId, Membership> {
        let active = |room: &RoomId| {
            let mut members = self.known_members(me, room).unwrap_or_default();
            members.retain(|_, membership| membership.is_active());
            members
        };
        let in_space = active(space);
        let creators = self.creators(channel);
        let mut outside = active(channel);
        outside.retain(|user, _| !in_space.contains_key(user) && !creators.contains(user));
        outside
    }
}
