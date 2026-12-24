// SPDX-License-Identifier: AGPL-3.0-only

//! The account's own server can lose a community. One that goes back to a
//! backup knows nothing of the rooms that the account came into after that,
//! while everybody else still has it in there. It refuses what the account
//! does in them, and no sync says a word about it.
//!
//! As soon as somebody else writes in such a room, the server finds out by
//! itself and brings its users back (`usir_synapse/common/lost_rooms.py`).
//! Until then only the app knows whom to ask: it joins once more by way of
//! the community's server, which lets in whom it has for a member, whatever
//! its rule for others is. It does so
//!
//! - once the server's list of the account's rooms has one no more
//!   ([`SyncItem::Gone`]). That is all a phone hears that was off while a
//!   community was dissolved, too, so it asks about the community first;
//! - when the server refuses something that the account does there
//!   ([`Engine::come_back`]).
//!
//! Until the community's server has answered, everything shows as before.

use super::*;
use crate::view::Ended;

/// Whether the server refused something for good. What it answers about a
/// room that it does not know is not the same for every request. That its
/// operator has suspended the account says nothing about the room.
pub(super) fn is_refusal(error: &UsirError) -> bool {
    let kinds = [ErrorKind::Forbidden, ErrorKind::NotFound, ErrorKind::InvalidInput];
    kinds.contains(&error.kind) && !error.is_suspended()
}

/// How the account's server has a room that the account is in for this
/// device.
enum Standing {
    /// As this device does, or it says otherwise soon.
    Known,
    /// Not at all.
    Lost,
    /// The account has just come back.
    Back,
}

impl Followed {
    /// When to come back into what the account's server has lost.
    pub(super) fn come_back_at(&self, me: &UserId) -> Option<Timestamp> {
        let again_at = self.asked.again_at.unwrap_or(Timestamp::UNIX_EPOCH);
        (!self.still_lost(me).is_empty()).then_some(again_at)
    }

    /// The rooms that the account's server has lost and the account is in for
    /// this device: the space ahead of the channels, which it lets in to.
    pub(super) fn still_lost(&self, me: &UserId) -> Vec<RoomId> {
        let lost = self.lost.iter().filter(|room| self.is_in(room, me));
        let mut lost: Vec<RoomId> = lost.cloned().collect();
        lost.sort_by_key(|room| *room != self.community.space_id);
        lost
    }

    /// Whether the account is in `room`, the space or a channel, as far as
    /// this device knows.
    fn is_in(&self, room: &RoomId, me: &UserId) -> bool {
        let joined = |membership| membership == Some(Membership::Join);
        let in_channel = || {
            let state = self.channels.get(room).filter(|_| self.space.lists(room));
            joined(state.and_then(|state| state.membership))
        };
        let in_space = joined(self.space.membership_of(me)) && self.space.dissolved.is_none();
        in_space && (*room == self.community.space_id || in_channel())
    }
}

impl Engine {
    /// The account's server has `room` no more, the space of a community or a
    /// channel, and nobody said that the account got out of it. If it was in
    /// there as far as this device knew, [`Self::bring_back`] sees to it.
    pub(super) async fn on_gone(&self, room: &RoomId) -> Result<Vec<Update>> {
        let (space, was_in) = {
            let mut inner = self.lock();
            inner.joined_at.remove(room);
            let mut followed = inner.followed.iter_mut();
            let of = followed.find(|(space, f)| *space == room || f.is_in(room, &self.me));
            let Some((space, f)) = of else {
                return Ok(Vec::new());
            };
            let was_in = f.is_in(room, &self.me);
            if was_in {
                f.lost.insert(room.clone());
                f.asked = Asked::default();
            } else {
                f.space.gone(&self.me);
                f.left = false;
            }
            (space.clone(), was_in)
        };
        self.persist(&space).await?;
        Ok(if was_in {
            Vec::new()
        } else {
            vec![Update::Changed(space)]
        })
    }

    /// Comes back into what the account's server has lost of a community by
    /// its own word, of one at a call. The community's server may take its
    /// time, and nothing else waits for it.
    pub(super) async fn bring_back(&self, now: Timestamp) -> Result<()> {
        let community = {
            let inner = self.lock();
            let due = |f: &&Followed| f.come_back_at(&self.me).is_some_and(|at| at <= now);
            inner.followed.values().find(due).map(|f| f.community.clone())
        };
        let Some(community) = community else {
            return Ok(());
        };
        match self.join_lost(&community).await {
            Err(e) if !e.is_login_over() => {
                if let Some(f) = self.lock().followed.get_mut(&community.space_id) {
                    f.asked.put_off(self.clock.now());
                }
                Ok(())
            }
            done => done,
        }
    }

    /// Joins what the account's server has lost of `community` once more. If
    /// the community is over, it shows so instead.
    async fn join_lost(&self, community: &CommunityRef) -> Result<()> {
        let space = &community.space_id;
        if self.has_lost(space) {
            // Whoever joins a room that is gone everywhere hears the same as
            // when no server answers.
            let became = self.what_became_of(community).await?;
            if became != Some(Ended::Left) {
                let mut inner = self.lock();
                let followed = inner.followed.get_mut(space);
                // The sync may have known better meanwhile.
                if let Some(f) = followed.filter(|f| f.still_lost(&self.me).contains(space)) {
                    f.space.gone(&self.me);
                    f.space.explain(&self.me, became);
                    inner.unsaved.insert(space.clone());
                }
                return Ok(());
            }
        }
        let lost = self.lock().followed.get(space).map(|f| f.still_lost(&self.me));
        let mut unanswered = Ok(());
        for room in lost.into_iter().flatten() {
            // What the user does there goes in between.
            let _turn = self.comebacks.lock().await;
            if !self.has_lost(&room) {
                continue;
            }
            match self.join_again(community, &room).await {
                Ok(_) => {}
                // A channel that the community has given up meanwhile sounds
                // like that, too. The others wait for none.
                Err(e) if e.kind == ErrorKind::Unavailable && room != *space => unanswered = Err(e),
                Err(e) => return Err(e),
            }
        }
        unanswered
    }

    /// Brings the account back into `room`, the space or a channel of a
    /// community, if its server has lost it, and into the space ahead of a
    /// channel. Whether it is in `room` again: then what the server refused
    /// there can go. To be called once for each message or change that the
    /// server refused for good.
    ///
    /// Does nothing where the server knows how the account came into `room`,
    /// which it also says to somebody who was removed or banned since. If the
    /// community does not have the account for a member any more, it shows as
    /// ended from then on. An open one takes everybody in, though, also who
    /// was removed while the server did not know them.
    pub async fn come_back(&self, room: &RoomId) -> Result<bool> {
        let community = {
            let inner = self.lock();
            let space = inner.channel_of.get(room).unwrap_or(room);
            let followed = inner.followed.get(space);
            let followed = followed.filter(|f| f.is_in(space, &self.me));
            followed.map(|f| f.community.clone())
        };
        let Some(community) = community else {
            return Ok(false);
        };
        let mut is_back = false;
        let channel = (*room != community.space_id).then_some(room);
        for room in std::iter::once(&community.space_id).chain(channel) {
            // Whoever comes second finds the account back.
            let _turn = self.comebacks.lock().await;
            is_back = match self.standing(room).await? {
                Standing::Known => false,
                Standing::Back => true,
                Standing::Lost => {
                    let join = || self.join_again(&community, room);
                    let (is_back, _) = with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, join).await?;
                    if !is_back {
                        return Ok(false);
                    }
                    true
                }
            };
        }
        Ok(is_back)
    }

    /// Does `step`, which asks the account's server for something in `room`,
    /// and once more after the account came back to a room that the server
    /// had lost. If somebody else had written there meanwhile, it would not
    /// be lost any more: what `step` goes by still holds.
    pub(super) async fn in_room<T, F, Fut>(&self, room: &RoomId, step: F) -> Result<T>
    where
        F: Fn() -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        // The device lets nothing go to a room that it takes for left.
        let mut is_back = self.has_lost(room) && self.come_back(room).await?;
        loop {
            match step().await {
                Err(e) if !is_back && is_refusal(&e) && self.come_back(room).await? => is_back = true,
                done => return done,
            }
        }
    }

    /// Whether the account's server has lost `room` by its own word.
    fn has_lost(&self, room: &RoomId) -> bool {
        let inner = self.lock();
        inner.followed.values().any(|f| f.still_lost(&self.me).contains(room))
    }

    /// How the account's server has `room`, where the account is.
    async fn standing(&self, room: &RoomId) -> Result<Standing> {
        // Without it the account has just come there.
        let Some(own) = self.own_event(room).await? else {
            return Ok(Standing::Known);
        };
        // The next sync brings the event of the new join.
        if self.lock().back_from.get(room) == Some(&own) {
            return Ok(Standing::Back);
        }
        match self.matrix.event(room, &own).await {
            Ok(_) => Ok(Standing::Known),
            Err(e) if e.kind == ErrorKind::NotFound => Ok(Standing::Lost),
            Err(e) => Err(e),
        }
    }

    /// The event of the account's own membership in `room` that this device
    /// has.
    async fn own_event(&self, room: &RoomId) -> Result<Option<EventId>> {
        let members = at_hand(self.matrix.state_events(room, "m.room.member").await)?;
        let mut members = members.into_iter().flatten();
        let own = members.find(|event| event.state_key.as_deref() == Some(self.me.as_str()));
        Ok(own.map(|own| own.event_id))
    }

    /// Joins `room` of `community` once more, which the account's server has
    /// lost. Whether the account is in there again; if the community does not
    /// have it for a member any more, it shows as out of it.
    async fn join_again(&self, community: &CommunityRef, room: &RoomId) -> Result<bool> {
        let space = &community.space_id;
        let own = self.own_event(room).await?;
        if room == space {
            // Before anything asks for it.
            self.keep_nickname(space).await?;
        }
        let via = [community.server_name.clone()];
        let is_back = match self.matrix.join_via(room, &via).await {
            Ok(()) => true,
            Err(e) if is_refusal(&e) => false,
            Err(e) => return Err(e),
        };
        let now = self.clock.now();
        let mut inner = self.lock();
        inner.unsaved.insert(space.clone());
        inner
            .back_from
            .extend(own.filter(|_| is_back).map(|own| (room.clone(), own)));
        let Some(f) = inner.followed.get_mut(space) else {
            return Ok(is_back);
        };
        f.asked = Asked::default();
        f.lost.remove(room);
        if is_back {
            f.show_after_join(room, now);
            return Ok(true);
        }
        if room == space {
            f.space.gone(&self.me);
        } else {
            drop(inner);
            self.set_channel_membership(space, room, Membership::Leave, None, None);
        }
        Ok(false)
    }

    /// A sync brought the account's own membership in `room`: its server has
    /// it, or has it again.
    pub(super) fn found(&self, room: &RoomId) {
        for f in self.lock().followed.values_mut() {
            f.lost.remove(room);
        }
    }
}
