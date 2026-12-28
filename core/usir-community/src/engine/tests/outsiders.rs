// SPDX-License-Identifier: AGPL-3.0-only

//! Accounts that are in a channel without being in the community: the member
//! list does not have them, so the app warns of them. They get no keys, which
//! the gateway sees to.

use usir_types::matrix::OUTSIDE_COMMUNITY_AFTER;

use super::recipients::much_goes_on;
use super::*;

impl Community {
    /// The server lets `localpart` into the chat channel and nowhere else.
    async fn lets_in_there_only(&self, localpart: &str) -> UserId {
        self.server.logged_in_client(localpart).await;
        let ghost = user(localpart);
        self.server.force_join(self.room("general"), &ghost).unwrap();
        ghost
    }
}

impl Member {
    /// Whom the app warns of; `None` without a warning.
    fn warned_of(&self, c: &Community) -> Option<Vec<UserId>> {
        let hints = self.view(c).hints.into_iter();
        let mut warnings = hints.filter_map(|hint| match hint {
            Hint::Outsiders { user_ids } => Some(user_ids),
            _ => None,
        });
        warnings.next()
    }

    /// Goes on syncing for as long as the phone waits before it tells of
    /// somebody. It compares the members every few minutes.
    async fn looks_long_enough(&self, c: &Community) -> Vec<Update> {
        let step = Duration::from_secs(60);
        let mut updates = Vec::new();
        for _ in 0..=2 * OUTSIDE_COMMUNITY_AFTER.as_secs() / step.as_secs() {
            c.clock.advance(step);
            updates.extend(self.settle().await);
        }
        updates
    }
}

/// Everybody in the community hears of it, and those who see account IDs
/// also of whom.
#[tokio::test]
async fn whoever_is_only_in_a_channel_shows_as_a_warning() {
    let c = Community::new("approval").await;
    let (owner, bob, carol) = (c.owner_app().await, c.insider("bob").await, c.insider("carol").await);
    let mallory = c.lets_in_there_only("mallory").await;
    let (general, files) = (c.room("general"), c.room("files"));
    c.server.force_join(files, &mallory).unwrap();
    for (member, named) in [(&owner, vec![mallory.clone()]), (&bob, Vec::new())] {
        member.settle().await;
        assert_eq!(member.warned_of(&c), None, "somebody may be on the way out");
        assert!(changed(&member.looks_long_enough(&c).await, &c.space));
        assert_eq!(member.warned_of(&c), Some(named));
        let shown = member.engine.members(&c.space).unwrap();
        assert!(shown.iter().all(|m| m.user_id.as_ref() != Some(&mallory)));
    }

    // Out of one channel, but still in another, from which somebody else is
    // taken.
    c.service.kick(files, &mallory, None).await.unwrap();
    c.service.kick(general, &carol.id, None).await.unwrap();
    for member in [&owner, &bob] {
        member.settle().await;
        assert!(member.warned_of(&c).is_some());
    }
    // The server takes the account out of that one, and lets it in again.
    c.service.kick(general, &mallory, None).await.unwrap();
    for member in [&owner, &bob] {
        assert!(changed(&member.settle().await, &c.space));
        assert_eq!(member.warned_of(&c), None);
    }
    c.server.force_join(general, &mallory).unwrap();
    assert!(changed(&owner.settle().await, &c.space));
    assert_eq!(owner.warned_of(&c), Some(vec![mallory]));
}

/// They can join it whenever they like.
#[tokio::test]
async fn whoever_is_only_invited_to_a_channel_counts_as_well() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    c.server.logged_in_client("mallory").await;
    let (general, mallory) = (c.room("general"), user("mallory"));
    c.service.invite(general, &mallory).await.unwrap();
    assert!(changed(&owner.looks_long_enough(&c).await, &c.space));
    assert_eq!(owner.warned_of(&c), Some(vec![mallory.clone()]));

    // The gateway tells of it once more, and nothing changes.
    c.server.force_join(general, &mallory).unwrap();
    let updates = owner.looks_long_enough(&c).await;
    assert!(updates.iter().any(|update| matches!(update, Update::Alert { .. })));
    assert!(!changed(&updates, &c.space));
    assert_eq!(owner.warned_of(&c), Some(vec![mallory]));
}

/// Whoever the server puts into the community after all is a member like the
/// others.
#[tokio::test]
async fn whoever_comes_into_the_community_is_no_outsider_any_more() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let (mallory, trudy) = (
        c.lets_in_there_only("mallory").await,
        c.lets_in_there_only("trudy").await,
    );
    owner.looks_long_enough(&c).await;
    assert_eq!(owner.warned_of(&c), Some(vec![mallory.clone(), trudy.clone()]));

    c.server.force_join(&c.space, &mallory).unwrap();
    assert!(changed(&owner.settle().await, &c.space));
    assert_eq!(owner.warned_of(&c), Some(vec![trudy.clone()]));
    let shown = owner.engine.members(&c.space).unwrap();
    assert!(shown.iter().any(|m| m.user_id.as_ref() == Some(&mallory)));

    // They left the community, and nobody took them out of the channel.
    c.service.kick(&c.space, &mallory, None).await.unwrap();
    assert!(changed(&owner.settle().await, &c.space));
    assert_eq!(owner.warned_of(&c), Some(vec![mallory.clone(), trudy.clone()]));
    c.server.force_join(&c.space, &mallory).unwrap();
    owner.settle().await;

    // It need not say so to everybody: the whole list of the space does.
    c.server.hide_member(&c.space, &trudy).unwrap();
    c.server.force_join(&c.space, &trudy).unwrap();
    much_goes_on(&c, &c.space).await;
    owner.settle().await;
    assert_eq!(owner.warned_of(&c), Some(vec![trudy]));
    send_text(&owner, c.room("general"), "今晚八点").await;
    owner.settle().await;
    assert_eq!(owner.warned_of(&c), None);
}

/// No sync says that they went. The device asks for all members of the
/// channel again before a message there.
#[tokio::test]
async fn the_whole_list_of_a_channel_says_that_an_outsider_is_gone() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let mallory = c.lets_in_there_only("mallory").await;
    owner.looks_long_enough(&c).await;
    let general = c.room("general");
    c.server.hide_member(general, &mallory).unwrap();
    c.service.kick(general, &mallory, None).await.unwrap();
    much_goes_on(&c, general).await;
    owner.settle().await;
    // A list that is not here in time says nothing.
    knobs.members_unanswered.store(true, Ordering::SeqCst);
    let list = SyncItem::Members {
        room_id: general.clone(),
    };
    let updates = with_time(&c.clock, owner.engine.handle(&list)).await;
    assert_eq!(updates.unwrap(), []);
    assert_eq!(owner.warned_of(&c), Some(vec![mallory]));
    knobs.members_unanswered.store(false, Ordering::SeqCst);

    // Only the first one is news.
    for news in [vec![Update::Changed(c.space.clone())], Vec::new()] {
        send_text(&owner, general, "今晚八点").await;
        assert_eq!(owner.settle().await, news);
        assert_eq!(owner.warned_of(&c), None);
        much_goes_on(&c, general).await;
        owner.settle().await;
    }
}

/// A room can be gone from the server by the time that the engine gets to a
/// list of its members. The server gives it none then, and later syncs tell
/// the rest.
#[tokio::test]
async fn a_list_of_a_room_that_is_gone_says_nothing() {
    let c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    c.lets_in_there_only("mallory").await;
    bob.looks_long_enough(&c).await;
    assert_eq!(bob.warned_of(&c), Some(Vec::new()));
    for room in [c.room("general"), &c.space] {
        c.server.delete_room(room).unwrap();
        let list = SyncItem::Members { room_id: room.clone() };
        assert_eq!(bob.engine.handle(&list).await.unwrap(), [], "{room}");
    }
    assert_eq!(bob.view(&c).state, CommunityState::Member);
}

/// It is about the channels that the account is in, for as long as it is in
/// them.
#[tokio::test]
async fn whoever_is_out_of_the_community_is_not_warned() {
    let c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    c.lets_in_there_only("mallory").await;
    bob.looks_long_enough(&c).await;
    assert_eq!(bob.warned_of(&c), Some(Vec::new()));
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.warned_of(&c), None);

    bob.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &bob.id).await.unwrap();
    bob.settle().await;
    c.owner.invite(c.room("announcements"), &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.warned_of(&c), None, "she is in another channel");
    c.owner.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.warned_of(&c), Some(Vec::new()), "nobody said that she went");
}
