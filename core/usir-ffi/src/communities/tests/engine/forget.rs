// SPDX-License-Identifier: AGPL-3.0-only

//! The user deletes a community that they are out of from the phone.

use usir_types::error::codes::NO_SESSION;

use super::reports::Club;
use super::*;
use crate::api::reports::ReportTarget;
use crate::communities::reports::sent;

#[tokio::test]
async fn a_community_goes_off_the_list_with_its_messages() {
    let two = Two::meet_in("general").await;
    let (bob, channel) = (&two.bob, ConversationId::of_channel(&two.room));
    let archive = bob.modules().await.archive;
    let has_messages = async || archive.conversation(&channel).await.unwrap().is_some();
    let text = json!({ "msgtype": "m.text", "body": "今晚八点" });
    let hello = two.alice.sends(&two.room, text).await;
    bob.gets(&two.room, &hello).await;
    let (mut list, page) = (bob.communities().await, bob.opens(&two.id).await);
    let mut views = Heard::of(page.shown());

    // Whoever is in it leaves first, if they can.
    for app in [&two.alice, bob] {
        let refused = app.api.forget_community(two.id.clone()).await.unwrap_err();
        assert_eq!(refused.code, M_FORBIDDEN);
    }
    bob.api.leave_community(two.id.clone()).await.unwrap();
    assert_eq!(list.now()[0].state, CommunityState::Left);
    assert!(has_messages().await);

    bob.has_network(false).await;
    bob.api.forget_community(two.id.clone()).await.unwrap();
    assert_eq!(list.now(), []);
    assert!(!has_messages().await);
    let mut last = None;
    while let Some(view) = views.next().await {
        last = Some(view.state);
    }
    assert_eq!(last, Some(CommunityState::Left));
    let again = bob.api.forget_community(two.id.clone()).await.unwrap_err();
    assert_eq!(again.code, NOT_FOUND);

    // It does not come back with what is new.
    bob.has_network(true).await;
    let other = bob.creates("电影", JoinMode::Open).await;
    bob.is_in(&other).await;
    let [view] = list.now() else {
        panic!("only the new one is there");
    };
    assert_eq!(view.community_id, other);
    assert!(!has_messages().await);
    assert_eq!(two.alice.shows(&two.id).await.state, CommunityState::Member);
}

/// Nothing comes back of what the phone had of it.
#[tokio::test]
async fn whoever_joins_again_after_that_begins_anew() {
    let club = Club::new().await;
    let (bob, community) = (&club.bob, named(&club.id).unwrap());
    let page = bob.opens(&club.id).await;
    let [.., carol] = club.people(bob).await;
    let target = ReportTarget::Member { handle: carol.handle };
    page.report(target, ReportReason::Harassment, None).await.unwrap();
    let mut reports = Heard::of(sent(&bob.phone.core, &community));
    assert_eq!(reports.next().await.unwrap().len(), 1);
    bob.api.leave_community(club.id.clone()).await.unwrap();
    assert!(reports.now().is_none_or(|reports| reports.len() == 1));
    bob.api.forget_community(club.id.clone()).await.unwrap();
    assert_eq!(reports.until(Vec::is_empty).await, []);

    bob.api.join_community(club.id.clone()).await.unwrap();
    assert_eq!(bob.shows(&club.id).await.state, CommunityState::Member);
    club.people(bob).await;
    assert_eq!(reports.now(), None);

    // A phone that only shows what it has kept deletes nothing.
    bob.api.leave_community(club.id.clone()).await.unwrap();
    bob.phone.auth.log_out(true).await.unwrap();
    let refused = bob.api.forget_community(club.id.clone()).await.unwrap_err();
    assert_eq!(refused.code, NO_SESSION);
    assert_eq!(bob.shows(&club.id).await.state, CommunityState::Left);
}
