// SPDX-License-Identifier: AGPL-3.0-only

//! The keys of other accounts. What the syncs say of their devices
//! ([`SyncItem::PeerDevices`]): only of the peers of direct chats, and only
//! while they are in a room with the account. And when a server cannot say
//! anything, because theirs does not answer it
//! ([`FakeMatrix::set_server_answers`]).
//!
//! [`FakeMatrix::set_server_answers`]: super::FakeMatrix::set_server_answers

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem;

use usir_types::matrix::{DeviceInfo, KeyRule, Membership, SyncItem, codes};
use usir_types::{DeviceId, ErrorKind, Result, RoomId, UserId, UsirError};

use super::{Room, Server};

/// The peers of the direct chats of a device, each with the devices of theirs
/// that it knows.
#[derive(Default)]
pub(super) struct Peers(BTreeMap<UserId, Vec<DeviceInfo>>);

/// Whose devices changed since a client started, as the real one notes it.
#[derive(Default)]
pub(super) struct Changed {
    /// The peers of whom the next sync tells.
    peers: BTreeSet<UserId>,
    /// Whoever no rule has named so far.
    others: BTreeSet<UserId>,
}

impl Changed {
    /// The devices of `users` changed, while the device keeps to `rules`.
    pub(super) fn note(&mut self, users: impl Iterator<Item = UserId>, rules: &HashMap<RoomId, KeyRule>) {
        let is_peer = |user: &UserId| {
            let mut rules = rules.values();
            rules.any(|rule| matches!(rule, KeyRule::Direct { peer, .. } if peer == user))
        };
        let (peers, others): (Vec<_>, Vec<_>) = users.partition(is_peer);
        self.peers.extend(peers);
        self.others.extend(others);
    }

    /// A rule names `peer` from now on.
    pub(super) fn is_named(&mut self, peer: &UserId) {
        if let Some(peer) = self.others.take(peer) {
            self.peers.insert(peer);
        }
    }

    /// Whether the next sync has something to tell.
    pub(super) fn is_news(&self) -> bool {
        !self.peers.is_empty()
    }

    /// What a sync says of that.
    pub(super) fn tell(&mut self) -> impl Iterator<Item = SyncItem> {
        let peers = mem::take(&mut self.peers).into_iter();
        peers.map(|user_id| SyncItem::PeerDevices { user_id })
    }
}

impl Server {
    /// The devices of `user` as other accounts see them.
    pub(super) fn shown_devices(&self, user: &UserId) -> Vec<DeviceInfo> {
        let devices = self.accounts.get(user).into_iter().flat_map(|account| &account.devices);
        let shown = devices.filter(|(_, device)| !device.hidden);
        let info = |(device_id, device): (&DeviceId, &super::Device)| DeviceInfo {
            user_id: user.clone(),
            device_id: device_id.clone(),
            key: Some(device.key()),
            display_name: device.name.clone(),
            signed_by: self.signed_by(user, device_id).cloned(),
        };
        shown.map(info).collect()
    }

    /// `me` has a direct chat with `peer`, whose devices it knows by now.
    pub(super) fn has_peer(&mut self, me: &(UserId, DeviceId), peer: &UserId) {
        let devices = self.shown_devices(peer);
        if let Some(device) = self.device_mut(me) {
            device.peers.0.entry(peer.clone()).or_insert(devices);
        }
    }

    /// The peers of `me` that a sync would tell of, with the devices that they
    /// have now.
    fn changed_peers(&self, me: &(UserId, DeviceId)) -> Vec<(UserId, Vec<DeviceInfo>)> {
        let account = self.accounts.get(&me.0);
        let known = account.and_then(|account| account.devices.get(&me.1));
        let known = known.into_iter().flat_map(|device| &device.peers.0);
        let now = known.map(|(peer, devices)| (peer, devices, self.shown_devices(peer)));
        now.filter(|(peer, before, now)| *before != now && self.are_together(&me.0, peer))
            .map(|(peer, _, now)| (peer.clone(), now))
            .collect()
    }

    /// Whether the next sync of `me` has something to tell of its peers.
    pub(super) fn has_other_peers(&self, me: &(UserId, DeviceId)) -> bool {
        !self.changed_peers(me).is_empty()
    }

    /// Those whose devices have changed since the last sync of `me`, which
    /// knows the new ones from now on.
    pub(super) fn take_changed_peers(&mut self, me: &(UserId, DeviceId)) -> impl Iterator<Item = UserId> {
        let changed = self.changed_peers(me);
        if let Some(device) = self.device_mut(me) {
            device.peers.0.extend(changed.iter().cloned());
        }
        changed.into_iter().map(|(peer, _)| peer)
    }

    /// Fails when this server has nothing of `user` and theirs does not answer
    /// it: also any whose name ends with `.invalid`, which none can have. A
    /// server keeps the keys of whoever is in a room with one of its own
    /// accounts.
    pub(super) fn has_answer_of(&self, user: &UserId) -> Result<()> {
        let is_nowhere = |user: &UserId| user.server_name().is_some_and(|name| name.ends_with(".invalid"));
        let is_out_of_reach = |user: &UserId| self.unanswered.contains(user) || is_nowhere(user);
        let mut own = self.accounts.keys().filter(|account| !is_out_of_reach(account));
        if !is_out_of_reach(user) || own.any(|account| self.are_together(account, user)) {
            return Ok(());
        }
        Err(UsirError::new(
            ErrorKind::Unavailable,
            codes::OTHER_SERVER_UNREACHABLE,
            "the server of an account does not answer",
        ))
    }

    /// The same for a device of `me`, which also keeps the keys of those who
    /// are in an encrypted room with it, or whom somebody has invited there.
    pub(super) fn has_keys_of(&self, me: &UserId, user: &UserId) -> Result<()> {
        let follows = |(id, room): (&RoomId, &Room)| {
            room.encrypted && self.has_membership(id, me, Membership::Join) && self.is_active(id, user)
        };
        match self.rooms.iter().any(follows) {
            true => Ok(()),
            false => self.has_answer_of(user),
        }
    }

    /// Whether both accounts are in a room together.
    fn are_together(&self, one: &UserId, other: &UserId) -> bool {
        let is_in = |room: &Room, user| room.members.get(user) == Some(&Membership::Join);
        let mut rooms = self.rooms.values();
        rooms.any(|room| is_in(room, one) && is_in(room, other))
    }
}
