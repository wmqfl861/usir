// SPDX-License-Identifier: AGPL-3.0-only

//! The communities the account is not in, but was invited to or applied to:
//! on this device or on another one.
//!
//! A space shows itself only to those who are in it. What a device knows of
//! such a community came along with the invitation or the application: a few
//! of the space's state events, without their IDs and times, and signed by
//! nobody (Matrix calls it stripped state). The servers that passed it on
//! may have made it up: the community's, the inviter's and the account's
//! own. So it is only to show ([`SpaceState::show`]). The engine does nothing
//! on its word and reads the space itself once the account is in, also to
//! learn which server the community is on.
//!
//! An invitation that ends, whoever ended it, leaves nothing behind of a
//! community that this device knows only by it. Anybody could otherwise put
//! something on the user's list for good. One from an account that the user
//! blocked does not show at all.
//!
//! What this device has of a community that the account was in stays when the
//! account is out of it, until the user has it deleted
//! ([`Engine::forget_community`]).

use super::people::PERSON_PREFIX;
use super::reports::{RECEIVED_PREFIX, SENT_PREFIX};
use super::*;

impl Engine {
    /// The account was invited to `room`. The invitation it applied for is
    /// accepted, and so is one to a channel of a community it is in. Any
    /// other is left to the user: a community then shows it, unless the user
    /// blocked who sent it.
    pub(super) async fn on_invited(&self, room: &RoomId, inviter: Option<&UserId>) -> Result<Vec<Update>> {
        if self.ended_here(room) {
            return Ok(Vec::new());
        }
        enum Target {
            /// The space the member applied to: the approval.
            AppliedSpace,
            /// A room that these followed spaces list as a channel. It is
            /// one of one of them at most.
            Channel(Vec<RoomId>),
            Other,
        }
        let mut updates = Vec::new();
        let (before, target) = {
            let mut inner = self.lock();
            let before = inner.invitations.insert(room.clone(), inviter.cloned());
            let listed = inner.followed.iter().filter(|(_, f)| f.space.lists(room));
            let listed: Vec<RoomId> = listed.map(|(space, _)| space.clone()).collect();
            // An invitation to a channel means the account is not in it. A
            // membership this device took to be a join is forgotten, so it
            // joins the channel afresh (joining one it is already in does no
            // harm); one already shown as invited is left for the accept that
            // follows to take.
            for space in &listed {
                let state = inner.followed.get_mut(space).and_then(|f| f.channels.get_mut(room));
                if let Some(state) = state.filter(|s| s.membership.is_some_and(|m| m != Membership::Invite)) {
                    *state = UNKNOWN_CHANNEL;
                    updates.push(Update::Changed(space.clone()));
                }
            }
            let target = match inner.followed.get(room) {
                Some(f) => {
                    let knocked = f.space.membership_of(&self.me) == Some(Membership::Knock);
                    match invites::space_invite_decision(knocked) {
                        InviteDecision::Accept => Target::AppliedSpace,
                        InviteDecision::Ask => Target::Other,
                    }
                }
                None if listed.is_empty() => Target::Other,
                None => Target::Channel(listed),
            };
            (before, target)
        };
        match target {
            Target::AppliedSpace => self.accept_space(room).await,
            Target::Channel(of) => {
                for space in of {
                    self.persist(&space).await?;
                    updates.extend(self.follow_up(&space).await?);
                }
                Ok(updates)
            }
            Target::Other if self.unwanted(inviter).await => {
                let mut inner = self.lock();
                match before {
                    // Somebody else invited the account before: that shows.
                    Some(before) => inner.invitations.insert(room.clone(), before),
                    None => inner.invitations.remove(room),
                };
                Ok(Vec::new())
            }
            Target::Other => self.waits(room, Membership::Invite, inviter).await,
        }
    }

    /// Whether the user blocked who sent an invitation. If that cannot be
    /// told, the invitation shows.
    async fn unwanted(&self, inviter: Option<&UserId>) -> bool {
        match inviter {
            Some(inviter) => self.contacts.blocked(inviter).await.unwrap_or(false),
            None => false,
        }
    }

    /// The account applied to `space`, on this device or on another one.
    /// Every application comes with a sync, after the end of the one before,
    /// so whatever this device had of the membership is older.
    ///
    /// Only one that was turned down in a community on another server may
    /// come again, to a new phone: as long as the account's own server does
    /// not know of the end ([`Closed::known_here`]), what the community's
    /// server said stays.
    pub(super) async fn on_knocked(&self, space: &RoomId) -> Result<Vec<Update>> {
        if self.ended_here(space) {
            return Ok(Vec::new());
        }
        let turned_down = {
            let inner = self.lock();
            let followed = inner.followed.get(space).filter(|f| f.remote(&self.me));
            let told = followed.and_then(|f| Self::ended_as_told(f, &self.me));
            told.is_some_and(|closed| !closed.known_here)
        };
        if turned_down {
            return Ok(Vec::new());
        }
        self.waits(space, Membership::Knock, None).await
    }

    /// Takes back an application that was turned down, for the account's
    /// own server: with nobody in the space, that server does not hear how
    /// it ended, and tells every phone that logs in later that it still
    /// waits. If this fails, it goes on doing so.
    pub(super) async fn take_back(&self, space: &RoomId) -> Result<()> {
        if self.matrix.leave(space).await.is_err() {
            return Ok(());
        }
        self.has_left(space);
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.left = true;
            if let Some(closed) = &mut f.closed {
                closed.known_here = true;
            }
        }
        self.persist(space).await
    }

    /// Takes in that the account's own server knows of the end of an
    /// application that the community's server told of, if `entry`, an event
    /// of the account's own membership, says so. Whether that is all it
    /// says: the application was taken back there ([`Self::take_back`]), on
    /// this device or on another one, and what the community's server said
    /// stays.
    pub(super) fn only_taken_back(&self, space: &RoomId, entry: &StateEntry) -> bool {
        let over = matches!(membership(&entry.content), Some(Membership::Leave | Membership::Ban));
        let mut inner = self.lock();
        let Some(f) = inner.followed.get_mut(space).filter(|_| over) else {
            return false;
        };
        if Self::ended_as_told(f, &self.me).is_none() {
            return false;
        }
        if let Some(closed) = &mut f.closed {
            closed.known_here = true;
        }
        entry.sender == self.me
    }

    /// The account has just left `space` on this device, or has ended what it
    /// waited for there.
    pub(super) fn has_left(&self, space: &RoomId) {
        let now = self.matrix.position();
        self.lock().left_at.insert(space.clone(), now);
    }

    /// Whether the invitation or the application to `space` that the engine
    /// gets to now is from before the account left on this device: no sync has
    /// brought anything since. It is not enough to wait for the sync that says
    /// so. The first one of a device leaves out what the account left itself,
    /// and it comes again after a restart before the device had stored it.
    fn ended_here(&self, space: &RoomId) -> bool {
        self.lock().left_at.get(space) == Some(&self.matrix.position())
    }

    /// The account waits outside `space`, `by` whose doing: shows it so.
    /// Starts to follow the space if it is a community's.
    async fn waits(&self, space: &RoomId, membership: Membership, by: Option<&UserId>) -> Result<Vec<Update>> {
        let read = {
            let inner = self.lock();
            let followed = inner.followed.get(space);
            followed.is_some_and(|f| f.space.service.is_some())
        };
        // Of a community that this device read before, it knows more.
        let came_along = if read {
            None
        } else {
            self.came_along(space, membership).await?
        };
        let sender_name = match by {
            Some(by) => self.name_along(space, by).await,
            None => None,
        };
        {
            let mut inner = self.lock();
            if membership == Membership::Knock {
                inner.invitations.remove(space);
            }
            if let Some((server_name, creator, state)) = came_along {
                let space_id = space.clone();
                let community = CommunityRef { server_name, space_id };
                let new = || Followed::new(community);
                let f = inner.followed.entry(space.clone()).or_insert_with(new);
                f.space.show(creator, state);
            }
            let Some(f) = inner.followed.get_mut(space) else {
                return Ok(Vec::new());
            };
            f.waits = true;
            let same = f.space.members.get(&self.me).is_some_and(|own| {
                // Another admin may invite the account once more.
                own.membership == membership && by.is_none_or(|by| own.sender == *by)
            });
            if !same {
                // If this device left before, the event of that is older.
                f.left = false;
                f.space.apply(&StateEntry {
                    event_type: "m.room.member".to_owned(),
                    state_key: self.me.to_string(),
                    sender: by.unwrap_or(&self.me).clone(),
                    event_id: None,
                    ts: None,
                    content: json!({ "membership": membership }),
                    replaced: None,
                });
            }
            if let Some(own) = f.space.members.get_mut(&self.me).filter(|_| by.is_some()) {
                own.sender_name = sender_name;
            }
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// The name of `user`, who invites the account to `space`: its member
    /// event comes along with the invitation.
    async fn name_along(&self, space: &RoomId, user: &UserId) -> Option<String> {
        let member = self.matrix.state(space, "m.room.member", user.as_str()).await.ok()??;
        let name = member.get("displayname")?.as_str()?.trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// What came with the invitation to `room` or the application to it, if
    /// that is a community's space: the community's server, the account there
    /// that created the space, and what the community shows.
    ///
    /// An invitation gives no picture: anybody can send one, and the server
    /// that has the picture would learn that somebody looks at it. Who
    /// applied saw it before.
    async fn came_along(
        &self,
        room: &RoomId,
        membership: Membership,
    ) -> Result<Option<(String, UserId, Vec<StateEntry>)>> {
        if at_hand(self.is_space(room).await)? != Some(true) {
            return Ok(None);
        }
        let creator = self.matrix.room_creator(room).await?;
        let Some((creator, server_name)) = creator.and_then(|creator| {
            let server_name = creator.server_name()?.to_owned();
            Some((creator, server_name))
        }) else {
            return Ok(None);
        };
        let mut shown = vec![events::SETTINGS, "m.room.name", "m.room.topic"];
        if membership == Membership::Knock {
            shown.push("m.room.avatar");
        }
        let state = at_hand(self.state_here(room, &creator, &shown).await)?;
        Ok(state.map(|state| (server_name, creator, state)))
    }

    /// What this device has of the state of `room` of these types since the
    /// last sync. Who sent it when it cannot tell: that counts as `creator`.
    pub(super) async fn state_here(
        &self,
        room: &RoomId,
        creator: &UserId,
        event_types: &[&str],
    ) -> Result<Vec<StateEntry>> {
        let mut state = Vec::new();
        for event_type in event_types {
            if let Some(content) = self.matrix.state(room, event_type, "").await? {
                state.push(StateEntry {
                    event_type: (*event_type).to_owned(),
                    state_key: String::new(),
                    sender: creator.clone(),
                    event_id: None,
                    ts: None,
                    content,
                    replaced: None,
                });
            }
        }
        Ok(state)
    }

    /// Whether `room` is a community's space by what this device has of its
    /// state: it has the settings of one and is no direct chat.
    pub(super) async fn is_space(&self, room: &RoomId) -> Result<bool> {
        let settings = self.matrix.state(room, events::SETTINGS, "").await?;
        if settings.as_ref().and_then(events::parse_settings).is_none() {
            return Ok(false);
        }
        let chat = self.matrix.state(room, events::DIRECT_CHAT_MARKER, "").await?;
        Ok(chat.is_none())
    }

    /// Whether an invitation is all this device knows of the community: the
    /// account was never in it and has not applied to it.
    pub(super) fn only_invited(&self, f: &Followed) -> bool {
        let own = f.space.members.get(&self.me);
        own.is_some_and(|own| own.membership == Membership::Invite && own.previous.is_none())
    }

    /// Whether `entry`, an event of the account's own membership, ends the
    /// invitation that is all this device knows of the community. One that
    /// says why a server undid the join is worth showing: it was accepted
    /// on another device.
    pub(super) fn ends_invitation(&self, space: &RoomId, entry: &StateEntry) -> bool {
        let out = matches!(membership(&entry.content), Some(Membership::Leave | Membership::Ban));
        let inner = self.lock();
        let invited = inner.followed.get(space).is_some_and(|f| self.only_invited(f));
        out && invited && events::parse_join_undone(&entry.content).is_none()
    }

    /// Takes a community that the account is out of off this device:
    /// [`Forgetting::with`] does it. No server is asked or told. If the
    /// account comes back one day, the community begins anew here, as one
    /// that it was never in.
    ///
    /// Fails with `M_FORBIDDEN` while the account is in it, is invited to it
    /// or has applied.
    pub async fn forget_community(&self, space: &RoomId) -> Result<Forgetting<'_>> {
        let op = self.ops.lock().await;
        let state = self.view(space).ok_or_else(not_followed)?.state;
        if !state.is_out() {
            return Err(not_allowed());
        }
        Ok(Forgetting {
            engine: self,
            space: space.clone(),
            _op: op,
        })
    }

    /// Stops following `space`, and keeps nothing of it. The archive deletes
    /// it together with `others`: all of that at once or, when it fails,
    /// nothing, and then everything stays as it was.
    pub(super) async fn forget(&self, space: &RoomId, others: Vec<Mutation>) -> Result<Vec<Update>> {
        // Nobody writes any of it again meanwhile.
        let _people = self.people_writes.lock().await;
        let _reports = self.report_writes.lock().await;
        let mut deleted = others;
        deleted.extend([RECORD_PREFIX, DEVICE_RECORD_PREFIX].map(|prefix| Self::set_record(prefix, space, None)));
        for prefix in [PERSON_PREFIX, SENT_PREFIX, RECEIVED_PREFIX] {
            let of_it = self
                .archive
                .records(ARCHIVE_MODULE, &format!("{prefix}{space}/"))
                .await?;
            deleted.extend(of_it.into_iter().map(|(key, _)| Mutation::SetRecord {
                module: ARCHIVE_MODULE.to_owned(),
                key,
                value: None,
            }));
        }
        self.archive.commit(deleted).await?;
        self.lock().forget(space, self.clock.now());
        Ok(vec![Update::Changed(space.clone())])
    }
}

/// A community on its way off this device ([`Engine::forget_community`]).
/// As long as this is there, the engine changes nothing in any community.
pub struct Forgetting<'a> {
    engine: &'a Engine,
    space: RoomId,
    _op: OpGuard<'a, ()>,
}

impl Forgetting<'_> {
    /// Deletes everything that the archive has of it for the engine, together
    /// with `others`, what it has for somebody else, such as the messages in
    /// the channels: all of that at once or, when it fails, nothing.
    pub async fn with(self, others: Vec<Mutation>) -> Result<Vec<Update>> {
        self.engine.forget(&self.space, others).await
    }
}

impl Inner {
    /// Drops everything about `space` and its channels, as if the app had
    /// just started without them.
    fn forget(&mut self, space: &RoomId, now: Timestamp) {
        let Some(followed) = self.followed.remove(space) else {
            return;
        };
        let listed = followed.space.status.iter().flat_map(|status| status.rooms());
        let rooms: BTreeSet<&RoomId> = followed.channels.keys().chain(listed).chain([space]).collect();
        let is_other = |room: &RoomId| !rooms.contains(room);
        self.invitations.retain(|room, _| is_other(room));
        self.joined_at.retain(|room, _| is_other(room));
        self.back_from.retain(|room, _| is_other(room));
        for noted in [&mut self.doubtful, &mut self.probed, &mut self.gave_up] {
            noted.retain(is_other);
        }
        self.own_joins_put_off.remove(space);
        self.early.remove(space);
        self.closings.remove(space);
        self.backoff.retain(|(of, _), _| of != space);
        self.reports.forget(space);
        self.handles.retain(|_, (of, _)| of != space);
        self.handle_of.retain(|(of, _), _| of != space);
        self.reindex(now);
    }
}

/// What this device read of a room in its own store: nothing when it does not
/// have the room, or the account is out of it. When the store itself failed,
/// whoever handed the item over has to hear of it, and hands it over again;
/// otherwise the community would be missing until the server speaks of it
/// anew.
pub(super) fn at_hand<T>(read: Result<T>) -> Result<Option<T>> {
    match read {
        Ok(read) => Ok(Some(read)),
        Err(e) if matches!(e.kind, ErrorKind::NotFound | ErrorKind::Forbidden) => Ok(None),
        Err(e) => Err(e),
    }
}
