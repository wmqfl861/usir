// SPDX-License-Identifier: AGPL-3.0-only

//! The community events of C4 (`contracts/events/community/`, defined by
//! WP2) as the app reads them.
//!
//! Parsing is lenient where the contract allows it: a receiver ignores fields
//! it does not know, and content that does not parse counts as absent. The
//! reconciler writes the accepted content back over a rejected desired-state
//! event, so the space's current state is what is in effect.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use usir_types::error_codes::{
    USIR_COMMUNITY_LIMIT_EXCEEDED, USIR_GOVERNANCE_COMMUNITY_BLOCKED, USIR_GOVERNANCE_SERVER_BLOCKED,
};
use usir_types::matrix::RoomProfile;
use usir_types::{CommunityRef, EventId, JoinMode, MediaUri, ReportReason, RoomId, Timestamp, UserId};

/// `org.usir.community`: the owner's settings.
pub const SETTINGS: &str = "org.usir.community";
/// `org.usir.community.roles`: the admins.
pub const ROLES: &str = "org.usir.community.roles";
/// `org.usir.community.channels`: the channel list.
pub const CHANNELS: &str = "org.usir.community.channels";
/// `org.usir.community.status`: the reconciler's result.
pub const STATUS: &str = "org.usir.community.status";
/// `org.usir.community.mute`: one member muted; the state key is the user ID
/// without the leading `@`.
pub const MUTE: &str = "org.usir.community.mute";
/// `org.usir.community.mute_all`.
pub const MUTE_ALL: &str = "org.usir.community.mute_all";
/// `org.usir.community.dissolved`.
pub const DISSOLVED: &str = "org.usir.community.dissolved";
/// `org.usir.community.frozen`: the operator of the community's server is
/// closing it. Only the service account writes it.
pub const FROZEN: &str = "org.usir.community.frozen";
/// `org.usir.community.listing`: directory data.
pub const LISTING: &str = "org.usir.community.listing";
/// `org.usir.community.join_question`.
pub const JOIN_QUESTION: &str = "org.usir.community.join_question";
/// `org.usir.channel`: the marker of a channel room.
pub const CHANNEL_MARKER: &str = "org.usir.channel";
/// `org.usir.origin`: the field of `m.room.create` with what the service
/// account created a room as.
pub const ORIGIN_FIELD: &str = "org.usir.origin";
/// `org.usir.dm`: the marker of a direct chat's room, which is no community
/// whatever else it has.
pub const DIRECT_CHAT_MARKER: &str = "org.usir.dm";
/// The field on membership and power-level events the reconciler sends:
/// the event that caused the action.
pub const CAUSE_FIELD: &str = "org.usir.cause";
/// `org.usir.community.application_closed`: a to-device message, not
/// encrypted, from the service account of the community's server to an
/// applicant whose application ended without letting them in.
pub const APPLICATION_CLOSED: &str = "org.usir.community.application_closed";
/// `org.usir.community.profile`: room account data of the space, how the
/// account wants to show in the community. WP6 defines this one.
pub const PROFILE: &str = "org.usir.community.profile";
/// `org.usir.report`: the report of a member or a message to the owner and
/// the admins, an encrypted to-device message (`contracts/events/report/`).
pub const REPORT: &str = "org.usir.report";
/// `org.usir.report.ack`: the app of one of them has it, an encrypted
/// to-device message to the reporter.
pub const REPORT_ACK: &str = "org.usir.report.ack";
/// The longest reason `application_closed` carries, in characters.
pub const MAX_CLOSING_REASON: usize = 500;
/// The longest name of a community, of a channel and of a member in a
/// community, in characters.
pub const MAX_NAME: usize = 64;
/// The longest description of a community, in characters, as when one is
/// created (C3).
pub const MAX_DESCRIPTION: usize = 1000;
/// The longest join question, in characters.
pub const MAX_JOIN_QUESTION: usize = 500;
/// The longest ID of a media claim, in characters.
pub const MAX_CLAIM_ID: usize = 64;
/// As many changes back [`former_profiles`] goes.
pub const MAX_FORMER: usize = 10;
/// The longest comment of a report, in characters.
pub const MAX_COMMENT: usize = 1000;
/// The most tags of a listing.
pub const MAX_TAGS: usize = 5;
/// The longest tag, in characters.
pub const MAX_TAG: usize = 32;

/// The desired-state events: what the owner and admins write and the
/// reconciler checks and applies.
pub const DESIRED: [&str; 8] = [
    SETTINGS,
    ROLES,
    CHANNELS,
    LISTING,
    JOIN_QUESTION,
    DISSOLVED,
    MUTE,
    MUTE_ALL,
];

/// The kind of a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    /// Announcements: only the owner and admins post.
    Announcement,
    /// Group files: one message per file.
    Files,
    /// An ordinary channel.
    Chat,
}

/// Who may upload group files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileUploaders {
    /// The owner and admins.
    Admins,
    /// Every member.
    Members,
}

/// `org.usir.community`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The owner.
    pub owner: UserId,
    /// How people join.
    pub join_mode: JoinMode,
    /// How long chat channel messages are kept on the community's server.
    pub retention_days: u32,
    /// Whether new members may see chat channel messages sent before they
    /// joined. Announcements and group files stay visible.
    pub history_visible: bool,
    /// Who may upload group files.
    pub file_uploaders: FileUploaders,
}

/// One entry of `org.usir.community.channels`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelSpec {
    /// The channel's stable key.
    pub key: String,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: ChannelKind,
    /// Its position; the list is sorted by it.
    pub order: u32,
}

/// Why the reconciler did not apply a desired-state event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    /// The content does not match the schema.
    InvalidFormat,
    /// The writer may not change this.
    InsufficientPower,
    /// A mute of the owner or an admin.
    InvalidMuteTarget,
    /// Over a limit of the server, for example the number of channels.
    LimitExceeded,
    /// A change the server does not support, for example back to open.
    UnsupportedChange,
    /// A reason this version does not know yet.
    #[serde(other)]
    Other,
}

/// One rejected desired-state event of the status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rejected {
    /// The event.
    pub event_id: EventId,
    /// Its type.
    #[serde(rename = "type")]
    pub event_type: String,
    /// Its state key when not empty; for a mute the muted user ID without `@`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_key: Option<String>,
    /// Why.
    pub reason: RejectReason,
}

/// A member of an encrypted community waiting for channel invitations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingInvite {
    /// The member.
    pub user_id: UserId,
    /// When the member joined the space.
    pub since: Timestamp,
    /// Keys of the channels without an invitation, in channel order.
    pub channels: Vec<String>,
}

/// `org.usir.community.status`, written only by the service account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The newest desired-state event the reconciler has checked.
    pub processed_event_id: Option<EventId>,
    /// Channel key to channel room.
    pub channels: BTreeMap<String, RoomId>,
    /// Desired-state events that did not take effect, newest first.
    pub rejected: Vec<Rejected>,
    /// Members waiting for channel invitations, the longest waiting first,
    /// at most 100.
    pub pending_invites: Vec<PendingInvite>,
    /// How many members are waiting in all.
    pub pending_total: u32,
}

impl Status {
    /// The channel key of a room the space lists as a channel.
    pub fn channel_key(&self, room: &RoomId) -> Option<&str> {
        self.channels
            .iter()
            .find(|(_, listed)| *listed == room)
            .map(|(key, _)| key.as_str())
    }

    /// The rooms the space lists as channels.
    pub fn rooms(&self) -> BTreeSet<&RoomId> {
        self.channels.values().collect()
    }

    /// The waiting-list entry of `user`.
    pub fn pending_for(&self, user: &UserId) -> Option<&PendingInvite> {
        self.pending_invites.iter().find(|p| &p.user_id == user)
    }

    /// Whether `user` may be waiting for channel invitations: the list names
    /// them, or has more members than it shows.
    pub fn may_wait(&self, user: &UserId) -> bool {
        let shown = u32::try_from(self.pending_invites.len()).unwrap_or(u32::MAX);
        self.pending_for(user).is_some() || self.pending_total > shown
    }
}

/// `org.usir.community.mute`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mute {
    /// When the mute ends.
    pub until: Timestamp,
}

/// `org.usir.community.listing`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// Whether the community is in the directory.
    pub listed: bool,
    /// The interest category.
    pub category: Option<String>,
    /// Up to five tags.
    pub tags: Vec<String>,
    /// The language.
    pub lang: Option<String>,
}

/// Which channel of which community a room is: what it says about itself
/// (`org.usir.channel`), which anyone can write into a room of their own, or
/// what it was created as ([`Origin`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelMarker {
    /// The space of the community.
    pub space_id: RoomId,
    /// Its key.
    pub key: String,
    /// Its kind.
    pub kind: ChannelKind,
}

/// `org.usir.origin`: what a room of a community was created as. The ID of
/// the room proves it ([`usir_types::room_creation`]), and nobody can change
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// Whether the community was end-to-end encrypted then. Once it is, it
    /// stays so for good: `true` holds for the whole community from then on,
    /// while `false` says nothing about later.
    pub encrypted: bool,
    /// Which channel it is; `None` for a space.
    pub channel: Option<ChannelMarker>,
}

/// How an application ended without letting the applicant in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationOutcome {
    /// An owner or admin turned it down.
    Refused,
    /// An owner or admin banned the applicant.
    Banned,
    /// The community was dissolved while the application waited.
    Dissolved,
}

/// `org.usir.community.application_closed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplicationClosed {
    /// The community's server.
    pub server_name: String,
    /// The community's space.
    pub space_id: RoomId,
    /// How the application ended.
    pub outcome: ApplicationOutcome,
    /// The leave or ban event in the space that ended it.
    pub event_id: EventId,
    /// When that event was sent, by the server's clock.
    pub ts: Timestamp,
    /// The reason given with a refusal or ban.
    pub reason: Option<String>,
}

/// The message that a report is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedMessage {
    /// The key of its channel.
    pub channel_key: String,
    /// The message.
    pub event_id: EventId,
}

/// `org.usir.report`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Chosen by the reporter's app, a UUID version 7: the same in every copy.
    pub report_id: String,
    /// The community.
    pub community: CommunityRef,
    /// The message it is about, if it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<ReportedMessage>,
    /// The member it is about; with a message, who sent that, `None` when
    /// nobody vouches for its sender. There is a message or a member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<UserId>,
    /// Why.
    pub reason: ReportReason,
    /// What the reporter wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    /// When the reporter sent it the first time, by the clock of their phone.
    pub sent: Timestamp,
}

fn version_ok(content: &Value) -> bool {
    content.get("v").and_then(Value::as_u64).is_some_and(|v| v >= 1)
}

fn string(content: &Value, field: &str) -> Option<String> {
    content.get(field).and_then(Value::as_str).map(ToOwned::to_owned)
}

fn timestamp(content: &Value, field: &str) -> Option<Timestamp> {
    content
        .get(field)
        .and_then(Value::as_i64)
        .filter(|ms| *ms >= 0)
        .map(Timestamp::from_millis)
}

fn enum_value<T: for<'de> Deserialize<'de>>(content: &Value, field: &str) -> Option<T> {
    serde_json::from_value(content.get(field)?.clone()).ok()
}

/// Parses `org.usir.community`.
pub fn parse_settings(content: &Value) -> Option<Settings> {
    if !version_ok(content) {
        return None;
    }
    Some(Settings {
        owner: UserId::new(string(content, "owner")?),
        join_mode: enum_value(content, "join_mode")?,
        retention_days: u32::try_from(content.get("retention_days")?.as_u64()?).ok()?,
        history_visible: content.get("history_visible")?.as_bool()?,
        file_uploaders: enum_value(content, "file_uploaders")?,
    })
}

/// Parses `org.usir.community.roles`: the admins.
pub fn parse_roles(content: &Value) -> Option<BTreeSet<UserId>> {
    if !version_ok(content) {
        return None;
    }
    Some(
        content
            .get("admins")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .map(UserId::new)
            .collect(),
    )
}

/// Parses `org.usir.community.channels`, sorted by order, then key.
pub fn parse_channels(content: &Value) -> Option<Vec<ChannelSpec>> {
    if !version_ok(content) {
        return None;
    }
    Some(sorted_channels(content.get("channels")?.as_array()?))
}

/// The entries of a channel list that parse, sorted by order, then key.
pub fn sorted_channels(entries: &[Value]) -> Vec<ChannelSpec> {
    let parsed = entries.iter().filter_map(|c| serde_json::from_value(c.clone()).ok());
    let mut channels: Vec<ChannelSpec> = parsed.collect();
    channels.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.key.cmp(&b.key)));
    channels
}

/// Parses `org.usir.community.status`.
pub fn parse_status(content: &Value) -> Option<Status> {
    if !version_ok(content) {
        return None;
    }
    let channels = content
        .get("channels")?
        .as_object()?
        .iter()
        .filter_map(|(key, room)| Some((key.clone(), RoomId::new(room.as_str()?))))
        .collect();
    let rejected = content
        .get("rejected")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|r| serde_json::from_value(r.clone()).ok())
                .collect()
        })
        .unwrap_or_default();
    let pending_invites: Vec<PendingInvite> = content
        .get("pending_invites")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|p| {
                    Some(PendingInvite {
                        user_id: UserId::new(string(p, "user_id")?),
                        since: timestamp(p, "since_ts")?,
                        channels: p
                            .get("channels")?
                            .as_array()?
                            .iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let pending_total = content
        .get("pending_total")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
        .max(u32::try_from(pending_invites.len()).unwrap_or(u32::MAX));
    Some(Status {
        processed_event_id: string(content, "processed_event_id").map(EventId::new),
        channels,
        rejected,
        pending_invites,
        pending_total,
    })
}

/// Parses `org.usir.community.mute`; an empty content (the mute lifted)
/// gives `None`.
pub fn parse_mute(content: &Value) -> Option<Mute> {
    if !version_ok(content) {
        return None;
    }
    Some(Mute {
        until: timestamp(content, "until_ts")?,
    })
}

/// Parses `org.usir.community.mute_all`.
pub fn parse_mute_all(content: &Value) -> bool {
    version_ok(content) && content.get("enabled").and_then(Value::as_bool).unwrap_or(false)
}

/// Parses `org.usir.community.dissolved`: when.
pub fn parse_dissolved(content: &Value) -> Option<Timestamp> {
    if !version_ok(content) {
        return None;
    }
    timestamp(content, "dissolved_ts")
}

/// Parses `org.usir.community.frozen`: when the community will be dissolved.
/// `None` when nobody is closing it, or that was taken back.
pub fn parse_frozen(content: &Value) -> Option<Timestamp> {
    let frozen = version_ok(content) && content.get("frozen").and_then(Value::as_bool) == Some(true);
    frozen.then(|| timestamp(content, "dissolves_ts"))?
}

/// Parses `org.usir.community.listing`.
pub fn parse_listing(content: &Value) -> Option<Listing> {
    if !version_ok(content) {
        return None;
    }
    Some(Listing {
        listed: content.get("listed")?.as_bool()?,
        category: string(content, "category"),
        tags: content
            .get("tags")
            .and_then(Value::as_array)
            .map(|t| t.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
            .unwrap_or_default(),
        lang: string(content, "lang"),
    })
}

/// Parses `org.usir.community.join_question`.
pub fn parse_join_question(content: &Value) -> Option<String> {
    if !version_ok(content) {
        return None;
    }
    string(content, "question").filter(|q| !q.is_empty())
}

/// Parses `org.usir.channel`.
pub fn parse_channel_marker(content: &Value) -> Option<ChannelMarker> {
    if !version_ok(content) {
        return None;
    }
    Some(ChannelMarker {
        space_id: RoomId::new(string(content, "space_id")?),
        key: string(content, "key")?,
        kind: enum_value(content, "kind")?,
    })
}

/// Parses `org.usir.origin` in the content of `m.room.create`.
pub fn parse_origin(creation: &Value) -> Option<Origin> {
    let origin = creation.get(ORIGIN_FIELD).filter(|origin| version_ok(origin))?;
    let channel = match origin.get("space_id") {
        Some(_) => Some(parse_channel_marker(origin)?),
        None => None,
    };
    Some(Origin {
        encrypted: origin.get("encrypted")?.as_bool()?,
        channel,
    })
}

/// The field of `org.usir.community.profile` for [`former_profiles`].
const FORMER: &str = "former";

/// A picture that the account has put on its server, which nobody else needs
/// to know more of than the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The address.
    pub uri: MediaUri,
    /// The claim by which the server keeps it
    /// ([`usir_types::media::MediaClaim::id`]).
    pub claim_id: String,
}

/// Parses `org.usir.community.profile`. What it does not say, or not as the
/// contract has it, shows as in the account's global profile.
pub fn parse_profile(content: &Value) -> RoomProfile {
    if !version_ok(content) {
        return RoomProfile::default();
    }
    let name_ok = |name: &String| !name.trim().is_empty() && name.chars().count() <= MAX_NAME;
    let picture_ok = |uri: &String| MediaUri::parse(uri).is_some();
    RoomProfile {
        displayname: string(content, "displayname").filter(name_ok),
        avatar_url: string(content, "avatar_url").filter(picture_ok),
    }
}

/// The picture in `org.usir.community.profile`, if it says by which claim
/// the account's server keeps it.
pub fn parse_own_picture(content: &Value) -> Option<Picture> {
    let uri = parse_profile(content).avatar_url?;
    let claim_ok = |id: &String| (1..=MAX_CLAIM_ID).contains(&id.chars().count());
    Some(Picture {
        uri: MediaUri::parse(&uri)?,
        claim_id: string(content, "avatar_claim_id").filter(claim_ok)?,
    })
}

/// One thing that an account changes about how it shows in a community;
/// with `None` it shows as in its global profile.
#[derive(Clone, Copy, Debug)]
pub enum ProfileChange<'a> {
    /// The nickname.
    Nickname(Option<&'a str>),
    /// The picture.
    Picture(Option<&'a Picture>),
}

/// `org.usir.community.profile` as it is now, `None` if there is none, with
/// `change`. What it said before goes to the front of [`former_profiles`].
/// The rest stays, also what this version does not know.
pub fn with_change(content: Option<Value>, change: ProfileChange<'_>) -> Value {
    let mut content = match content.filter(version_ok) {
        Some(Value::Object(fields)) => fields,
        _ => Map::from_iter([("v".to_owned(), json!(1))]),
    };
    let mut before = Map::new();
    let mut set = |field: &str, value: Option<&str>| {
        let old = match value {
            Some(value) => content.insert(field.to_owned(), json!(value)),
            None => content.remove(field),
        };
        before.extend(
            old.filter(|old| old.as_str() != value)
                .map(|old| (field.to_owned(), old)),
        );
    };
    match change {
        ProfileChange::Nickname(name) => set("displayname", name),
        ProfileChange::Picture(picture) => {
            set("avatar_url", picture.map(|picture| picture.uri.as_str()));
            set("avatar_claim_id", picture.map(|picture| picture.claim_id.as_str()));
        }
    }
    if !before.is_empty() {
        let before = Value::Object(before);
        let mut former = match content.remove(FORMER) {
            Some(Value::Array(former)) => former,
            _ => Vec::new(),
        };
        former.retain(|other| *other != before);
        former.insert(0, before);
        former.truncate(MAX_FORMER);
        content.insert(FORMER.to_owned(), former.into());
    }
    Value::Object(content)
}

/// What `org.usir.community.profile` said before its last changes, the
/// latest first: of each what it took away or replaced, in the same form.
pub fn former_profiles(content: &Value) -> Vec<Value> {
    let former = content.get(FORMER).and_then(Value::as_array);
    let in_full = |former: &Value| {
        let mut fields = former.as_object()?.clone();
        fields.insert("v".to_owned(), content.get("v")?.clone());
        Some(Value::Object(fields))
    };
    former
        .into_iter()
        .flatten()
        .take(MAX_FORMER)
        .filter_map(in_full)
        .collect()
}

/// Parses `org.usir.community.application_closed`. A reason longer than
/// the contract allows is cut to [`MAX_CLOSING_REASON`] characters.
pub fn parse_application_closed(content: &Value) -> Option<ApplicationClosed> {
    if !version_ok(content) {
        return None;
    }
    let community = content.get("community")?;
    Some(ApplicationClosed {
        server_name: string(community, "server_name").filter(|s| !s.is_empty())?,
        space_id: RoomId::new(string(community, "space_id").filter(|s| !s.is_empty())?),
        outcome: enum_value(content, "outcome")?,
        event_id: EventId::new(string(content, "event_id").filter(|s| !s.is_empty())?),
        ts: timestamp(content, "ts")?,
        reason: string(content, "reason")
            .filter(|r| !r.is_empty())
            .map(|r| r.chars().take(MAX_CLOSING_REASON).collect()),
    })
}

/// Parses `org.usir.report`. A comment longer than the contract allows is
/// not cut: no app of ours sends one.
pub fn parse_report(content: &Value) -> Option<Report> {
    if !version_ok(content) {
        return None;
    }
    let community = content.get("community")?;
    let target = content.get("target")?;
    let message = match string(target, "event_id") {
        Some(event_id) => Some(ReportedMessage {
            channel_key: string(content, "channel_key").filter(|key| !key.is_empty())?,
            event_id: EventId::new(event_id),
        }),
        None => None,
    };
    let user_id = string(target, "user_id").map(UserId::new);
    let comment = string(content, "comment").filter(|comment| !comment.is_empty());
    let too_long = comment.as_ref().is_some_and(|c| c.chars().count() > MAX_COMMENT);
    if message.is_none() && user_id.is_none() || too_long {
        return None;
    }
    Some(Report {
        report_id: report_id(content)?,
        community: CommunityRef {
            server_name: string(community, "server_name")?,
            space_id: RoomId::new(string(community, "space_id")?),
        },
        message,
        user_id,
        reason: enum_value(content, "reason")?,
        comment,
        sent: timestamp(content, "sent_ts")?,
    })
}

/// The content of `org.usir.report` for `report`.
pub fn report_content(report: &Report) -> Value {
    let Report {
        report_id,
        community,
        message,
        user_id,
        reason,
        comment,
        sent,
    } = report;
    let mut content = json!({
        "v": 1,
        "report_id": report_id,
        "community": { "server_name": community.server_name, "space_id": community.space_id },
        "target": {},
        "reason": reason,
        "sent_ts": sent.as_millis(),
    });
    if let Some(message) = message {
        content["channel_key"] = json!(message.channel_key);
        content["target"]["event_id"] = json!(message.event_id);
    }
    if let Some(user_id) = user_id {
        content["target"]["user_id"] = json!(user_id);
    }
    if let Some(comment) = comment {
        content["comment"] = json!(comment);
    }
    content
}

/// The report that `org.usir.report.ack` is about.
pub fn parse_report_ack(content: &Value) -> Option<String> {
    version_ok(content).then(|| report_id(content)).flatten()
}

/// The content of `org.usir.report.ack` for the report `report_id`.
pub fn report_ack_content(report_id: &str) -> Value {
    json!({ "v": 1, "report_id": report_id })
}

/// `report_id` of a report, when it is one: a UUID in lower case with its
/// hyphens. It goes into the key of a record.
fn report_id(content: &Value) -> Option<String> {
    let is_id = |id: &String| {
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        id.len() == 36
            && id.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                _ => hex(b),
            })
    };
    string(content, "report_id").filter(is_id)
}

/// The event an action of the reconciler followed from (`org.usir.cause` on
/// a membership or power-level event).
pub fn parse_cause(content: &Value) -> Option<EventId> {
    let cause = content.get(CAUSE_FIELD)?;
    if !version_ok(cause) {
        return None;
    }
    string(cause, "event_id").map(EventId::new)
}

/// A limit of a server that a join can run into (`limit` of
/// `USIR_COMMUNITY_LIMIT_EXCEEDED`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinLimit {
    /// Members of one community: it is full.
    Members,
    /// Communities one account is in at the same time.
    JoinedCommunities,
}

/// What the operator of a server decided that it does not deal with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Blocked {
    /// The server on the other side: that of the community or that of the
    /// member. `USIR_GOVERNANCE_SERVER_BLOCKED`.
    Server,
    /// The community. `USIR_GOVERNANCE_COMMUNITY_BLOCKED`.
    Community,
}

/// Why a server undid a join: `error` in the `org.usir.cause` of the leave
/// event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinUndone {
    /// The limit that was reached; `None` for one this version does not
    /// know, and for another error.
    pub limit: Option<JoinLimit>,
    /// The most the server allows, if it said so.
    pub max: Option<u32>,
    /// The server does not deal with the other side, whenever the member
    /// joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Blocked>,
}

/// Whether a leave event undoes a join, and why. The caller checks who sent
/// it.
pub fn parse_join_undone(content: &Value) -> Option<JoinUndone> {
    let cause = content.get(CAUSE_FIELD).filter(|c| version_ok(c))?;
    let error = cause.get("error")?;
    let errcode = string(error, "errcode").filter(|c| !c.is_empty())?;
    let mut undone = JoinUndone::default();
    match errcode.as_str() {
        USIR_COMMUNITY_LIMIT_EXCEEDED => {
            undone.limit = enum_value(error, "limit");
            undone.max = error
                .get("max")
                .and_then(Value::as_u64)
                .and_then(|max| u32::try_from(max).ok())
                .filter(|max| *max > 0);
        }
        USIR_GOVERNANCE_SERVER_BLOCKED => undone.blocked = Some(Blocked::Server),
        USIR_GOVERNANCE_COMMUNITY_BLOCKED => undone.blocked = Some(Blocked::Community),
        _ => {}
    }
    Some(undone)
}

/// The state key of a mute: the user ID without the leading `@`.
pub fn mute_state_key(user: &UserId) -> &str {
    user.as_str().strip_prefix('@').unwrap_or(user.as_str())
}

/// The user a mute's state key names.
pub fn mute_target(state_key: &str) -> UserId {
    UserId::new(format!("@{state_key}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn event_types_are_in_the_namespace() {
        for name in [
            SETTINGS,
            ROLES,
            CHANNELS,
            STATUS,
            MUTE,
            MUTE_ALL,
            DISSOLVED,
            FROZEN,
            LISTING,
            JOIN_QUESTION,
            CHANNEL_MARKER,
            ORIGIN_FIELD,
            CAUSE_FIELD,
            REPORT,
            REPORT_ACK,
        ] {
            assert!(
                name.starts_with(&format!("{}.", usir_types::constants::NAMESPACE)),
                "{name}"
            );
        }
    }

    #[test]
    fn a_profile_shows_what_the_contract_allows() {
        let both = json!({ "v": 2, "displayname": "书虫", "avatar_url": "mxc://usir.test/worm", "later": 1 });
        let profile = parse_profile(&both);
        assert_eq!(profile.displayname.as_deref(), Some("书虫"));
        assert_eq!(profile.avatar_url.as_deref(), Some("mxc://usir.test/worm"));
        let longest = "字".repeat(MAX_NAME);
        let name = |name: &str| parse_profile(&json!({ "v": 1, "displayname": name })).displayname;
        assert_eq!(name(&longest), Some(longest.clone()));
        for bad in ["", " \n", &format!("{longest}字")] {
            assert_eq!(name(bad), None, "{bad:?}");
        }
        let picture = json!({ "v": 1, "avatar_url": "https://usir.test/worm" });
        for nothing in [
            json!({}),
            json!({ "displayname": "书虫" }),
            json!({ "v": 0, "displayname": "书虫" }),
            json!({ "v": 1, "displayname": 7 }),
            picture,
        ] {
            assert_eq!(parse_profile(&nothing), RoomProfile::default(), "{nothing}");
        }
    }

    #[test]
    fn a_picture_needs_its_claim_to_be_given_up() {
        let picture = |uri: &str, claim: Value| {
            parse_own_picture(&json!({ "v": 1, "avatar_url": uri, "avatar_claim_id": claim }))
        };
        let longest = "c".repeat(MAX_CLAIM_ID);
        for claim in ["mc_1", &longest] {
            let found = picture("mxc://usir.test/worm", json!(claim)).expect(claim);
            assert_eq!((found.uri.as_str(), &*found.claim_id), ("mxc://usir.test/worm", claim));
        }
        for bad in [json!(""), json!(longest + "c"), json!(7), Value::Null] {
            assert_eq!(picture("mxc://usir.test/worm", bad.clone()), None, "{bad}");
        }
        assert_eq!(picture("mxc://usir.test/..", json!("mc_1")), None);
        assert_eq!(parse_own_picture(&json!({ "v": 1, "avatar_claim_id": "mc_1" })), None);
        let unversioned = json!({ "avatar_url": "mxc://usir.test/worm", "avatar_claim_id": "mc_1" });
        assert_eq!(parse_own_picture(&unversioned), None);
    }

    #[test]
    fn a_profile_reads_the_contract_examples() {
        let examples = examples(include_str!(
            "../../../contracts/events/community/org.usir.community.profile.schema.json"
        ));
        let picture = Picture {
            uri: MediaUri::parse("mxc://hs1.usir.test/GCmhgzMPRjqgpODLsNQzVuHZ").unwrap(),
            claim_id: "mc_8Jt2vQx0RkPz".to_owned(),
        };
        let (now, ended) = examples.split_at(3);
        let nickname = with_change(None, ProfileChange::Nickname(Some("书虫")));
        assert_eq!([with_change(Some(nickname), ProfileChange::Nickname(None))], ended);
        let expected = [(Some("书虫"), None), (Some("书虫"), Some(picture)), (None, None)];
        for (example, (name, picture)) in now.iter().zip(expected) {
            let read = parse_profile(example);
            assert_eq!(read.displayname.as_deref(), name);
            let uri = picture.as_ref().map(|picture| picture.uri.as_str());
            assert_eq!(read.avatar_url.as_deref(), uri);
            assert_eq!(parse_own_picture(example), picture);
            let named = with_change(None, ProfileChange::Nickname(name));
            assert_eq!(
                with_change(Some(named), ProfileChange::Picture(picture.as_ref())),
                *example
            );
        }
    }

    #[test]
    fn a_change_leaves_the_rest_of_the_profile() {
        use ProfileChange::{Nickname, Picture as Shown};
        let v1 = |name: &str| json!({ "v": 1, "displayname": name });
        assert_eq!(with_change(None, Nickname(Some("书虫"))), v1("书虫"));
        for nothing in [Nickname(None), Shown(None)] {
            assert_eq!(with_change(None, nothing), json!({ "v": 1 }));
        }
        let later = json!({
            "v": 2, "displayname": "书虫", "avatar_url": "mxc://usir.test/worm",
            "avatar_claim_id": "mc_1", "later": 1,
        });
        let without = |fields: &[&str]| {
            let mut content = later.clone();
            let mut taken = json!({});
            for field in fields {
                taken[field] = content.as_object_mut().unwrap().remove(*field).unwrap();
            }
            content["former"] = json!([taken]);
            content
        };
        let mut expected = later.clone();
        expected["displayname"] = json!("书生");
        expected["former"] = json!([{ "displayname": "书虫" }]);
        assert_eq!(with_change(Some(later.clone()), Nickname(Some("书生"))), expected);
        let nobody = with_change(Some(later.clone()), Nickname(None));
        assert_eq!(nobody, without(&["displayname"]));

        let other = Picture {
            uri: MediaUri::parse("mxc://usir.test/moth").unwrap(),
            claim_id: "mc_2".to_owned(),
        };
        let mut expected = later.clone();
        expected["avatar_url"] = json!("mxc://usir.test/moth");
        expected["avatar_claim_id"] = json!("mc_2");
        expected["former"] = json!([{ "avatar_url": "mxc://usir.test/worm", "avatar_claim_id": "mc_1" }]);
        assert_eq!(with_change(Some(later.clone()), Shown(Some(&other))), expected);
        assert_eq!(parse_own_picture(&expected), Some(other));
        let none = with_change(Some(later.clone()), Shown(None));
        assert_eq!(none, without(&["avatar_url", "avatar_claim_id"]));

        // What nobody can read is not worth keeping.
        let broken = json!({ "displayname": "书虫", "avatar_url": "mxc://usir.test/worm" });
        assert_eq!(with_change(Some(broken), Nickname(Some("书生"))), v1("书生"));
    }

    #[test]
    fn a_profile_says_what_was_there_before() {
        use ProfileChange::{Nickname, Picture as Shown};
        let picture = Picture {
            uri: MediaUri::parse("mxc://usir.test/worm").unwrap(),
            claim_id: "mc_1".to_owned(),
        };
        let former = |content: &Value| {
            let former = former_profiles(content);
            let read = |former| (parse_profile(former).displayname, parse_own_picture(former));
            former.iter().map(read).collect::<Vec<_>>()
        };
        let name = |name: &str| (Some(name.to_owned()), None);

        // The latest first, and each once. There was nothing at first, and
        // one change changes nothing.
        let mut content = with_change(None, Nickname(Some("书虫")));
        for change in [
            Shown(Some(&picture)),
            Nickname(Some("书生")),
            Shown(None),
            Nickname(Some("书虫")),
            Nickname(Some("书虫")),
        ] {
            content = with_change(Some(content), change);
        }
        let shown = (None, Some(picture));
        assert_eq!(former(&content), [name("书生"), shown.clone(), name("书虫")]);
        content = with_change(Some(content), Nickname(None));
        assert_eq!(former(&content), [name("书虫"), name("书生"), shown]);

        for number in 0..MAX_FORMER {
            content = with_change(Some(content), Nickname(Some(&number.to_string())));
        }
        content = with_change(Some(content), Nickname(None));
        let numbers = (0..MAX_FORMER).rev().map(|number| name(&number.to_string()));
        assert_eq!(former(&content), numbers.collect::<Vec<_>>());
        assert_eq!(content["former"].as_array().map(Vec::len), Some(MAX_FORMER));

        let too_many = vec![json!({ "displayname": "书虫" }); MAX_FORMER + 1];
        assert_eq!(former(&json!({ "v": 1, "former": too_many })).len(), MAX_FORMER);
        assert_eq!(former(&json!({ "v": 1, "former": ["书虫", {}] })), [(None, None)]);
        for none in [json!({ "v": 1 }), json!({ "v": 1, "former": "书虫" }), Value::Null] {
            assert_eq!(former(&none), []);
        }
    }

    #[test]
    fn settings_need_every_required_field() {
        let content = json!({
            "v": 1, "owner": "@o:hs1.usir.test", "join_mode": "approval",
            "retention_days": 30, "history_visible": true, "file_uploaders": "admins",
            "future_field": 1,
        });
        let settings = parse_settings(&content).expect("valid");
        assert_eq!(settings.join_mode, JoinMode::Approval);
        assert!(settings.join_mode.encrypted());
        for field in [
            "v",
            "owner",
            "join_mode",
            "retention_days",
            "history_visible",
            "file_uploaders",
        ] {
            let mut broken = content.clone();
            broken.as_object_mut().unwrap().remove(field);
            assert_eq!(parse_settings(&broken), None, "{field}");
        }
        let mut unknown = content.clone();
        unknown["join_mode"] = json!("secret");
        assert_eq!(parse_settings(&unknown), None);
    }

    #[test]
    fn channels_sort_by_order_and_skip_broken_entries() {
        let content = json!({ "v": 1, "channels": [
            { "key": "general", "name": "综合", "kind": "chat", "order": 0 },
            { "key": "files", "name": "群文件", "kind": "files", "order": 2 },
            { "key": "announcements", "name": "群公告", "kind": "announcement", "order": 1 },
            { "key": "bad", "name": "x", "kind": "voice", "order": 3 },
        ]});
        let channels = parse_channels(&content).expect("valid");
        let keys: Vec<_> = channels.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["general", "announcements", "files"]);
    }

    #[test]
    fn status_reads_the_waiting_list() {
        let content = json!({
            "v": 1,
            "processed_event_id": "$e1",
            "channels": { "general": "!g", "announcements": "!a" },
            "rejected": [
                { "event_id": "$m", "type": MUTE, "state_key": "a:hs1.usir.test", "reason": "invalid_mute_target" },
                { "event_id": "$n", "type": SETTINGS, "reason": "something_new" },
            ],
            "pending_invites": [
                { "user_id": "@p:hs2.usir.test", "since_ts": 1000, "channels": ["announcements", "general"] },
            ],
            "pending_total": 3,
        });
        let status = parse_status(&content).expect("valid");
        assert_eq!(status.channel_key(&RoomId::new("!g")), Some("general"));
        assert_eq!(status.channel_key(&RoomId::new("!x")), None);
        assert_eq!(status.rejected[0].reason, RejectReason::InvalidMuteTarget);
        assert_eq!(status.rejected[1].reason, RejectReason::Other);
        let waiting = status.pending_for(&UserId::new("@p:hs2.usir.test")).expect("listed");
        assert_eq!(waiting.since, Timestamp::from_millis(1000));
        assert_eq!(waiting.channels, ["announcements", "general"]);
        assert_eq!(status.pending_total, 3);
    }

    #[test]
    fn an_empty_mute_lifts_it() {
        assert_eq!(parse_mute(&json!({})), None);
        assert_eq!(
            parse_mute(&json!({ "v": 1, "until_ts": 5 })),
            Some(Mute {
                until: Timestamp::from_millis(5)
            })
        );
        let user = UserId::new("@m:hs1.usir.test");
        assert_eq!(mute_state_key(&user), "m:hs1.usir.test");
        assert_eq!(mute_target(mute_state_key(&user)), user);
    }

    #[test]
    fn what_a_room_was_created_as_reads_the_contract_examples() {
        let schema: Value = serde_json::from_str(include_str!(
            "../../../contracts/events/community/field.org.usir.origin.schema.json"
        ))
        .unwrap();
        let [space, channel] = schema["examples"].as_array().unwrap().as_slice() else {
            panic!("the contract has a space and a channel");
        };
        let origin = |field: &Value| parse_origin(&json!({ "room_version": "12", ORIGIN_FIELD: field }));
        let marker = ChannelMarker {
            space_id: RoomId::new("!Hq3G0XlWb2N8pT1vYcR5kE7aJ9sD4fZ6mL0nB2xC8wQ"),
            key: "general".into(),
            kind: ChannelKind::Chat,
        };
        for (field, channel) in [(space, None), (channel, Some(marker))] {
            for encrypted in [true, false] {
                let mut field = field.clone();
                field["encrypted"] = json!(encrypted);
                let channel = channel.clone();
                assert_eq!(origin(&field), Some(Origin { encrypted, channel }));
            }
        }

        assert_eq!(parse_origin(&json!({ "room_version": "12" })), None);
        // A channel says which one it is, and every room whether it was
        // encrypted.
        for (example, missing) in [
            (space, "v"),
            (space, "encrypted"),
            (channel, "v"),
            (channel, "encrypted"),
            (channel, "key"),
            (channel, "kind"),
        ] {
            let mut field = example.clone();
            field.as_object_mut().unwrap().remove(missing);
            assert_eq!(origin(&field), None, "{missing} in {example}");
        }
        for (example, name, wrong) in [
            (space, "v", json!(0)),
            (space, "encrypted", json!("no")),
            (channel, "v", json!(0)),
            (channel, "encrypted", json!("no")),
            (channel, "space_id", json!(7)),
            (channel, "kind", json!("cinema")),
        ] {
            let mut field = example.clone();
            field[name] = wrong;
            assert_eq!(origin(&field), None, "{name} in {example}");
        }
    }

    #[test]
    fn cause_comes_from_the_reconciler_field() {
        let content = json!({ "membership": "leave", CAUSE_FIELD: { "v": 1, "event_id": "$kick" } });
        assert_eq!(parse_cause(&content), Some(EventId::new("$kick")));
        assert_eq!(parse_cause(&json!({ "membership": "leave" })), None);
    }

    #[test]
    fn a_join_undone_reads_the_contract_example() {
        let schema: Value = serde_json::from_str(include_str!(
            "../../../contracts/events/community/field.org.usir.cause.schema.json"
        ))
        .expect("the schema is JSON");
        let examples = schema["examples"].as_array().expect("examples");
        let content = |cause: &Value| json!({ "membership": "leave", CAUSE_FIELD: cause });
        assert_eq!(parse_join_undone(&content(&examples[0])), None);
        assert_eq!(
            parse_join_undone(&content(&examples[1])),
            Some(JoinUndone {
                limit: Some(JoinLimit::Members),
                max: Some(5000),
                blocked: None,
            })
        );
        assert_eq!(
            parse_join_undone(&content(&examples[2])),
            Some(JoinUndone {
                blocked: Some(Blocked::Server),
                ..JoinUndone::default()
            })
        );
        // The join it undoes is the cause.
        assert_eq!(
            parse_cause(&content(&examples[1])).map(|e| e.to_string()),
            examples[1]["event_id"].as_str().map(ToOwned::to_owned)
        );
    }

    #[test]
    fn a_join_undone_for_something_new_still_counts() {
        let read = |error: Value| {
            parse_join_undone(&json!({
                "membership": "leave",
                CAUSE_FIELD: { "v": 1, "event_id": "$join", "error": error },
            }))
        };
        let limit = |limit: Option<JoinLimit>, max: Option<u32>| {
            Some(JoinUndone {
                limit,
                max,
                blocked: None,
            })
        };
        assert_eq!(
            read(json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "limit": "joined_communities", "max": 200 })),
            limit(Some(JoinLimit::JoinedCommunities), Some(200))
        );
        assert_eq!(
            read(json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "limit": "something_new", "max": 7 })),
            limit(None, Some(7))
        );
        for max in [json!(0), json!(-1), json!("200"), json!(1_u64 << 32)] {
            let error = json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "limit": "members", "max": max });
            assert_eq!(read(error), limit(Some(JoinLimit::Members), None));
        }
        // Another error has its own meaning of `limit`.
        assert_eq!(
            read(json!({ "errcode": "USIR_SOMETHING_ELSE", "limit": "members", "max": 7 })),
            limit(None, None)
        );
        let community = JoinUndone {
            blocked: Some(Blocked::Community),
            ..JoinUndone::default()
        };
        assert_eq!(
            read(json!({ "errcode": "USIR_GOVERNANCE_COMMUNITY_BLOCKED", "limit": "members", "max": 7 })),
            Some(community)
        );
        // Without a code, or not an object, it says nothing.
        for error in [json!({ "limit": "members" }), json!({ "errcode": "" }), json!("full")] {
            assert_eq!(read(error), None);
        }
    }

    #[test]
    fn application_closed_reads_the_contract_examples() {
        let schema: Value = serde_json::from_str(include_str!(
            "../../../contracts/events/community/org.usir.community.application_closed.schema.json"
        ))
        .expect("the schema is JSON");
        let examples = schema["examples"].as_array().expect("examples");
        let refused = parse_application_closed(&examples[0]).expect("the first example");
        assert_eq!(
            refused,
            ApplicationClosed {
                server_name: "hs1.usir.test".into(),
                space_id: RoomId::new("!abcdefghijklmnop:hs1.usir.test"),
                outcome: ApplicationOutcome::Refused,
                event_id: EventId::new("$abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG"),
                ts: Timestamp::from_millis(1_797_465_600_000),
                reason: Some("名额已满".into()),
            }
        );
        let dissolved = parse_application_closed(&examples[1]).expect("the second example");
        assert_eq!(dissolved.outcome, ApplicationOutcome::Dissolved);
        assert_eq!(dissolved.reason, None);
    }

    #[test]
    fn application_closed_needs_every_required_field() {
        let full = json!({
            "v": 1,
            "community": { "server_name": "hs1.usir.test", "space_id": "!s:hs1.usir.test" },
            "outcome": "banned",
            "event_id": "$ban",
            "ts": 5,
        });
        assert_eq!(
            parse_application_closed(&full).map(|c| c.outcome),
            Some(ApplicationOutcome::Banned)
        );
        for field in ["v", "community", "outcome", "event_id", "ts"] {
            let mut content = full.clone();
            content.as_object_mut().expect("an object").remove(field);
            assert_eq!(parse_application_closed(&content), None, "without {field}");
        }
        let mut unknown = full.clone();
        unknown["outcome"] = json!("approved");
        assert_eq!(parse_application_closed(&unknown), None);
        let mut long = full;
        long["reason"] = json!("理".repeat(MAX_CLOSING_REASON + 20));
        let reason = parse_application_closed(&long)
            .and_then(|c| c.reason)
            .expect("a reason");
        assert_eq!(reason.chars().count(), MAX_CLOSING_REASON);
    }

    #[test]
    fn a_frozen_community_reads_the_contract_examples() {
        let examples = examples(include_str!(
            "../../../contracts/events/community/org.usir.community.frozen.schema.json"
        ));
        let read: Vec<_> = examples.iter().map(parse_frozen).collect();
        assert_eq!(read, [Some(Timestamp::from_millis(1_798_070_400_000)), None]);
        for nothing in [
            json!({}),
            json!({ "frozen": true, "dissolves_ts": 1 }),
            json!({ "v": 1, "frozen": true }),
            json!({ "v": 1, "frozen": "true", "dissolves_ts": 1 }),
            json!({ "v": 1, "frozen": false, "dissolves_ts": 1 }),
        ] {
            assert_eq!(parse_frozen(&nothing), None, "{nothing}");
        }
        let later = json!({ "v": 2, "frozen": true, "dissolves_ts": 1, "why": "spam" });
        assert_eq!(parse_frozen(&later), Some(Timestamp::from_millis(1)));
    }

    /// The examples of a schema of `contracts/events/`.
    fn examples(schema: &str) -> Vec<Value> {
        let schema: Value = serde_json::from_str(schema).expect("the schema is JSON");
        schema["examples"].as_array().expect("examples").clone()
    }

    #[test]
    fn a_report_reads_and_writes_the_contract_examples() {
        let examples = examples(include_str!(
            "../../../contracts/events/report/org.usir.report.schema.json"
        ));
        let [message, member] = &examples[..] else {
            panic!("{} examples", examples.len());
        };
        let community = CommunityRef {
            server_name: "hs1.usir.test".into(),
            space_id: RoomId::new("!Hq3G0XlWb2N8pT1vYcR5kE7aJ9sD4fZ6mL0nB2xC8wQ"),
        };
        let report = Report {
            report_id: "019b2a4e-8d2e-7b4c-a03f-6e5d4c3b2a1f".into(),
            community,
            message: Some(ReportedMessage {
                channel_key: "general".into(),
                event_id: EventId::new("$Ab3dEf6hIj9lMn2pQr5tUv8xYz1BcD4fGh7jKl0nOp3"),
            }),
            user_id: Some(UserId::new("@u2abcdefghijklmno:hs2.usir.test")),
            reason: ReportReason::Spam,
            comment: None,
            sent: Timestamp::from_millis(1_797_465_600_000),
        };
        assert_eq!(parse_report(message), Some(report.clone()));
        assert_eq!(report_content(&report), *message);
        let member_report = parse_report(member).expect("the second example");
        assert_eq!(member_report.message, None);
        assert_eq!(member_report.reason, ReportReason::Impersonation);
        assert!(member_report.comment.is_some());
        assert_eq!(report_content(&member_report), *member);
    }

    #[test]
    fn a_report_needs_what_it_is_about() {
        let full = json!({
            "v": 2, "report_id": "019b2a4e-8d2e-7b4c-a03f-6e5d4c3b2a1f",
            "community": { "server_name": "hs1.usir.test", "space_id": "!s" },
            "channel_key": "general", "target": { "event_id": "$spam", "user_id": "@eve:hs1.usir.test" },
            "reason": "spam", "comment": "", "sent_ts": 5, "later": true,
        });
        let read = parse_report(&full).expect("whole");
        assert_eq!(read.comment, None);
        for field in [
            "v",
            "report_id",
            "community",
            "channel_key",
            "target",
            "reason",
            "sent_ts",
        ] {
            let mut content = full.clone();
            content.as_object_mut().expect("an object").remove(field);
            assert_eq!(parse_report(&content), None, "without {field}");
        }
        let with = |field: &str, value: Value| {
            let mut content = full.clone();
            content[field] = value;
            parse_report(&content)
        };
        // A message whose sender nobody names, and a member: the channel is
        // one of a message.
        let message = with("target", json!({ "event_id": "$spam" })).expect("a message");
        assert_eq!((message.user_id, message.message.is_some()), (None, true));
        let member = with("target", json!({ "user_id": "@eve:hs1.usir.test" })).expect("a member");
        assert_eq!(member.message, None);
        assert_eq!(with("target", json!({})), None);
        assert_eq!(
            with("reason", json!("new_reason")).map(|r| r.reason),
            Some(ReportReason::Other)
        );

        let longest = "长".repeat(MAX_COMMENT);
        assert_eq!(
            with("comment", json!(longest)).and_then(|r| r.comment),
            Some(longest.clone())
        );
        assert_eq!(with("comment", json!(format!("{longest}长"))), None);
        for id in [
            "",
            "019B2A4E-8D2E-7B4C-A03F-6E5D4C3B2A1F",
            "019b2a4e-8d2e-7b4c-a03f-6e5d4c3b2a1",
            "019b2a4e-8d2e-7b4c-a03f-6e5d4c3b2a1f0",
            "019b2a4e/8d2e-7b4c-a03f-6e5d4c3b2a1f",
            "019b2a4e-8d2e-7b4c-a03f-6e5d4c3b2a1/",
        ] {
            assert_eq!(with("report_id", json!(id)), None, "{id}");
        }
    }

    /// The values of `ReportReason` in `contracts/http/client-governance.yaml`.
    #[test]
    fn every_reason_has_its_name() {
        let names = [
            "spam",
            "scam",
            "harassment",
            "hate",
            "violence",
            "sexual",
            "minors",
            "illegal",
            "impersonation",
            "other",
        ];
        let reasons = names.map(|name| serde_json::from_value::<ReportReason>(json!(name)).expect("a reason"));
        for (index, (name, reason)) in names.into_iter().zip(reasons).enumerate() {
            assert_eq!(json!(reason), json!(name));
            assert!(!reasons[..index].contains(&reason), "{name}");
        }
    }

    #[test]
    fn a_confirmation_reads_and_writes_the_contract_example() {
        let examples = examples(include_str!(
            "../../../contracts/events/report/org.usir.report.ack.schema.json"
        ));
        let id = "019b2a4e-8d2e-7b4c-a03f-6e5d4c3b2a1f";
        assert_eq!(examples, [report_ack_content(id)]);
        assert_eq!(parse_report_ack(&examples[0]).as_deref(), Some(id));
        for content in [
            json!({ "report_id": id }),
            json!({ "v": 1 }),
            json!({ "v": 1, "report_id": "x" }),
        ] {
            assert_eq!(parse_report_ack(&content), None);
        }
    }
}
