// SPDX-License-Identifier: AGPL-3.0-only

//! The server of a community, for [`super`]: what WP2's modules make of what
//! people do there (`server/synapse-modules/usir_synapse/community/`). It
//! goes by their rules (`rules.py`, `plan.py` and `reconciler.py`), looks at
//! the whole community in every pass, and does all it has to do in it at once.

use std::cell::Cell;

use serde_json::{Map, Value, json};
use usir_types::error_codes::{
    USIR_COMMUNITY_INVALID_MUTE_TARGET, USIR_COMMUNITY_INVALID_STATE, USIR_COMMUNITY_LIMIT_EXCEEDED,
    USIR_COMMUNITY_UNSUPPORTED_CHANGE,
};
use usir_types::matrix::TimelineGap;

use super::*;
use crate::events::{ChannelSpec, FileUploaders, Settings};

/// How long the room of a channel that is over stays, and how long the space
/// of a community that is.
const CHANNEL_STAYS: Duration = Duration::from_secs(10 * 60);
const SPACE_STAYS: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The most channels of a community.
const MAX_CHANNELS: usize = 30;

/// The most that the status tells of what was rejected.
const REJECTED: usize = 20;

const LEVELS: &str = "m.room.power_levels";
const JOIN_RULES: &str = "m.room.join_rules";

/// What the fake server answers.
fn at_once<T>(answer: impl Future<Output = T>) -> T {
    answer.now_or_never().expect("the fake server answers at once")
}

/// The number in an event ID of the fake server: it counts them.
fn number(id: &EventId) -> u64 {
    id.as_str().trim_start_matches("$fake").parse().unwrap()
}

/// The type and the state key of a state event.
type Key = (String, String);

/// What is in effect in a community (`rules.Desired`).
struct Desired {
    /// The content of the events that say so.
    contents: BTreeMap<Key, Value>,
    /// It was encrypted before, whatever these say.
    was_encrypted: bool,
}

impl Desired {
    fn content(&self, event_type: &str) -> Option<&Value> {
        self.contents.get(&(event_type.to_owned(), String::new()))
    }

    fn settings(&self) -> Settings {
        let settings = self.content(events::SETTINGS).and_then(events::parse_settings);
        settings.expect("a community has settings")
    }

    fn is_encrypted(&self) -> bool {
        self.was_encrypted || self.settings().join_mode.encrypted()
    }

    fn admins(&self) -> BTreeSet<UserId> {
        let mut admins = self.listed_admins();
        admins.remove(&self.settings().owner);
        admins
    }

    /// Also an owner who was an admin before.
    fn listed_admins(&self) -> BTreeSet<UserId> {
        let roles = self.content(events::ROLES).and_then(events::parse_roles);
        roles.unwrap_or_default()
    }

    fn role(&self, user: &UserId) -> Role {
        match self.settings().owner == *user {
            true => Role::Owner,
            false if self.admins().contains(user) => Role::Admin,
            false => Role::Member,
        }
    }

    fn channels(&self) -> Vec<ChannelSpec> {
        let channels = self.content(events::CHANNELS).and_then(events::parse_channels);
        channels.unwrap_or_default()
    }

    /// Who is muted until when, also if that is over.
    fn mutes(&self) -> BTreeMap<UserId, Timestamp> {
        let mutes = self.contents.iter();
        let mutes = mutes.filter(|((event_type, _), _)| event_type == events::MUTE);
        let mutes = mutes.filter_map(|((_, key), content)| {
            let mute = events::parse_mute(content)?;
            Some((events::mute_target(key), mute.until))
        });
        mutes.collect()
    }

    fn mutes_everybody(&self) -> bool {
        self.content(events::MUTE_ALL).is_some_and(events::parse_mute_all)
    }

    fn is_listed(&self) -> bool {
        let listing = self.content(events::LISTING).and_then(events::parse_listing);
        listing.is_some_and(|listing| listing.listed)
    }

    fn dissolved(&self) -> Option<Timestamp> {
        self.content(events::DISSOLVED).and_then(events::parse_dissolved)
    }

    /// When it will be dissolved, while the operator is closing it.
    fn closes(&self) -> Option<Timestamp> {
        self.content(events::FROZEN).and_then(events::parse_frozen)
    }

    /// Why `event` by `writer` cannot take effect (`rules.check`); `is_in`
    /// says who is in the community, and `is_here` who is on its server.
    fn refuses(
        &self,
        event: &StateEvent,
        writer: &UserId,
        is_in: impl Fn(&UserId) -> bool,
        is_here: impl Fn(&UserId) -> bool,
    ) -> Option<RejectReason> {
        let (event_type, content) = (event.event_type.as_str(), &event.content);
        if !is_well_formed(event_type, content) || (event_type != events::MUTE && !event.state_key.is_empty()) {
            return Some(RejectReason::InvalidFormat);
        }
        if self.dissolved().is_some() {
            return Some(RejectReason::UnsupportedChange);
        }
        let by_admins = matches!(event_type, events::MUTE | events::MUTE_ALL);
        let needed = if by_admins { Role::Admin } else { Role::Owner };
        if self.role(writer) < needed {
            return Some(RejectReason::InsufficientPower);
        }
        if self.closes().is_some() && event_type != events::DISSOLVED {
            return Some(RejectReason::UnsupportedChange);
        }
        match event_type {
            events::SETTINGS => self.refuses_settings(&events::parse_settings(content)?, is_in, is_here),
            events::ROLES => {
                let admins = events::parse_roles(content)?;
                let new = admins.difference(&self.listed_admins()).all(is_in);
                let is_fine = new && !admins.contains(&self.settings().owner) && !admins.contains(&user(SERVICE));
                (!is_fine).then_some(RejectReason::UnsupportedChange)
            }
            events::CHANNELS => self.refuses_channels(&events::parse_channels(content)?),
            events::LISTING => {
                let listed = events::parse_listing(content).is_some_and(|listing| listing.listed);
                let hidden = self.settings().join_mode == JoinMode::Invite;
                (listed && hidden).then_some(RejectReason::UnsupportedChange)
            }
            events::MUTE if events::parse_mute(content).is_some() => {
                let target = events::mute_target(&event.state_key);
                let is_member = self.role(&target) == Role::Member && target != user(SERVICE);
                (!is_member).then_some(RejectReason::InvalidMuteTarget)
            }
            _ => None,
        }
    }

    fn refuses_settings(
        &self,
        new: &Settings,
        is_in: impl Fn(&UserId) -> bool,
        is_here: impl Fn(&UserId) -> bool,
    ) -> Option<RejectReason> {
        let old = self.settings();
        let can_own = new.owner == old.owner || is_here(&new.owner) && is_in(&new.owner);
        let opens = self.is_encrypted() && !new.join_mode.encrypted();
        let hides = new.join_mode == JoinMode::Invite && self.is_listed();
        if !can_own || new.owner == user(SERVICE) || opens || hides {
            return Some(RejectReason::UnsupportedChange);
        }
        let days = 7..=365;
        (!days.contains(&new.retention_days)).then_some(RejectReason::LimitExceeded)
    }

    fn refuses_channels(&self, new: &[ChannelSpec]) -> Option<RejectReason> {
        let keys: BTreeSet<&str> = new.iter().map(|spec| spec.key.as_str()).collect();
        if keys.len() != new.len() {
            return Some(RejectReason::InvalidFormat);
        }
        if new.len() > MAX_CHANNELS {
            return Some(RejectReason::LimitExceeded);
        }
        let old = self.channels();
        let kept = new.iter().all(|spec| {
            let before = old.iter().find(|before| before.key == spec.key);
            before.is_none_or(|before| before.kind == spec.kind)
        });
        let fixed = |channels: &[ChannelSpec], kind: ChannelKind| -> BTreeSet<String> {
            let of_kind = channels.iter().filter(|spec| spec.kind == kind);
            of_kind.map(|spec| spec.key.clone()).collect()
        };
        let stays = |kind| fixed(&old, kind) == fixed(new, kind);
        let is_fine = kept && stays(ChannelKind::Announcement) && stays(ChannelKind::Files);
        (!is_fine).then_some(RejectReason::UnsupportedChange)
    }
}

/// Whether the content of a desired-state event is as the contracts have it.
fn is_well_formed(event_type: &str, content: &Value) -> bool {
    let is_empty = content.as_object().is_some_and(Map::is_empty);
    match event_type {
        events::SETTINGS => events::parse_settings(content).is_some(),
        events::ROLES => events::parse_roles(content).is_some(),
        events::CHANNELS => {
            let read = events::parse_channels(content);
            let entries = content["channels"].as_array();
            read.is_some_and(|read| entries.is_some_and(|entries| entries.len() == read.len()))
        }
        events::LISTING => events::parse_listing(content).is_some_and(|listing| {
            !listing.listed || listing.category.is_some() && listing.lang.is_some() && !listing.tags.is_empty()
        }),
        events::JOIN_QUESTION => is_empty || events::parse_join_question(content).is_some(),
        events::MUTE => is_empty || events::parse_mute(content).is_some(),
        events::MUTE_ALL => content["v"] == 1 && content["enabled"].is_boolean(),
        events::DISSOLVED => events::parse_dissolved(content).is_some(),
        _ => false,
    }
}

/// What the reconciler writes over a rejected event where nothing was
/// accepted before (`rules.neutral_content`).
fn neutral(event_type: &str) -> Option<Value> {
    match event_type {
        events::MUTE | events::JOIN_QUESTION => Some(json!({})),
        events::MUTE_ALL => Some(json!({ "v": 1, "enabled": false })),
        events::LISTING => Some(json!({ "v": 1, "listed": false })),
        _ => None,
    }
}

fn is_desired(event_type: &str) -> bool {
    events::DESIRED.contains(&event_type) || event_type == events::FROZEN
}

/// Somebody in a room, by the events of their membership there.
#[derive(Clone)]
pub(super) struct There {
    pub(super) membership: Membership,
    /// How they were there before that, or out.
    pub(super) before: Option<Box<There>>,
    /// The last event with this membership.
    pub(super) event: RoomEvent,
    /// All of them.
    pub(super) with_this: Vec<RoomEvent>,
    /// Since when they are in: another name they can have taken later.
    pub(super) entered: Timestamp,
    /// They accepted an invitation to come in.
    pub(super) was_invited: bool,
}

impl There {
    /// How they go by there.
    pub(super) fn name(&self) -> Option<String> {
        self.event.content["displayname"].as_str().map(str::to_owned)
    }

    pub(super) fn picture(&self) -> Option<String> {
        self.event.content["avatar_url"].as_str().map(str::to_owned)
    }
}

/// Everybody who has a membership in the room with this timeline.
pub(super) fn people(timeline: &[RoomEvent]) -> BTreeMap<UserId, There> {
    let mut people: BTreeMap<UserId, There> = BTreeMap::new();
    for event in timeline.iter().filter(|event| event.event_type == "m.room.member") {
        let who = UserId::new(event.state_key.clone().unwrap());
        let now = membership(&event.content).unwrap();
        let old = people.get(&who);
        let stays = old.filter(|old| old.membership == now);
        let there = There {
            membership: now,
            before: match stays {
                Some(old) => old.before.clone(),
                None => old.cloned().map(Box::new),
            },
            event: event.clone(),
            with_this: {
                let mut with_this = stays.map(|old| old.with_this.clone()).unwrap_or_default();
                with_this.push(event.clone());
                with_this
            },
            entered: stays.map_or(event.origin_server_ts, |old| old.entered),
            was_invited: match stays {
                Some(old) => old.was_invited,
                None => old.is_some_and(|old| old.membership == Membership::Invite),
            },
        };
        people.insert(who, there);
    }
    people
}

/// What was accepted for a type and a state key.
struct Accepted {
    event: EventId,
    content: Value,
}

/// A channel that the reconciler has created.
struct Channel {
    key: String,
    room: RoomId,
    created: Timestamp,
    /// The community was encrypted by then.
    encrypted: bool,
    /// Since when it is over.
    ended: Option<Timestamp>,
    is_deleted: bool,
}

/// The end of a community.
pub(super) struct End {
    /// When it was dissolved, as the event in the space says.
    pub(super) dissolved: Timestamp,
    /// When its server took everybody out.
    pub(super) at: Timestamp,
    /// Who was in by then, and who had applied.
    pub(super) members: BTreeSet<UserId>,
    pub(super) applicants: BTreeSet<UserId>,
    /// Everybody else who was ever there.
    pub(super) others: BTreeMap<UserId, There>,
    /// A dissolution time the operator's scheduled close wrote over the owner's
    /// own. A phone that saw the owner dissolve it by hand, then went to a
    /// terminal state and stopped listening, may still show that earlier time.
    pub(super) also: Option<Timestamp>,
}

/// The reconciler of one community. See the module documentation.
pub(super) struct Reconciler {
    server: FakeMatrix,
    service: FakeMatrixClient,
    clock: Arc<ManualClock>,
    pub(super) space: RoomId,
    /// Accounts that are on another server, for this community.
    elsewhere: BTreeSet<UserId>,
    accepted: BTreeMap<Key, Accepted>,
    /// The latest first.
    rejected: Vec<(EventId, Value)>,
    channels: Vec<Channel>,
    /// For good, once it was.
    pub(super) encrypted: bool,
    /// The event in the space up to which the applicants were told how their
    /// applications ended.
    told: u64,
    /// The events that follow from another one (`org.usir.cause`).
    causes: BTreeMap<EventId, EventId>,
    pub(super) end: Option<End>,
    is_deleted: bool,
    /// It wrote something in this pass.
    wrote: Cell<bool>,
}

impl Reconciler {
    /// For the community with this space, which the server has just created.
    pub(super) fn new(world: &World, space: RoomId, elsewhere: BTreeSet<UserId>) -> Self {
        let mut this = Self {
            server: world.server.clone(),
            service: world.service.clone(),
            clock: world.clock.clone(),
            space,
            elsewhere,
            accepted: BTreeMap::new(),
            rejected: Vec::new(),
            channels: Vec::new(),
            encrypted: false,
            told: 0,
            causes: BTreeMap::new(),
            end: None,
            is_deleted: false,
            wrote: Cell::new(false),
        };
        let state = this.state(&this.space);
        let status = &state[&(events::STATUS.to_owned(), String::new())].content;
        for (key, room) in &events::parse_status(status).unwrap().channels {
            let creation = this.timeline(room).remove(0);
            this.channels.push(Channel {
                key: key.clone(),
                room: room.clone(),
                created: creation.origin_server_ts,
                encrypted: creation.content[events::ORIGIN_FIELD]["encrypted"] == true,
                ended: None,
                is_deleted: false,
            });
        }
        this.pass();
        this
    }

    /// Whether `room` is its space, or was one of its channels, and is still
    /// there.
    pub(super) fn has(&self, room: &RoomId) -> bool {
        let channel = self.channels.iter().find(|channel| channel.room == *room);
        channel.is_some_and(|channel| !channel.is_deleted) || *room == self.space && !self.is_deleted
    }

    /// Whether it has been dissolved.
    pub(super) fn is_over(&self) -> bool {
        self.end.is_some()
    }

    pub(super) fn owner(&self) -> UserId {
        self.desired().settings().owner
    }

    /// Everybody whom somebody made the owner, the present one last.
    pub(super) fn owners(&self) -> Vec<UserId> {
        let timeline = self.timeline(&self.space).into_iter();
        let settings = timeline.filter(|event| event.event_type == events::SETTINGS);
        let owners = settings.filter_map(|event| Some(events::parse_settings(&event.content)?.owner));
        owners.chain([self.owner()]).collect()
    }

    /// The owner and the admins who are in.
    pub(super) fn who_runs_it(&self) -> BTreeSet<UserId> {
        let (desired, members) = (self.desired(), people(&self.timeline(&self.space)));
        let listed = desired.admins().into_iter().chain([desired.settings().owner]);
        let is_in = |user: &UserId| members.get(user).is_some_and(|m| m.membership == Membership::Join);
        listed.filter(is_in).collect()
    }

    /// Whether `user` has run it all the time since `at`, whatever else the
    /// events in the space said for a moment.
    pub(super) fn has_run_it_since(&self, user: &UserId, at: Timestamp) -> bool {
        let timeline = self.timeline(&self.space);
        let there = people(&timeline).remove(user);
        let is_in = there.is_some_and(|there| there.membership == Membership::Join && there.entered < at);
        let (mut owner, mut admins) = (None, BTreeSet::new());
        let mut runs_it = true;
        for event in &timeline {
            if event.origin_server_ts >= at {
                runs_it &= owner.as_ref() == Some(user) || admins.contains(user);
            }
            match event.event_type.as_str() {
                events::SETTINGS => owner = events::parse_settings(&event.content).map(|settings| settings.owner),
                events::ROLES => admins = events::parse_roles(&event.content).unwrap_or_default(),
                _ => {}
            }
        }
        is_in && runs_it && (owner.as_ref() == Some(user) || admins.contains(user))
    }

    pub(super) fn was_created_encrypted(&self, room: &RoomId) -> bool {
        let channel = self.channels.iter().find(|channel| channel.room == *room);
        channel.is_some_and(|channel| channel.encrypted)
    }

    /// Everything that happened in `room`.
    pub(super) fn timeline(&self, room: &RoomId) -> Vec<RoomEvent> {
        let mut events = Vec::new();
        let mut missing = Some(TimelineGap::whole_timeline());
        while let Some(gap) = missing {
            let page = at_once(self.service.fill_gap(room, &gap, 1000)).unwrap();
            events.splice(0..0, page.events);
            missing = page.left;
        }
        events
    }

    pub(super) fn state(&self, room: &RoomId) -> BTreeMap<Key, RoomEvent> {
        let state = at_once(self.service.room_state(room)).unwrap();
        let keyed = state.into_iter().map(|event| {
            let key = event.state_key.clone().unwrap();
            ((event.event_type.clone(), key), event)
        });
        keyed.collect()
    }

    /// The rooms of the channels that there are now.
    pub(super) fn rooms(&self) -> BTreeMap<&str, &RoomId> {
        let there = self.channels.iter().filter(|channel| channel.ended.is_none());
        there.map(|channel| (channel.key.as_str(), &channel.room)).collect()
    }

    /// When it has something to do again by itself.
    pub(super) fn next_deadline(&self) -> Option<Timestamp> {
        let left = self.channels.iter().filter(|channel| !channel.is_deleted);
        let left = left.filter_map(|channel| Some(channel.ended?.saturating_add(CHANNEL_STAYS)));
        if let Some(end) = &self.end {
            let space = (!self.is_deleted).then(|| end.at.saturating_add(SPACE_STAYS));
            return left.chain(space).min();
        }
        let (now, desired) = (self.clock.now(), self.desired());
        let mutes = desired.mutes().into_values().filter(|until| *until > now);
        left.chain(desired.closes()).chain(mutes).min()
    }

    /// What was accepted.
    fn desired(&self) -> Desired {
        let accepted = self.accepted.iter();
        Desired {
            contents: accepted.map(|(key, it)| (key.clone(), it.content.clone())).collect(),
            was_encrypted: self.encrypted,
        }
    }

    /// What the events in the space say, accepted or not
    /// (`rules.desired_from_state`).
    fn desired_from_state(&self) -> Desired {
        let state = self.state(&self.space).into_iter();
        let desired = state.filter(|((event_type, _), _)| is_desired(event_type));
        Desired {
            contents: desired.map(|(key, event)| (key, event.content)).collect(),
            was_encrypted: self.encrypted,
        }
    }

    fn is_here(&self, user: &UserId) -> bool {
        !self.elsewhere.contains(user)
    }

    /// Writes what is not there already.
    fn write(&self, room: &RoomId, event: StateEvent) {
        let there = at_once(self.service.state(room, &event.event_type, &event.state_key)).unwrap();
        if there.as_ref() != Some(&event.content) {
            at_once(self.service.send_state(room, event)).unwrap();
            self.wrote.set(true);
        }
    }

    /// One pass over the whole community (`_pass`). Tells whether there was
    /// anything to do.
    pub(super) fn pass(&mut self) -> bool {
        self.wrote.set(false);
        self.delete_what_is_over();
        if self.end.is_none() {
            self.look_at_all();
        }
        self.wrote.get()
    }

    fn look_at_all(&mut self) {
        let (now, space) = (self.clock.now(), self.space.clone());
        let mut overwritten = None;
        if self.desired().closes().is_some_and(|at| at <= now) {
            // The scheduled close dissolves it now, even when the owner already
            // dissolved it by hand: the operator's mark is written over theirs,
            // so keep the owner's own time (their phone may still show it).
            overwritten = self
                .state(&space)
                .get(&(events::DISSOLVED.to_owned(), String::new()))
                .and_then(|event| events::parse_dissolved(&event.content));
            let dissolved = json!({ "v": 1, "dissolved_ts": now });
            self.write(&space, StateEvent::new(events::DISSOLVED, dissolved));
        }
        let state = self.state(&space);
        let members = people(&self.timeline(&space));
        let wanted = state.values().filter(|event| is_desired(&event.event_type));
        let latest = wanted.map(|event| event.event_id.clone()).max_by_key(number).unwrap();
        self.accept(&state, &members);
        let desired = self.desired();
        if let Some(dissolved) = desired.dissolved() {
            return self.dissolve(dissolved, members, overwritten);
        }
        self.see_to_channels(&desired);
        self.see_to_settings(&desired);
        let waiting = self.see_to_members(&desired, &members);
        self.write_status(&desired, &latest, waiting);
    }

    /// What is new takes effect, or is written over (`_accept`).
    fn accept(&mut self, state: &BTreeMap<Key, RoomEvent>, members: &BTreeMap<UserId, There>) {
        let shown: BTreeMap<&Key, &RoomEvent> = state.iter().filter(|((of, _), _)| is_desired(of)).collect();
        let is_known = |event: &RoomEvent| {
            self.accepted.values().any(|it| it.event == event.event_id)
                || self.rejected.iter().any(|(id, _)| *id == event.event_id)
        };
        let mut new: Vec<(&Key, &RoomEvent)> = shown.iter().map(|(key, event)| (*key, *event)).collect();
        new.retain(|(_, event)| !is_known(event));
        new.sort_by_key(|(_, event)| number(&event.event_id));
        for (key, event) in new {
            let written = StateEvent::with_key(key.0.as_str(), key.1.clone(), event.content.clone());
            let is_in = |user: &UserId| members.get(user).is_some_and(|m| m.membership == Membership::Join);
            let is_here = |user: &UserId| self.is_here(user);
            let by_service = event.sender == user(SERVICE);
            let refused = (!by_service).then(|| self.desired().refuses(&written, &event.sender, is_in, is_here));
            if let Some(reason) = refused.flatten() {
                let mut told = json!({ "event_id": event.event_id, "type": key.0, "reason": reason });
                if !key.1.is_empty() {
                    told["state_key"] = json!(key.1);
                }
                self.rejected.insert(0, (event.event_id.clone(), told));
                continue;
            }
            let accepted = Accepted {
                event: event.event_id.clone(),
                content: event.content.clone(),
            };
            self.accepted.insert(key.clone(), accepted);
            self.encrypted = self.desired().is_encrypted();
            self.void_what_is_over();
        }
        let keys: BTreeSet<Key> = shown
            .keys()
            .map(|key| (*key).clone())
            .chain(self.accepted.keys().cloned())
            .collect();
        let space = self.space.clone();
        for key in keys {
            let content = self.accepted.get(&key).map(|it| it.content.clone());
            if let Some(content) = content.or_else(|| neutral(&key.0)) {
                self.write(&space, StateEvent::with_key(key.0, key.1, content));
            }
        }
    }

    /// An owner is no admin, and neither of them is muted, for good
    /// (`Desired.apply`).
    fn void_what_is_over(&mut self) {
        let desired = self.desired();
        if desired.listed_admins() != desired.admins() {
            let roles = self.accepted.get_mut(&(events::ROLES.to_owned(), String::new()));
            roles.unwrap().content = json!({ "v": 1, "admins": desired.admins() });
        }
        for muted in desired
            .mutes()
            .keys()
            .filter(|muted| desired.role(muted) != Role::Member)
        {
            let key = (events::MUTE.to_owned(), events::mute_state_key(muted).to_owned());
            self.accepted.get_mut(&key).unwrap().content = json!({});
        }
    }

    /// Creates the channels that are missing, and ends those that are not on
    /// the list any more (`_sync_channels`).
    fn see_to_channels(&mut self, desired: &Desired) {
        let now = self.clock.now();
        let wanted = desired.channels();
        let mut over = Vec::new();
        for channel in self.channels.iter_mut().filter(|channel| channel.ended.is_none()) {
            if wanted.iter().all(|spec| spec.key != channel.key) {
                channel.ended = Some(now);
                over.push(channel.room.clone());
            }
        }
        for room in over {
            self.silence(&room);
        }
        for spec in &wanted {
            if self.rooms().contains_key(spec.key.as_str()) {
                continue;
            }
            let target = self.channel_target(desired, spec);
            let marker = target.iter().find(|event| event.event_type == events::CHANNEL_MARKER);
            let mut origin = marker.unwrap().content.clone();
            origin["encrypted"] = json!(self.encrypted);
            let request = CreateRoom {
                encrypted: self.encrypted,
                initial_state: target,
                creation_content: created_as(origin),
                ..CreateRoom::default()
            };
            let room = at_once(self.service.create_room(request)).unwrap();
            self.wrote.set(true);
            self.channels.push(Channel {
                key: spec.key.clone(),
                room,
                created: now,
                encrypted: self.encrypted,
                ended: None,
                is_deleted: false,
            });
        }
    }

    /// Nobody but the service account does anything there any more.
    fn silence(&mut self, room: &RoomId) {
        let silence = json!({
            "users": {}, "users_default": 0, "events": {}, "events_default": 100, "state_default": 100,
            "invite": 100, "kick": 100, "ban": 100, "redact": 100,
        });
        self.write(room, StateEvent::new(LEVELS, silence));
    }

    /// The levels in the space and in the channels (`plan.py`): `events` says
    /// what somebody else than the service account may write.
    fn levels(&self, desired: &Desired, is_channel: bool, events: Value, messages: u32) -> StateEvent {
        let is_frozen = desired.closes().is_some();
        let settings = desired.settings();
        let mut users: BTreeMap<UserId, i32> = desired.admins().into_iter().map(|admin| (admin, 50)).collect();
        users.insert(settings.owner, 90);
        if is_channel {
            let now = self.clock.now();
            let muted = desired.mutes().into_iter().filter(|(_, until)| *until > now);
            users.extend(muted.map(|(muted, _)| (muted, -1)));
        }
        let by_admins = if is_frozen { 100 } else { 50 };
        let removes = if is_channel { 100 } else { by_admins };
        let content = json!({
            "users": users, "users_default": 0, "events": events, "events_default": messages, "state_default": 100,
            "invite": by_admins, "kick": removes, "ban": removes, "redact": if is_channel { by_admins } else { 100 },
        });
        StateEvent::new(LEVELS, content)
    }

    fn channel_target(&self, desired: &Desired, spec: &ChannelSpec) -> Vec<StateEvent> {
        let settings = desired.settings();
        let for_admins = match spec.kind {
            ChannelKind::Announcement => true,
            ChannelKind::Files => settings.file_uploaders == FileUploaders::Admins,
            ChannelKind::Chat => false,
        };
        let messages = match desired.closes() {
            Some(_) => 100,
            None if for_admins || desired.mutes_everybody() => 50,
            None => 0,
        };
        let hides = spec.kind == ChannelKind::Chat && !settings.history_visible;
        let allow = json!([{ "type": "m.room_membership", "room_id": self.space }]);
        let marker = json!({ "v": 1, "space_id": self.space, "key": spec.key, "kind": spec.kind });
        let visibility = if hides { "joined" } else { "shared" };
        let mut target = vec![
            self.levels(desired, true, json!({ "m.room.pinned_events": 50 }), messages),
            StateEvent::new(JOIN_RULES, json!({ "join_rule": "restricted", "allow": allow })),
            StateEvent::new("m.room.history_visibility", json!({ "history_visibility": visibility })),
            StateEvent::new("m.room.name", json!({ "name": spec.name })),
            StateEvent::new(events::CHANNEL_MARKER, marker),
        ];
        if self.encrypted {
            let algorithm = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
            target.push(StateEvent::new("m.room.encryption", algorithm));
        }
        target
    }

    /// The rooms are as the settings say (`_apply_settings`).
    fn see_to_settings(&mut self, desired: &Desired) {
        let space = self.space.clone();
        let mut events = Map::new();
        if desired.closes().is_some() {
            events.insert(events::DISSOLVED.to_owned(), json!(90));
        } else {
            let profile = ["m.room.name", "m.room.avatar", "m.room.topic"];
            let owners = events::DESIRED.into_iter().chain(profile);
            events.extend(owners.map(|of| (of.to_owned(), json!(90))));
            let admins = [events::MUTE, events::MUTE_ALL];
            events.extend(admins.map(|of| (of.to_owned(), json!(50))));
        }
        self.write(&space, self.levels(desired, false, events.into(), 100));
        let rule = match (desired.closes(), desired.settings().join_mode) {
            (Some(_), _) | (None, JoinMode::Invite) => "invite",
            (None, JoinMode::Approval) => "knock",
            (None, JoinMode::Open) => "public",
        };
        self.write(&space, StateEvent::new(JOIN_RULES, json!({ "join_rule": rule })));
        for spec in desired.channels() {
            let room = self.rooms()[spec.key.as_str()].clone();
            for event in self.channel_target(desired, &spec) {
                self.write(&room, event);
            }
        }
    }

    /// Takes the members of the space into the channels and everybody else out
    /// (`plan.channel_membership`). Gives those who wait for an invitation of
    /// an admin: since when, and to which channels.
    fn see_to_members(
        &mut self,
        desired: &Desired,
        members: &BTreeMap<UserId, There>,
    ) -> Vec<(Timestamp, UserId, Vec<String>)> {
        let mut waiting: BTreeMap<UserId, Vec<String>> = BTreeMap::new();
        for spec in desired.channels() {
            let channel = self.channels.iter().find(|c| c.key == spec.key && c.ended.is_none());
            let (room, created) = channel.map(|c| (c.room.clone(), c.created)).unwrap();
            let there = people(&self.timeline(&room));
            let all: BTreeSet<&UserId> = members.keys().chain(there.keys()).collect();
            for who in all.into_iter().filter(|who| **who != user(SERVICE)) {
                let (in_space, in_channel) = (members.get(who), there.get(who));
                let is = in_channel.map(|there| there.membership);
                match in_space.map(|there| there.membership) {
                    Some(Membership::Ban) if is == Some(Membership::Ban) => {}
                    Some(Membership::Ban) => self.moves(self.service.ban(&room, who, None)),
                    _ if is == Some(Membership::Ban) => self.moves(self.service.unban(&room, who, None)),
                    Some(Membership::Join) => {
                        let since = in_space.unwrap().entered;
                        let left = in_channel.is_some_and(|there| {
                            let itself = there.event.sender == *who && there.membership == Membership::Leave;
                            itself && there.event.origin_server_ts >= since
                        });
                        if is_in(is) || left {
                        } else if self.encrypted && since >= created {
                            waiting.entry(who.clone()).or_default().push(spec.key.clone());
                        } else if self.is_here(who) {
                            self.server.force_join(&room, who).unwrap();
                            self.wrote.set(true);
                        } else {
                            self.moves(self.service.invite(&room, who));
                        }
                    }
                    Some(Membership::Invite) if is == Some(Membership::Invite) => {}
                    _ if is_in(is) || is == Some(Membership::Knock) => {
                        self.moves(self.service.kick(&room, who, None));
                    }
                    _ => {}
                }
            }
        }
        let mut waiting: Vec<_> = waiting
            .into_iter()
            .map(|(who, keys)| (members[&who].entered, who, keys))
            .collect();
        waiting.sort();
        waiting
    }

    fn moves(&self, done: impl Future<Output = usir_types::Result<()>>) {
        at_once(done).unwrap();
        self.wrote.set(true);
    }

    fn write_status(&mut self, desired: &Desired, latest: &EventId, waiting: Vec<(Timestamp, UserId, Vec<String>)>) {
        let listed = desired.channels();
        let rejected: Vec<&Value> = self.rejected.iter().take(REJECTED).map(|(_, told)| told).collect();
        let mut status = json!({
            "v": 1, "processed_event_id": latest, "channels": self.rooms(), "rejected": rejected,
        });
        if !waiting.is_empty() {
            status["pending_total"] = json!(waiting.len());
            let place = |key: &String| listed.iter().position(|spec| spec.key == *key);
            let entries = waiting.into_iter().map(|(since, who, mut keys)| {
                keys.sort_by_key(place);
                json!({ "user_id": who, "since_ts": since, "channels": keys })
            });
            status["pending_invites"] = entries.collect();
        }
        let space = self.space.clone();
        self.write(&space, StateEvent::new(events::STATUS, status));
    }

    /// Takes everybody out for good (`_dissolve`).
    fn dissolve(&mut self, dissolved: Timestamp, members: BTreeMap<UserId, There>, also: Option<Timestamp>) {
        let (now, space) = (self.clock.now(), self.space.clone());
        let rooms: Vec<RoomId> = self.rooms().into_values().cloned().collect();
        for room in rooms {
            self.silence(&room);
        }
        for channel in self.channels.iter_mut() {
            channel.ended.get_or_insert(now);
        }
        self.write(&space, StateEvent::new(JOIN_RULES, json!({ "join_rule": "invite" })));
        let cause = self.accepted[&(events::DISSOLVED.to_owned(), String::new())]
            .event
            .clone();
        let was_there = members.iter().filter(|(who, _)| **who != user(SERVICE));
        for (who, there) in was_there.filter(|(_, there)| is_in(Some(there.membership)) || there.is_applicant()) {
            self.moves(self.service.kick(&space, who, None));
            let kick = self
                .state(&space)
                .remove(&("m.room.member".to_owned(), who.to_string()))
                .unwrap();
            if there.is_applicant() {
                self.tell_applicant(who, "dissolved", &kick);
            }
            self.causes.insert(kick.event_id, cause.clone());
        }
        let who = |membership| -> BTreeSet<UserId> {
            let by_then = members.iter().filter(|(_, there)| there.membership == membership);
            by_then.map(|(who, _)| who.clone()).collect()
        };
        let mut end = End {
            dissolved,
            at: now,
            members: who(Membership::Join),
            applicants: who(Membership::Knock),
            others: people(&self.timeline(&space)),
            also: also.filter(|&it| it != dissolved),
        };
        end.others.retain(|who, _| {
            // CAROL stands for a phone on another server that may be behind.
            // Keep its membership history even when it is a member or applicant
            // again by the end, so `how_it_stands` can tell that its phone may
            // still show an earlier terminal state (removed, rejected) that it
            // went to and stopped listening after, before it came back.
            *who == user(PEOPLE[CAROL]) || (!end.members.contains(who) && !end.applicants.contains(who))
        });
        self.end = Some(end);
    }

    /// Deletes the rooms that have been over for a while (`delete_ended`).
    fn delete_what_is_over(&mut self) {
        let now = self.clock.now();
        let due = |ended: Option<Timestamp>, stays| ended.is_some_and(|at| at.saturating_add(stays) <= now);
        let rooms: Vec<RoomId> = self
            .channels
            .iter_mut()
            .filter(|channel| !channel.is_deleted && due(channel.ended, CHANNEL_STAYS))
            .map(|channel| {
                channel.is_deleted = true;
                channel.room.clone()
            })
            .collect();
        for room in rooms {
            // Their servers would keep the invitations for good.
            if self.end.is_none() {
                for (who, there) in people(&self.timeline(&room)) {
                    if there.membership == Membership::Invite && !self.is_here(&who) {
                        self.moves(self.service.kick(&room, &who, None));
                    }
                }
            }
            self.server.delete_room(&room).unwrap();
            self.wrote.set(true);
        }
        if !self.is_deleted && due(self.end.as_ref().map(|end| end.at), SPACE_STAYS) {
            self.server.delete_room(&self.space).unwrap();
            self.is_deleted = true;
            self.wrote.set(true);
        }
    }

    /// Tells the applicants whose applications were turned down since the last
    /// time, as the server does right after that (`applications.py`).
    pub(super) fn tell_applicants(&mut self) {
        if self.is_deleted {
            return;
        }
        let mut before: BTreeMap<String, Membership> = BTreeMap::new();
        for event in self.timeline(&self.space) {
            if event.event_type != "m.room.member" {
                continue;
            }
            let (who, now) = (event.state_key.clone().unwrap(), membership(&event.content).unwrap());
            let was = before.insert(who.clone(), now);
            let is_new = number(&event.event_id) > self.told;
            let by_another = event.sender.as_str() != who && event.sender != user(SERVICE);
            let outcome = match now {
                Membership::Leave => "refused",
                Membership::Ban => "banned",
                _ => continue,
            };
            if is_new && by_another && was == Some(Membership::Knock) {
                self.tell_applicant(&UserId::new(who), outcome, &event);
            }
        }
        let latest = self.timeline(&self.space).last().map(|event| number(&event.event_id));
        self.told = latest.unwrap_or_default();
    }

    fn tell_applicant(&self, who: &UserId, outcome: &str, end: &RoomEvent) {
        let reason = end.content["reason"].as_str();
        let id = end.event_id.as_str();
        let content = closing(&self.space, SERVER, outcome, id, end.origin_server_ts, reason);
        self.server
            .send_plain_to_device(&user(SERVICE), who, None, events::APPLICATION_CLOSED, content)
            .unwrap();
    }

    /// `event` as the server has it: with what it follows from.
    pub(super) fn complete(&self, event: &mut RoomEvent) {
        if let Some(cause) = self.causes.get(&event.event_id) {
            event.content[events::CAUSE_FIELD] = json!({ "v": 1, "event_id": cause });
        }
    }

    // -- what it says at once -------------------------------------------------

    /// The level of `who` in `room`, and what its levels say.
    fn level(&self, room: &RoomId, who: &UserId) -> (i64, Value) {
        let levels = at_once(self.service.state(room, LEVELS, "")).unwrap().unwrap();
        (levels["users"][who.as_str()].as_i64().unwrap_or(0), levels)
    }

    /// Whether `writer` can write `event` in `room`. The writer's own server
    /// checks the power that they have; the community's says at once what
    /// cannot take effect, to those who are there (`callbacks.py`).
    pub(super) fn admits(&self, writer: &UserId, room: &RoomId, event: &StateEvent) -> usir_types::Result<()> {
        let (level, levels) = self.level(room, writer);
        let needed = levels["events"][&event.event_type].as_i64();
        if level < needed.or_else(|| levels["state_default"].as_i64()).unwrap_or(50) {
            return Err(forbidden());
        }
        if *room != self.space || !self.is_here(writer) || !is_desired(&event.event_type) {
            return Ok(());
        }
        let members = people(&self.timeline(&self.space));
        let is_in = |user: &UserId| members.get(user).is_some_and(|m| m.membership == Membership::Join);
        let refused = self
            .desired_from_state()
            .refuses(event, writer, is_in, |user| self.is_here(user));
        let code = match refused {
            None => return Ok(()),
            Some(RejectReason::InvalidMuteTarget) => USIR_COMMUNITY_INVALID_MUTE_TARGET,
            Some(RejectReason::LimitExceeded) => USIR_COMMUNITY_LIMIT_EXCEEDED,
            Some(RejectReason::UnsupportedChange) => USIR_COMMUNITY_UNSUPPORTED_CHANGE,
            Some(_) => USIR_COMMUNITY_INVALID_STATE,
        };
        Err(UsirError::new(ErrorKind::Forbidden, code, "HTTP 403"))
    }

    /// Whether `who` can invite somebody into `room`, the space or a channel.
    pub(super) fn lets_invite(&self, who: &UserId, room: &RoomId) -> usir_types::Result<()> {
        let (level, levels) = self.level(room, who);
        if level < levels["invite"].as_i64().unwrap_or(0) {
            return Err(forbidden());
        }
        Ok(())
    }

    /// Whether `who` can leave `room`. The owner hands the community over or
    /// dissolves it instead.
    pub(super) fn lets_leave(&self, who: &UserId, room: &RoomId) -> usir_types::Result<()> {
        let desired = self.desired_from_state();
        if *room == self.space && desired.settings().owner == *who && desired.dissolved().is_none() {
            let detail = "HTTP 403";
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                USIR_COMMUNITY_UNSUPPORTED_CHANGE,
                detail,
            ));
        }
        Ok(())
    }
}

impl There {
    pub(super) fn is_applicant(&self) -> bool {
        self.membership == Membership::Knock
    }

    /// Whether this is the ban of somebody who had applied and was let in
    /// already: the invitation goes first.
    pub(super) fn takes_back_an_approval(&self) -> bool {
        let before = std::iter::successors(self.before.as_deref(), |it| it.before.as_deref());
        let before: Vec<Membership> = before.take(3).map(|it| it.membership).collect();
        before == [Membership::Leave, Membership::Invite, Membership::Knock]
    }
}

fn forbidden() -> UsirError {
    UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, "HTTP 403")
}
