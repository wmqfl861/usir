// SPDX-License-Identifier: AGPL-3.0-only

//! A phone on which nobody is logged in shows the communities as it last
//! knew them.

use super::*;

/// What the archive of `member` has.
async fn kept_by(member: &Member) -> KeptCommunities {
    KeptCommunities::read(&*member.archive, member.id.clone())
        .await
        .unwrap()
}

#[tokio::test]
async fn what_the_phone_has_can_be_seen_without_a_login() {
    let c = Community::new("open").await;
    let admin = c.admin_app("erin").await;
    let bob = c.joined("bob").await;
    bob.engine.set_nickname(&c.space, Some("鲍勃")).await.unwrap();
    admin.settle().await;
    bob.settle().await;
    let now = c.clock.now();
    for member in [&admin, &bob] {
        let kept = kept_by(member).await;
        let shown = member.view(&c);
        assert!(!shown.actions.is_empty());
        let expected = CommunityView {
            actions: Vec::new(),
            ..shown
        };
        assert_eq!(kept.view(&c.space, now), Some(expected.clone()));
        assert_eq!(kept.communities(now), [expected]);

        // The archive has no ordinary members but the account itself.
        let members = kept.members(&c.space, now).unwrap();
        let listed = member.engine.members(&c.space).unwrap().into_iter();
        let has = |entry: &MemberEntry| entry.role != Role::Member || entry.is_me;
        let without_handles = |entry: MemberEntry| MemberEntry {
            handle: String::new(),
            actions: Vec::new(),
            ..entry
        };
        let expected: Vec<_> = listed.filter(has).map(without_handles).collect();
        assert_eq!(expected.len(), if member.id == bob.id { 3 } else { 2 });
        assert_eq!(expected.iter().filter(|entry| entry.is_me).count(), 1);
        let handles: BTreeSet<_> = members.iter().map(|entry| entry.handle.clone()).collect();
        assert_eq!(handles.len(), members.len());
        assert!(members.iter().all(|entry| entry.actions.is_empty()));
        // Their messages have the same handles and names.
        for id in [&user("owner"), &admin.id, &bob.id] {
            let sender = kept.sender(&c.space, id).unwrap();
            assert_eq!(handles.contains(&sender.handle), *id != bob.id || member.id == bob.id);
            let handle = sender.handle.clone();
            let shown = if handles.contains(&handle) {
                member.engine.sender(&c.space, id).unwrap()
            } else {
                view::sender(&SpaceState::default(), id, String::new())
            };
            assert_eq!(sender, view::Sender { handle, ..shown });
        }
        assert_eq!(members.into_iter().map(without_handles).collect::<Vec<_>>(), expected);
    }
    let kept = kept_by(&bob).await;
    let elsewhere = RoomId::new("!elsewhere");
    assert_eq!(kept.view(&elsewhere, now), None);
    assert_eq!(kept.members(&elsewhere, now), None);
    assert_eq!(kept.sender(&elsewhere, &bob.id), None);
}

/// What the account is out of is there as well, with what became of it.
#[tokio::test]
async fn communities_of_the_past_can_be_seen_too() {
    let c = Community::new("open").await;
    let bob = c.joined("bob").await;
    c.owner.kick(&c.space, &bob.id, Some("刷屏")).await.unwrap();
    bob.settle().await;
    let view = bob.view(&c);
    assert!(matches!(view.state, CommunityState::Removed { .. }));
    assert_eq!(view.reason.as_deref(), Some("刷屏"));
    let kept = kept_by(&bob).await;
    assert_eq!(kept.communities(c.clock.now()), [view]);
}
