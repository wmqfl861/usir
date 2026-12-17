// SPDX-License-Identifier: AGPL-3.0-only

//! Approvals, invitations and the 24-hour fallback in encrypted communities.
//!
//! matrix-sdk hands over a channel's history keys only together with the
//! invitation to that channel, and the invitee accepts them only from the
//! inviter (verification 05). So in an encrypted community the approver's
//! app invites a new member to the space and then to every channel, the
//! announcements and group files first, then the chat channels in their
//! order. Invitations that were not all sent show up in the reconciler's
//! waiting list (`pending_invites`); the approver's app continues when it is
//! back online, and any admin's app may complete them. A chat channel still
//! waiting 24 hours after the member joined the space is joined by the
//! member's app on its own, without the history from before; announcements
//! and group files never fall back and wait for an admin.
//!
//! The member's app accepts on its own only invitations to rooms a space it
//! has joined lists as channels; any other invitation is left to the user.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::{RoomId, Timestamp};

use crate::events::{ChannelKind, ChannelSpec, PendingInvite, Status};

/// How long a chat channel waits for an admin's invitation before the new
/// member's app joins it on its own.
pub const CHAT_FALLBACK_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// A member's membership in one room, as the app knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Membership {
    /// Joined.
    Join,
    /// Invited.
    Invite,
    /// Asked to join.
    Knock,
    /// Left or removed.
    Leave,
    /// Banned.
    Ban,
}

/// A channel the space lists: its spec and its room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedChannel {
    /// The channel's key.
    pub key: String,
    /// Its kind.
    pub kind: ChannelKind,
    /// Its order.
    pub order: u32,
    /// Its room.
    pub room: RoomId,
}

/// The channels of the list that the reconciler has created, in the order
/// invitations go out: announcements and group files first, then the chat
/// channels in their order.
pub fn approval_order(channels: &[ChannelSpec], status: &Status) -> Vec<ListedChannel> {
    let mut listed: Vec<ListedChannel> = channels
        .iter()
        .filter_map(|spec| {
            Some(ListedChannel {
                key: spec.key.clone(),
                kind: spec.kind,
                order: spec.order,
                room: status.channels.get(&spec.key)?.clone(),
            })
        })
        .collect();
    listed.sort_by(|a, b| {
        (a.kind == ChannelKind::Chat, a.order, &a.key).cmp(&(b.kind == ChannelKind::Chat, b.order, &b.key))
    });
    listed
}

/// One invitation an admin's app is to send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedInvite {
    /// The channel.
    pub channel: ListedChannel,
    /// Hand over the channel's history keys with it. Not for chat channels
    /// while the owner has turned off history for new members.
    pub share_history: bool,
}

fn planned(channel: &ListedChannel, history_visible: bool) -> PlannedInvite {
    PlannedInvite {
        channel: channel.clone(),
        share_history: history_visible || channel.kind != ChannelKind::Chat,
    }
}

/// What an approver still has to send to a member whose memberships in the
/// channels are `memberships` (room to membership; absent means none): every
/// channel the member is neither in nor invited to, in approval order.
/// Channels the member left on their own or is banned from are skipped.
pub fn invites_to_send(
    order: &[ListedChannel],
    memberships: &BTreeMap<RoomId, Membership>,
    history_visible: bool,
) -> Vec<PlannedInvite> {
    order
        .iter()
        .filter(|c| matches!(memberships.get(&c.room), None | Some(Membership::Knock)))
        .map(|c| planned(c, history_visible))
        .collect()
}

/// The invitations of one entry of the reconciler's waiting list, in
/// approval order. Keys the space no longer lists are dropped.
pub fn invites_for_waiting(
    order: &[ListedChannel],
    waiting: &PendingInvite,
    history_visible: bool,
) -> Vec<PlannedInvite> {
    order
        .iter()
        .filter(|c| waiting.channels.iter().any(|k| k == &c.key))
        .map(|c| planned(c, history_visible))
        .collect()
}

/// What the member's app does with an invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InviteDecision {
    /// Accept it on its own.
    Accept,
    /// Show it to the user.
    Ask,
}

/// An invitation to `room`: accepted on its own only when one of the spaces
/// the member has joined lists it as a channel (`joined_spaces`: their
/// statuses). A forged channel invitation, even one carrying an
/// `org.usir.channel` marker, is left to the user.
pub fn channel_invite_decision<'a>(
    room: &RoomId,
    joined_spaces: impl IntoIterator<Item = &'a Status>,
) -> InviteDecision {
    if joined_spaces
        .into_iter()
        .any(|status| status.channel_key(room).is_some())
    {
        InviteDecision::Accept
    } else {
        InviteDecision::Ask
    }
}

/// An invitation to a space: accepted on its own when the member applied to
/// it (knocked), since that is the approval they asked for.
pub fn space_invite_decision(knocked: bool) -> InviteDecision {
    if knocked {
        InviteDecision::Accept
    } else {
        InviteDecision::Ask
    }
}

/// What a channel the member is waiting for shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waiting {
    /// A chat channel: an admin's app hands over the history; at
    /// `fallback_at` the member's app joins on its own instead, without it.
    Chat {
        /// When the member's app joins without the history.
        fallback_at: Timestamp,
    },
    /// Announcements or group files: waits for an admin's app, however
    /// long it takes.
    ForAdmin,
}

/// What a channel the member waits for shows, given when the member joined
/// the space.
pub fn waiting(kind: ChannelKind, joined_space_at: Timestamp) -> Waiting {
    match kind {
        ChannelKind::Chat => Waiting::Chat {
            fallback_at: joined_space_at.saturating_add(CHAT_FALLBACK_AFTER),
        },
        ChannelKind::Announcement | ChannelKind::Files => Waiting::ForAdmin,
    }
}

/// The chat channels the member's app joins on its own now: of the channels
/// it waits for (`waiting_keys`), those that are chat channels and have
/// waited 24 hours since the member joined the space.
pub fn fallback_due<'a>(
    now: Timestamp,
    joined_space_at: Timestamp,
    order: &'a [ListedChannel],
    waiting_keys: &[String],
) -> Vec<&'a ListedChannel> {
    if now < joined_space_at.saturating_add(CHAT_FALLBACK_AFTER) {
        return Vec::new();
    }
    order
        .iter()
        .filter(|c| c.kind == ChannelKind::Chat && waiting_keys.iter().any(|k| k == &c.key))
        .collect()
}

/// When the member's app should look at the fallback again: the moment the
/// waiting chat channels become due, if that is still ahead.
pub fn next_fallback_check(
    now: Timestamp,
    joined_space_at: Timestamp,
    order: &[ListedChannel],
    waiting_keys: &[String],
) -> Option<Timestamp> {
    let due = joined_space_at.saturating_add(CHAT_FALLBACK_AFTER);
    let any_chat = order
        .iter()
        .any(|c| c.kind == ChannelKind::Chat && waiting_keys.iter().any(|k| k == &c.key));
    (any_chat && now < due).then_some(due)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::events::{parse_channels, parse_status};

    fn community() -> (Vec<ChannelSpec>, Status) {
        let channels = parse_channels(&json!({ "v": 1, "channels": [
            { "key": "general", "name": "综合", "kind": "chat", "order": 0 },
            { "key": "announcements", "name": "群公告", "kind": "announcement", "order": 1 },
            { "key": "files", "name": "群文件", "kind": "files", "order": 2 },
            { "key": "c01", "name": "频道1", "kind": "chat", "order": 4 },
            { "key": "c00", "name": "频道0", "kind": "chat", "order": 3 },
            { "key": "new", "name": "还没建", "kind": "chat", "order": 5 },
        ]}))
        .unwrap();
        let status = parse_status(&json!({
            "v": 1, "processed_event_id": "$p", "rejected": [],
            "channels": { "general": "!g", "announcements": "!a", "files": "!f", "c00": "!c0", "c01": "!c1" },
        }))
        .unwrap();
        (channels, status)
    }

    fn keys(invites: &[PlannedInvite]) -> Vec<&str> {
        invites.iter().map(|i| i.channel.key.as_str()).collect()
    }

    #[test]
    fn announcements_and_files_come_first() {
        let (channels, status) = community();
        let order = approval_order(&channels, &status);
        let keys: Vec<_> = order.iter().map(|c| c.key.as_str()).collect();
        // The channel the reconciler has not created yet is left out.
        assert_eq!(keys, ["announcements", "files", "general", "c00", "c01"]);
    }

    #[test]
    fn only_missing_invitations_are_sent() {
        let (channels, status) = community();
        let order = approval_order(&channels, &status);
        let mut memberships = BTreeMap::new();
        memberships.insert(RoomId::new("!a"), Membership::Join);
        memberships.insert(RoomId::new("!g"), Membership::Invite);
        memberships.insert(RoomId::new("!c0"), Membership::Leave);
        let plan = invites_to_send(&order, &memberships, true);
        assert_eq!(keys(&plan), ["files", "c01"]);
        assert!(plan.iter().all(|i| i.share_history));
    }

    #[test]
    fn no_chat_history_while_history_is_off() {
        let (channels, status) = community();
        let order = approval_order(&channels, &status);
        let plan = invites_to_send(&order, &BTreeMap::new(), false);
        let shared: Vec<_> = plan
            .iter()
            .filter(|i| i.share_history)
            .map(|i| i.channel.key.as_str())
            .collect();
        assert_eq!(shared, ["announcements", "files"]);
    }

    #[test]
    fn the_waiting_list_names_what_to_complete() {
        let (channels, status) = community();
        let order = approval_order(&channels, &status);
        let waiting = PendingInvite {
            user_id: usir_types::UserId::new("@q:hs2.usir.test"),
            since: Timestamp::from_millis(0),
            channels: vec!["c01".into(), "files".into(), "gone".into()],
        };
        assert_eq!(keys(&invites_for_waiting(&order, &waiting, true)), ["files", "c01"]);
    }

    #[test]
    fn only_listed_rooms_are_accepted_on_their_own() {
        let (_, status) = community();
        assert_eq!(
            channel_invite_decision(&RoomId::new("!c1"), [&status]),
            InviteDecision::Accept
        );
        assert_eq!(
            channel_invite_decision(&RoomId::new("!forged"), [&status]),
            InviteDecision::Ask
        );
        assert_eq!(channel_invite_decision(&RoomId::new("!c1"), []), InviteDecision::Ask);
        assert_eq!(space_invite_decision(true), InviteDecision::Accept);
        assert_eq!(space_invite_decision(false), InviteDecision::Ask);
    }

    #[test]
    fn chat_channels_fall_back_after_24_hours() {
        let (channels, status) = community();
        let order = approval_order(&channels, &status);
        let joined = Timestamp::from_millis(1_000_000);
        let waiting_keys: Vec<String> = ["announcements", "general", "c01"].map(String::from).to_vec();
        let just_before = joined.saturating_add(CHAT_FALLBACK_AFTER - Duration::from_millis(1));
        assert!(fallback_due(just_before, joined, &order, &waiting_keys).is_empty());
        assert_eq!(
            next_fallback_check(just_before, joined, &order, &waiting_keys),
            Some(joined.saturating_add(CHAT_FALLBACK_AFTER))
        );
        let due = joined.saturating_add(CHAT_FALLBACK_AFTER);
        let joins: Vec<_> = fallback_due(due, joined, &order, &waiting_keys)
            .iter()
            .map(|c| c.key.as_str())
            .collect();
        // Never the announcements.
        assert_eq!(joins, ["general", "c01"]);
        assert_eq!(next_fallback_check(due, joined, &order, &waiting_keys), None);
        let only_announcements = vec!["announcements".to_owned()];
        assert_eq!(
            next_fallback_check(just_before, joined, &order, &only_announcements),
            None
        );
        assert_eq!(waiting(ChannelKind::Files, joined), Waiting::ForAdmin);
        assert_eq!(waiting(ChannelKind::Chat, joined), Waiting::Chat { fallback_at: due });
    }
}
