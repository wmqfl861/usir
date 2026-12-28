// SPDX-License-Identifier: AGPL-3.0-only

//! The rooms of communities in a [`FakeMatrix`]: made as the U社 server
//! modules make them (`usir_synapse/community/`), and looked at as they do.
//! For `crate::server_api`.

use serde_json::Map;
use usir_types::server_api::{CommunityCard, NewCommunity};
use usir_types::{CommunityRef, JoinMode};

use super::*;

/// The account of the server that creates the rooms of its communities.
const SERVICE_ACCOUNT: &str = "usir-service";

pub(super) const SETTINGS: &str = "org.usir.community";
const CHANNELS: &str = "org.usir.community.channels";
const DISSOLVED: &str = "org.usir.community.dissolved";
const FROZEN: &str = "org.usir.community.frozen";
const JOIN_QUESTION: &str = "org.usir.community.join_question";
const LISTING: &str = "org.usir.community.listing";
const MUTE: &str = "org.usir.community.mute";
const MUTE_ALL: &str = "org.usir.community.mute_all";
const ROLES: &str = "org.usir.community.roles";
pub(super) const STATUS: &str = "org.usir.community.status";
pub(super) const CHANNEL: &str = "org.usir.channel";

/// The channels of a new community: key, name and kind, in their order.
const NEW_CHANNELS: [(&str, &str, &str); 3] = [
    ("general", "综合聊天", "chat"),
    ("announcements", "群公告", "announcement"),
    ("files", "群文件", "files"),
];

/// What the server knows about a community that it has.
pub(crate) struct KnownCommunity {
    pub(crate) name: String,
    pub(crate) avatar: Option<String>,
    pub(crate) owner: UserId,
    pub(crate) join_mode: JoinMode,
    pub(crate) join_question: Option<String>,
    /// Members of the space, without the service account.
    pub(crate) members: Vec<UserId>,
    pub(crate) admins: Vec<UserId>,
    pub(crate) dissolved: bool,
    /// When it will be, while the operator is closing it.
    pub(crate) dissolves: Option<Timestamp>,
}

impl KnownCommunity {
    /// Whether `user` is its owner or one of its admins.
    pub(crate) fn is_managed_by(&self, user: &UserId) -> bool {
        self.members.contains(user) && (self.owner == *user || self.admins.contains(user))
    }
}

/// The rule of a space whose community lets people in this way.
fn join_rule(mode: JoinMode) -> &'static str {
    match mode {
        JoinMode::Open => "public",
        JoinMode::Approval => "knock",
        JoinMode::Invite => "invite",
    }
}

impl Server {
    /// The community whose space `space` is; `None` when it is none.
    pub(super) fn community(&self, space: &RoomId) -> Option<KnownCommunity> {
        let settings = self.state_content(space, SETTINGS, "")?;
        let text = |event_type: &str, field: &str| {
            let content = self.state_content(space, event_type, "")?;
            content[field].as_str().map(str::to_owned)
        };
        let creators = self.creators(space);
        let joined = self.rooms.get(space)?.members.iter();
        let admins = self
            .state_content(space, ROLES, "")
            .and_then(|roles| roles["admins"].as_array());
        Some(KnownCommunity {
            name: text("m.room.name", "name").unwrap_or_default(),
            avatar: text("m.room.avatar", "url"),
            owner: UserId::new(settings["owner"].as_str()?),
            join_mode: serde_json::from_value(settings["join_mode"].clone()).ok()?,
            join_question: text(JOIN_QUESTION, "question"),
            members: joined
                .filter(|(user, membership)| **membership == Membership::Join && !creators.contains(user))
                .map(|(user, _)| user.clone())
                .collect(),
            admins: admins
                .into_iter()
                .flatten()
                .filter_map(|admin| admin.as_str().map(UserId::new))
                .collect(),
            dissolved: self.state_content(space, DISSOLVED, "").is_some(),
            dissolves: self
                .state_content(space, FROZEN, "")
                .filter(|frozen| frozen["frozen"] == true)
                .and_then(|frozen| frozen["dissolves_ts"].as_i64().map(Timestamp::from_millis)),
        })
    }

    /// The card with which the directory lists the community, if its owner
    /// lists it and nobody is closing it.
    fn card(&self, space: &RoomId) -> Option<CommunityCard> {
        let goes_on = |community: &KnownCommunity| !community.dissolved && community.dissolves.is_none();
        let community = self.community(space).filter(goes_on)?;
        let key = (LISTING.to_owned(), String::new());
        let listing = self.rooms.get(space)?.state.get(&key)?;
        let listed = listing.content["listed"] == true && community.join_mode != JoinMode::Invite;
        let text = |field: &str| listing.content[field].as_str().map(str::to_owned);
        let topic = self.state_content(space, "m.room.topic", "");
        listed.then_some(CommunityCard {
            community: CommunityRef {
                server_name: self.name.clone(),
                space_id: space.clone(),
            },
            name: community.name,
            description: topic.and_then(|topic| topic["topic"].as_str().map(str::to_owned)),
            avatar: community.avatar,
            category: text("category")?,
            tags: serde_json::from_value(listing.content["tags"].clone()).ok()?,
            language: text("lang")?,
            join_mode: community.join_mode,
            member_count: community.members.len() as u32,
            updated: listing.origin_server_ts,
        })
    }

    /// Creates a room with `initial` as its state after the creation event,
    /// and lets `owner` in.
    fn create_community_room(
        &mut self,
        creation: Value,
        encrypted: bool,
        name: &str,
        initial: Vec<StateEvent>,
        owner: &UserId,
    ) -> Result<RoomId> {
        let request = CreateRoom {
            encrypted,
            name: Some(name.to_owned()),
            creation_content: creation.as_object().cloned().unwrap_or_default(),
            initial_state: initial,
            ..CreateRoom::default()
        };
        let service = self.user_id(SERVICE_ACCOUNT);
        self.accounts.entry(service.clone()).or_default();
        let room = self.create_room(&service, None, request)?;
        self.set_membership(&room, owner, owner, Membership::Join)?;
        Ok(room)
    }
}

impl FakeMatrix {
    /// The community whose space `space` is, if this server has it.
    pub(crate) fn community(&self, space: &RoomId) -> Option<KnownCommunity> {
        self.lock().community(space)
    }

    /// Whether this server has deleted `room` ([`Self::delete_room`]).
    pub(crate) fn has_deleted(&self, room: &RoomId) -> bool {
        self.lock().deleted_rooms.contains_key(room)
    }

    /// The communities that `user` is in, and that have not been dissolved.
    pub(crate) fn communities_of(&self, user: &UserId) -> Vec<KnownCommunity> {
        let server = self.lock();
        let all = server.rooms.keys().filter_map(|room| server.community(room));
        all.filter(|community| !community.dissolved && community.members.contains(user))
            .collect()
    }

    /// What the directory has of this server's communities.
    pub(crate) fn listed_communities(&self) -> Vec<CommunityCard> {
        let server = self.lock();
        server.rooms.keys().filter_map(|room| server.card(room)).collect()
    }

    /// The operator of this server closes the community whose space is
    /// `space`, for it to be dissolved at `dissolves`, or takes that back:
    /// the service account says so, and nobody comes in meanwhile without an
    /// invitation. What the server refuses the owner and the admins then the
    /// fake does not.
    pub(crate) fn close_community(&self, space: &RoomId, dissolves: Option<Timestamp>) -> Result<()> {
        let mut server = self.lock();
        let community = server.community(space);
        let community = community.ok_or_else(|| UsirError::not_found("no community of this server"))?;
        let (frozen, rule) = match dissolves {
            Some(at) => (json!({ "v": 1, "frozen": true, "dissolves_ts": at }), "invite"),
            None => (json!({ "v": 1, "frozen": false }), join_rule(community.join_mode)),
        };
        let service = server.user_id(SERVICE_ACCOUNT);
        for (event_type, content) in [(FROZEN, frozen), ("m.room.join_rules", json!({ "join_rule": rule }))] {
            let event = Outgoing {
                event_type,
                state_key: Some(""),
                content,
                sent_as: None,
            };
            server.send_event(space, &service, None, event, None)?;
        }
        Ok(())
    }

    /// The operator of this server deletes the message `event` in `room`: the
    /// service account does. Says who sent it. Again, it does nothing.
    pub(crate) fn delete_message(&self, room: &RoomId, event: &EventId) -> Result<UserId> {
        let mut server = self.lock();
        let service = server.user_id(SERVICE_ACCOUNT);
        let stored = server.room_mut(room)?;
        let position = stored.positions.get(event).copied();
        let position = position.ok_or_else(|| UsirError::not_found("no such message on this server"))?;
        let message = &mut stored.timeline[position];
        let sender = message.sender.clone();
        if message.deleted_by.insert((service.clone(), DeviceId::new("operator"))) {
            server.take_down(room, event, &service, None)?;
        }
        Ok(sender)
    }

    /// Creates a community as `createCommunity` of C3 does: the space with
    /// its settings, the three first channels and the status that names them,
    /// with `owner` in all of them.
    pub(crate) fn create_community(&self, owner: &UserId, new: &NewCommunity, retention_days: u32) -> Result<RoomId> {
        let mut server = self.lock();
        let encrypted = new.join_mode.encrypted();
        let channels: Vec<_> = (0..)
            .zip(NEW_CHANNELS)
            .map(|(order, (key, name, kind))| json!({ "key": key, "name": name, "kind": kind, "order": order }))
            .collect();
        let by_the_owner = [SETTINGS, ROLES, CHANNELS, LISTING, JOIN_QUESTION, DISSOLVED];
        let named = ["m.room.name", "m.room.avatar", "m.room.topic"];
        let owner_writes = by_the_owner.into_iter().chain(named).map(|name| (name, 90));
        let admins_write = [MUTE, MUTE_ALL].into_iter().map(|name| (name, 50));
        let events: Map<String, Value> = owner_writes
            .chain(admins_write)
            .map(|(name, level)| (name.to_owned(), json!(level)))
            .collect();
        let levels = |events: Value, events_default: u32, removes: u32| {
            json!({
                "users": { owner.as_str(): 90 }, "users_default": 0,
                "events": events, "events_default": events_default, "state_default": 100,
                "invite": 50, "kick": removes, "ban": removes,
            })
        };
        let mut initial = vec![
            StateEvent::new("m.room.power_levels", levels(Value::Object(events), 100, 50)),
            StateEvent::new("m.room.join_rules", json!({ "join_rule": join_rule(new.join_mode) })),
            StateEvent::new(
                SETTINGS,
                json!({
                    "v": 1, "owner": owner, "join_mode": new.join_mode, "retention_days": retention_days,
                    "history_visible": true, "file_uploaders": "members",
                }),
            ),
            StateEvent::new(ROLES, json!({ "v": 1, "admins": [] })),
            StateEvent::new(CHANNELS, json!({ "v": 1, "channels": channels })),
        ];
        if let Some(description) = new.description.as_ref().filter(|text| !text.is_empty()) {
            initial.push(StateEvent::new("m.room.topic", json!({ "topic": description })));
        }
        if let Some(avatar) = &new.avatar {
            initial.push(StateEvent::new("m.room.avatar", json!({ "url": avatar })));
        }
        let creation = json!({ "type": "m.space", "org.usir.origin": { "v": 1, "encrypted": encrypted } });
        let space = server.create_community_room(creation, false, &new.name, initial, owner)?;

        let mut rooms = Map::new();
        for (key, name, kind) in NEW_CHANNELS {
            let marker = json!({ "v": 1, "space_id": space, "key": key, "kind": kind });
            let writes = if kind == "announcement" { 50 } else { 0 };
            let allow = json!([{ "type": "m.room_membership", "room_id": space }]);
            let state = vec![
                StateEvent::new("m.room.power_levels", levels(json!({}), writes, 100)),
                StateEvent::new(
                    "m.room.join_rules",
                    json!({ "join_rule": "restricted", "allow": allow }),
                ),
                StateEvent::new(CHANNEL, marker.clone()),
            ];
            let mut origin = marker;
            origin["encrypted"] = json!(encrypted);
            let creation = json!({ "org.usir.origin": origin });
            let room = server.create_community_room(creation, encrypted, name, state, owner)?;
            rooms.insert(key.to_owned(), json!(room));
        }
        let status = json!({
            "v": 1, "processed_event_id": "$first", "channels": rooms, "rejected": [],
        });
        let service = server.user_id(SERVICE_ACCOUNT);
        let status = Outgoing {
            event_type: STATUS,
            state_key: Some(""),
            content: status,
            sent_as: None,
        };
        server.send_event(&space, &service, None, status, None)?;
        Ok(space)
    }
}
