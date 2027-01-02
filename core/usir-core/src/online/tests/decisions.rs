// SPDX-License-Identifier: AGPL-3.0-only

//! The operator of the account's server decides about something that the user
//! reported, and the user looks at what came of it.

use usir_types::server_api::{NewReport, ReportOutcome, ReportTarget};
use usir_types::{CommunityRef, ReportReason, RoomId, Timestamp, error};

use super::modules::{SECOND, takes};
use super::settings::Shown;
use super::*;

impl App {
    /// The user reports a community to the operator of their server; the
    /// number of the report.
    async fn reports(&self, space: &str) -> String {
        let community = CommunityRef {
            server_name: "elsewhere.example".to_owned(),
            space_id: RoomId::new(space),
        };
        let report = NewReport {
            target: ReportTarget::Community(community),
            reason: ReportReason::Scam,
            comment: None,
            evidence: Vec::new(),
            forward: false,
        };
        let server = self.login().server;
        server.submit_report(&report).await.unwrap().report_id
    }

    async fn has_seen(&self, decision: Timestamp) {
        self.online.mark_decided_seen(decision).await.unwrap();
    }
}

#[tokio::test]
async fn a_decision_is_news_until_the_user_has_seen_it() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let news = Shown::of(app.online.unseen_decision());
    news.is(None).await;
    let (one, other) = (app.reports("!one").await, app.reports("!other").await);
    let decide = |report: &str, outcome| {
        world.server.decide_report(report, outcome);
        world.clock.now()
    };

    let first = decide(&one, Some(ReportOutcome::ActionTaken));
    let ((), wait) = takes(&world, SECOND, news.is(Some(first))).await;
    assert!(wait < Duration::from_secs(10 * 60), "{wait:?}");
    let second = decide(&other, Some(ReportOutcome::NothingWrong));
    takes(&world, SECOND, news.is(Some(second))).await;
    // Only the first one was there when the user looked.
    app.has_seen(first).await;
    all_rest().await;
    news.is(Some(second)).await;
    app.has_seen(second).await;
    news.is(None).await;
    // Whatever comes in late does not make it news again.
    app.has_seen(first).await;
    all_rest().await;
    news.is(None).await;

    // Nor does the next start of the app.
    let app = App::open(&world, app.close().await).await;
    let news = Shown::of(app.online.unseen_decision());
    let mut account = app.account.states();
    account
        .wait_for(|now| now.report_decided == Some(second))
        .await
        .unwrap();
    all_rest().await;
    news.is(None).await;

    // The operator takes one up once more, which is no news, and decides
    // again.
    decide(&other, None);
    takes(&world, SECOND, async {
        account.wait_for(|now| now.report_decided == Some(first)).await.unwrap();
    })
    .await;
    all_rest().await;
    news.is(None).await;
    let third = decide(&other, Some(ReportOutcome::ActionTaken));
    takes(&world, SECOND, news.is(Some(third))).await;

    // Without a login nobody can look.
    app.account.log_out(true).await.unwrap();
    news.is(None).await;
    let late = app.online.mark_decided_seen(third).await;
    assert_eq!(late.unwrap_err().code, error::codes::NO_SESSION);
}

/// On an iPhone everything rests while the user is away, and begins anew when
/// they are back. What they have not looked at yet does not go away for that,
/// also when the server cannot be asked.
#[tokio::test]
async fn a_decision_stays_news_when_the_user_is_back() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    let report = app.reports("!one").await;
    world.server.decide_report(&report, Some(ReportOutcome::ActionTaken));
    let decided = Some(world.clock.now());
    let news = Shown::of(app.online.unseen_decision());
    takes(&world, SECOND, news.is(decided)).await;

    let mut begun = app.next_modules();
    begun.next().await.unwrap();
    app.host.set_lifecycle(LifecycleState::Background);
    takes(&world, SECOND, app.online.rest_in_background()).await;
    world.server.set_reachable(false);
    app.host.set_lifecycle(LifecycleState::Foreground);
    begun.next().await.unwrap();
    all_rest().await;
    news.is(decided).await;

    // Another login has heard nothing yet, and what it asks for by itself says
    // so too: the operator has taken it up once more.
    app.account.log_out(true).await.unwrap();
    news.is(None).await;
    world.server.decide_report(&report, None);
    world.server.set_reachable(true);
    world.log_in(&app.account, ALICE).await.unwrap();
    assert_eq!(app.account.state().report_decided, None);
    world.server.decide_report(&report, Some(ReportOutcome::ActionTaken));
    let decided = Some(world.clock.now());
    takes(&world, SECOND, news.is(decided)).await;
}
