// SPDX-License-Identifier: AGPL-3.0-only

//! The room keys of channels that devices ask each other for
//! (`docs/adr/0041-room-keys-that-a-phone-asks-for.md`), as the real client does
//! it beside its syncs: what a device cannot read, it asks the devices of
//! whoever wrote that for.

use std::collections::BTreeSet;
use std::mem;
use std::time::Duration;

use serde_json::{Value, json};
use usir_types::matrix::{EventEncryption, KeyRule, RoomEvent, SyncItem, ToDeviceEvent};
use usir_types::{DeviceId, Result, RoomId, Timestamp, UserId};

use super::{ClientState, Server};

/// The message that asks for room keys (C4).
const REQUEST: &str = "org.usir.community.key_request";

/// How long a room key may take before a device asks for it, and when it asks
/// once more, and for the last time.
const MAY_TAKE: Duration = Duration::from_secs(2 * 60);
const AGAIN_AFTER: [Duration; 2] = [Duration::from_secs(24 * 60 * 60), Duration::from_secs(5 * 24 * 60 * 60)];

/// How long the device of whoever wrote it knows whom the key was for.
const KEEPS: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// A room key that a device lacks.
#[derive(Clone)]
pub(super) struct Missing {
    room: RoomId,
    /// The position of the session.
    session: usize,
    /// Whoever wrote with it.
    sender: UserId,
    /// The first message that the device cannot read.
    index: u32,
    /// When the last one was written.
    written_at: Timestamp,
    next: Timestamp,
    asked: usize,
}

/// A message that asks a device for room keys.
struct Request {
    from: (UserId, DeviceId),
    room: RoomId,
    sessions: Vec<String>,
}

impl Request {
    fn of(message: &ToDeviceEvent) -> Option<Self> {
        let sessions = message.content["session_ids"].as_array()?.iter();
        Some(Self {
            from: (message.sender.clone(), message.sender_device.clone()?),
            room: RoomId::new(message.content["room_id"].as_str()?),
            sessions: sessions.filter_map(Value::as_str).map(ToOwned::to_owned).collect(),
        })
    }
}

/// What a client has to do with that while it is open.
#[derive(Default)]
pub(super) struct Exchange {
    /// It has synced: what came first is what is new.
    has_begun: bool,
    requests: Vec<Request>,
    /// What it gave, and to whom.
    given: BTreeSet<((UserId, DeviceId), String)>,
}

impl Exchange {
    /// A sync has brought `items`. Nobody else hears of the messages that ask
    /// for room keys.
    pub(super) fn synced(&mut self, items: &mut Vec<SyncItem>) {
        self.has_begun = true;
        items.retain(|item| match item {
            SyncItem::ToDevice(message) if message.event_type == REQUEST => {
                self.requests.extend(Request::of(message));
                false
            }
            _ => true,
        });
    }
}

impl Server {
    /// Notes which room keys `me` lacks for `events`.
    pub(super) fn note_missing_keys<'a>(
        &mut self,
        me: &(UserId, DeviceId),
        events: impl IntoIterator<Item = &'a RoomEvent>,
    ) {
        let now = self.clock.now();
        let unreadable = events
            .into_iter()
            .filter(|event| event.encryption == EventEncryption::UnableToDecrypt);
        let missing: Vec<Missing> = unreadable
            .filter(|event| event.origin_server_ts >= now.saturating_sub(KEEPS))
            .filter_map(|event| {
                let room = self.rooms.get(&event.room_id)?;
                let megolm = room.timeline[*room.positions.get(&event.event_id)?].megolm.as_ref()?;
                Some(Missing {
                    room: event.room_id.clone(),
                    session: megolm.session,
                    sender: event.sender.clone(),
                    index: megolm.index,
                    written_at: event.origin_server_ts,
                    next: now.saturating_add(MAY_TAKE),
                    asked: 0,
                })
            })
            .collect();
        let Some(device) = self.device_mut(me) else {
            return;
        };
        for missing in missing {
            let mut known = device.missing_keys.iter_mut();
            match known.find(|known| (&known.room, known.session) == (&missing.room, missing.session)) {
                Some(known) => {
                    known.index = known.index.min(missing.index);
                    known.written_at = known.written_at.max(missing.written_at);
                }
                None => device.missing_keys.push(missing),
            }
        }
    }

    /// `me` gives others the room keys that they have asked it for, and asks
    /// for those that it lacks. Nothing of it in the first sync of a client.
    pub(super) fn exchange_room_keys(&mut self, me: &(UserId, DeviceId), state: &mut ClientState) {
        let is_paused = self.is_paused(&me.0, &me.1);
        if !state.exchange.has_begun || is_paused || self.network.is_there().is_err() {
            return;
        }
        for request in mem::take(&mut state.exchange.requests) {
            if let Some(KeyRule::Community { space }) = state.key_rules.get(&request.room) {
                self.give_once_more(me, &request, space, &mut state.exchange.given);
            }
        }
        if self.cross_signed(&me.0, &me.1) {
            self.ask_for_missing_keys(me, state);
        }
    }

    /// Gives the device that sent `request` those of the room keys of `me` that
    /// were for its account, with the identity that it has now.
    fn give_once_more(
        &mut self,
        me: &(UserId, DeviceId),
        request: &Request,
        space: &RoomId,
        given: &mut BTreeSet<((UserId, DeviceId), String)>,
    ) {
        let Request { from, room, sessions } = request;
        let may_read = self.is_active(space, &from.0) && self.is_active(room, &from.0);
        let Some(master_key) = self.signed_by(&from.0, &from.1).cloned().filter(|_| may_read) else {
            return;
        };
        if self.creators(room).contains(&from.0) {
            return;
        }
        let there = self.rooms.get_mut(room).expect("somebody is in it");
        // Also what a test holds up.
        if there.withheld.contains(&from.0) || there.late.contains_key(&from.0) {
            return;
        }
        let mut positions = Vec::new();
        for (position, session) in there.sessions.iter_mut().enumerate() {
            let is_asked_for = session.made_by.as_ref() == Some(me) && sessions.contains(&session.id());
            let first = session.readers.get(&(from.0.clone(), master_key.clone()));
            let Some(first) = first.copied().filter(|_| is_asked_for) else {
                continue;
            };
            if !given.insert((from.clone(), session.id())) {
                continue;
            }
            if session.keyed.insert(from.clone()) {
                // Nothing new is written with it.
                there.outbound.retain(|_, current| *current != position);
            }
            let holds = session.holders.entry(from.clone()).or_insert(first);
            *holds = first.min(*holds);
            positions.push(position);
        }
        let _ = self.network.reach();
        self.tell_of_keys(from, room, positions);
    }

    /// Asks for the room keys that are due.
    fn ask_for_missing_keys(&mut self, me: &(UserId, DeviceId), state: &ClientState) {
        let now = self.clock.now();
        let Some(device) = self.device_mut(me) else {
            return;
        };
        let (due, mut later): (Vec<Missing>, Vec<Missing>) = mem::take(&mut device.missing_keys)
            .into_iter()
            .partition(|missing| missing.next <= now);
        // What came meanwhile is not missing any more.
        let mut due: Vec<Missing> = due
            .into_iter()
            .filter(|missing| {
                let session = self
                    .rooms
                    .get(&missing.room)
                    .map(|room| &room.sessions[missing.session]);
                let first = session.and_then(|session| session.holders.get(me));
                first.is_none_or(|first| *first > missing.index)
            })
            .collect();
        while let Some(first) = due.first() {
            let (room, sender) = (first.room.clone(), first.sender.clone());
            let of_both = |missing: &Missing| (&missing.room, &missing.sender) == (&room, &sender);
            let (mut asked, others): (Vec<Missing>, Vec<Missing>) = due.into_iter().partition(of_both);
            due = others;
            match state.key_rules.get(&room) {
                // Nobody has said yet what it is.
                None => later.extend(asked),
                Some(KeyRule::Community { .. }) if sender != me.0 && !self.is_from_before(me, &room, &asked) => {
                    if self.ask_for(me, &room, &sender, &asked).is_ok() {
                        for missing in &mut asked {
                            let again = AGAIN_AFTER.get(missing.asked);
                            missing.next = again.map_or(Timestamp::LAST_DATE, |after| now.saturating_add(*after));
                            missing.asked += 1;
                        }
                    }
                    later.extend(asked);
                }
                Some(_) => {}
            }
        }
        if let Some(device) = self.device_mut(me) {
            device.missing_keys = later;
        }
    }

    /// Whether `me` came into `room` only after all that it lacks the keys of
    /// was written.
    fn is_from_before(&self, me: &(UserId, DeviceId), room: &RoomId, missing: &[Missing]) -> bool {
        let Some(room) = self.rooms.get(room) else {
            return false;
        };
        let own = room.state.get(&("m.room.member".to_owned(), me.0.to_string()));
        let Some(own) = own
            .and_then(|own| room.positions.get(&own.event_id))
            .map(|own| &room.timeline[*own])
        else {
            return false;
        };
        let is_join = |event: &super::StoredEvent| event.content["membership"] == "join";
        let was_in = own.replaces.is_some_and(|before| is_join(&room.timeline[before]));
        is_join(own) && !was_in && missing.iter().all(|missing| missing.written_at < own.origin_server_ts)
    }

    /// Asks the devices of `sender`, as far as its identity vouches for them.
    fn ask_for(&mut self, me: &(UserId, DeviceId), room: &RoomId, sender: &UserId, missing: &[Missing]) -> Result<()> {
        self.has_keys_of(&me.0, sender)?;
        let Some(master_key) = self.master_key(sender) else {
            return Ok(());
        };
        let there = self.room(room)?;
        let sessions: Vec<String> = missing
            .iter()
            .map(|missing| there.sessions[missing.session].id())
            .collect();
        let content = json!({ "v": 1, "room_id": room, "session_ids": sessions });
        let devices: Vec<DeviceId> = self.account(sender)?.devices.keys().cloned().collect();
        let devices = devices.into_iter().filter(|device| self.cross_signed(sender, device));
        let targets: Vec<_> = devices
            .map(|device_id| super::DeviceTarget {
                user_id: sender.clone(),
                device_id,
            })
            .collect();
        if !targets.is_empty() {
            self.network.reach()?;
            self.send_to_devices(me, REQUEST, &targets, &master_key, &content);
        }
        Ok(())
    }
}
