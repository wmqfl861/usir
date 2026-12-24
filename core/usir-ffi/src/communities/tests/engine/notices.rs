// SPDX-License-Identifier: AGPL-3.0-only

//! The notices of what waits for the user in the communities.

use super::reports::{Club, in_time};
use super::*;
use crate::api::app::{NetworkKind, Notice, NoticeKind};
use crate::api::reports::{ReportReason, ReportTarget};
use crate::communities::notices::notices;

/// What the app hears of the notices, of which there are none so far.
async fn heard(phone: &Phone) -> Heard<Vec<Notice>> {
    let mut heard = Heard::of(notices(&phone.core));
    assert_eq!(heard.next().await, Some(Vec::new()));
    heard
}

/// One of `kind` about the community `id`, as `like` has its own ID.
fn notice(like: &[Notice], kind: NoticeKind, id: &str, created_at_ms: i64) -> Notice {
    Notice {
        id: like[0].id.clone(),
        kind,
        subject_id: id.to_owned(),
        created_at_ms,
    }
}

/// Bob reports Carol.
async fn reports(club: &Club) -> String {
    let [_, _, carol] = club.people(&club.bob).await;
    let target = ReportTarget::Member { handle: carol.handle };
    let page = club.bob.opens(&club.id).await;
    page.report(target, ReportReason::Spam, None).await.unwrap().report_id
}

/// One notice for all who ask, because it leads to the page with all of
/// them. It goes with the last of them, and with the login.
#[tokio::test]
async fn those_who_ask_to_join_give_one_notice() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let carol = App::of(&world, "carol").await;
    let id = alice.creates("读书会", JoinMode::Approval).await;
    let page = alice.opens(&id).await;
    let (mut hers, mut his) = (heard(&alice.phone).await, heard(&bob.phone).await);

    let mut shown = Vec::new();
    for person in [&bob, &carol] {
        world.clock.advance(Duration::from_secs(60));
        person.api.apply_to_community(id.clone(), None).await.unwrap();
        let now = hers.next().await.unwrap();
        let expected = notice(&now, NoticeKind::JoinRequest, &id, world.clock.now().as_millis());
        assert_eq!(now, [expected]);
        shown.push(now);
    }
    assert_eq!(shown[0][0].id, shown[1][0].id);
    page.reject_application(carol.user.clone(), None).await.unwrap();
    assert_eq!(hers.next().await.as_ref(), Some(&shown[0]));
    page.reject_application(bob.user.clone(), None).await.unwrap();
    assert_eq!(hers.next().await, Some(Vec::new()));
    // Whoever cannot let anybody in hears nothing of it.
    assert!(his.0.try_recv().is_err());

    bob.api.apply_to_community(id.clone(), None).await.unwrap();
    assert_eq!(hers.next().await.unwrap().len(), 1);
    let new = world.phone().await;
    let mut there = heard(&new).await;
    new.log_in(&world, "alice@mail.test").await;
    new.auth.complete_takeover().await.unwrap();
    assert_eq!(hers.next().await, Some(Vec::new()));
    assert_eq!(there.next().await.unwrap()[0].subject_id, id);
}

/// Of all the reports in a community only those give a notice that nobody
/// has dealt with yet. It has the time of the last one.
#[tokio::test]
async fn a_report_gives_a_notice_until_it_is_done() {
    let club = Club::new().await;
    let page = club.alice.opens(&club.id).await;
    let mut hers = heard(&club.alice.phone).await;
    let mut others = [heard(&club.bob.phone).await, heard(&club.carol.phone).await];
    reports(&club).await;
    let came = in_time(&club.world, hers.next()).await.unwrap();
    let report = club.inbox(&club.alice).await.items.remove(0);
    let expected = notice(&came, NoticeKind::Report, &club.id, report.received_at_ms);
    assert_eq!(came, [expected]);
    for (done, notices) in [(true, Vec::new()), (false, came.clone())] {
        page.set_report_done(report.report_id.clone(), done).await.unwrap();
        assert_eq!(hers.next().await, Some(notices));
    }

    club.world.clock.advance(Duration::from_secs(60));
    reports(&club).await;
    let now = in_time(&club.world, hers.next()).await.unwrap();
    let latest = club.inbox(&club.alice).await.items.remove(0);
    assert!(latest.received_at_ms > report.received_at_ms);
    let expected = notice(&came, NoticeKind::Report, &club.id, latest.received_at_ms);
    assert_eq!(now, [expected]);
    page.set_report_done(latest.report_id, true).await.unwrap();
    assert_eq!(hers.next().await, Some(came));
    for other in &mut others {
        assert!(other.0.try_recv().is_err());
    }
}

/// The phone of the owner is off for a week. Whoever reported can take the
/// report off the list, and with it the notice.
#[tokio::test]
async fn a_report_that_nobody_confirmed_gives_a_notice() {
    const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    let club = Club::new().await;
    club.alice.phone.core.set_network(NetworkKind::None);
    let mut his = heard(&club.bob.phone).await;
    let (sent, report) = (club.world.clock.now(), reports(&club).await);
    club.world.clock.advance(WEEK - Duration::from_secs(60));
    let came = in_time(&club.world, his.next()).await.unwrap();
    let over = sent.saturating_add(WEEK);
    assert!(club.world.clock.now() >= over);
    let expected = notice(&came, NoticeKind::ReportUnanswered, &club.id, over.as_millis());
    assert_eq!(came, [expected]);
    let page = club.bob.opens(&club.id).await;
    page.dismiss_report(report).await.unwrap();
    assert_eq!(his.next().await, Some(Vec::new()));
}

/// The latest first, whichever community and whatever it is about.
#[tokio::test]
async fn the_latest_notice_comes_first() {
    let club = Club::new().await;
    let (alice, world) = (&club.alice, &club.world);
    let mut hers = heard(&alice.phone).await;
    let clubs = [
        alice.creates("棋社", JoinMode::Approval).await,
        alice.creates("茶社", JoinMode::Approval).await,
    ];
    // In both orders, so that the order of their IDs does not matter.
    let (mut subjects, mut ids) = (Vec::new(), Vec::new());
    for (id, person) in [(&clubs[0], &club.bob), (&clubs[1], &club.bob), (&clubs[0], &club.carol)] {
        world.clock.advance(Duration::from_secs(60));
        person.api.apply_to_community(id.clone(), None).await.unwrap();
        let now = hers.next().await.unwrap();
        subjects.push(now.iter().map(|notice| notice.subject_id.clone()).collect::<Vec<_>>());
        ids = now.into_iter().map(|notice| notice.id).collect();
    }
    let [chess, tea] = clubs;
    let expected = [
        vec![chess.clone()],
        vec![tea.clone(), chess.clone()],
        vec![chess.clone(), tea.clone()],
    ];
    assert_eq!(subjects, expected);
    assert_ne!(ids[0], ids[1]);

    world.clock.advance(Duration::from_secs(60));
    reports(&club).await;
    let now = in_time(world, hers.next()).await.unwrap();
    let subjects: Vec<_> = now.into_iter().map(|notice| notice.subject_id).collect();
    assert_eq!(subjects, [club.id.clone(), chess, tea]);
}
