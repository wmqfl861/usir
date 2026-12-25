// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator of a community's server does to who is in it (R06-21),
//! through the account that has created the community. The app says so in a
//! line between the messages of a channel. Nobody else who comes or goes has
//! one: in a community of thousands they would bury what people write.

use usir_types::archive::MemberChange;

use super::*;

/// The operator of a community's server took somebody into it or out of it
/// ([`Update::ByOperator`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByOperator {
    /// The channel for the line about it.
    pub channel: RoomId,
    /// The account of the server through which they did it.
    pub service: UserId,
    /// Whom it was about.
    pub user: UserId,
    /// What happened to them.
    pub change: MemberChange,
    /// When, by the clock of the community's server.
    pub at: Timestamp,
}

/// What the operator did with `entry`, an event that `space` has taken in:
/// the service account changed the membership of somebody, and names nothing
/// that this follows from (`org.usir.cause`), or names a block, which is the
/// operator's decision as well. `None` also when nobody came or went by it,
/// as with an application that is turned down.
fn done_by_operator(space: &SpaceState, entry: &StateEntry) -> Option<MemberChange> {
    let by_service = space.service.as_ref() == Some(&entry.sender) && entry.sender.as_str() != entry.state_key;
    if entry.event_type != "m.room.member" || !by_service {
        return None;
    }
    let undone = events::parse_join_undone(&entry.content);
    let is_block = undone.is_some_and(|undone| undone.blocked.is_some());
    if events::parse_cause(&entry.content).is_some() && !is_block {
        return None;
    }
    let user = UserId::new(entry.state_key.as_str());
    let before = entry.replaced.as_ref().and_then(membership);
    let before = before.or_else(|| {
        // Of a ban that was lifted the space goes on telling.
        let member = space.members.get(&user).filter(|member| member.since == entry.ts)?;
        member.previous
    });
    let was_in = matches!(before, Some(Membership::Invite | Membership::Join));
    match membership(&entry.content)? {
        // The owner comes into a new community like that.
        Membership::Invite if !was_in && space.role_of(&user) != Role::Owner => Some(MemberChange::Invited),
        Membership::Leave if was_in => Some(MemberChange::Removed),
        Membership::Ban if was_in => Some(MemberChange::Banned),
        _ => None,
    }
}

impl Followed {
    /// The channel for what everybody in the community is to see: the first
    /// chat that the account is in, or else the announcements.
    fn for_everybody(&self) -> Option<&RoomId> {
        let rooms = &self.space.status.as_ref()?.channels;
        let is_in = |room: &&RoomId| {
            let own = self.channels.get(*room);
            own.is_some_and(|own| own.membership == Some(Membership::Join))
        };
        let first = |kind: ChannelKind| {
            let channels = self.space.channels.iter().filter(|channel| channel.kind == kind);
            channels.filter_map(|channel| rooms.get(&channel.key)).find(is_in)
        };
        first(ChannelKind::Chat).or_else(|| first(ChannelKind::Announcement))
    }

    fn by_operator(&self, me: &UserId, entry: &StateEntry) -> Option<ByOperator> {
        let user = UserId::new(entry.state_key.as_str());
        // Where the account itself is with the community shows by that.
        let change = done_by_operator(&self.space, entry).filter(|_| user != *me)?;
        Some(ByOperator {
            channel: self.for_everybody()?.clone(),
            service: entry.sender.clone(),
            user,
            change,
            at: entry.ts?,
        })
    }
}

impl Engine {
    /// What the operator did with `entries`, events of `space` that the engine
    /// has taken in. The archive has the names for the lines about it after
    /// this.
    pub(super) async fn by_operator(&self, space: &RoomId, entries: &[StateEntry]) -> Result<Vec<Update>> {
        let done: Vec<_> = {
            let inner = self.lock();
            let followed = inner.followed.get(space).into_iter();
            followed
                .flat_map(|f| entries.iter().filter_map(|entry| f.by_operator(&self.me, entry)))
                .collect()
        };
        if !done.is_empty() {
            let people = done.iter().map(|done| done.user.clone()).collect();
            self.keep_people(space, &people).await?;
        }
        Ok(done.into_iter().map(Update::ByOperator).collect())
    }
}
