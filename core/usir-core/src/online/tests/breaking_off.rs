// SPDX-License-Identifier: AGPL-3.0-only

//! A network goes without a word while the answer to a sync comes, and the
//! rest of it never does.

use usir_testkit::matrix::SyncStop;

use super::modules::{TENTH, takes};
use super::*;

/// The app is closed, for which the one that opens next in this process waits.
/// What nobody has got comes then.
#[tokio::test]
async fn an_app_closes_although_a_sync_does_not_end() {
    for (stop, seconds) in [(SyncStop::InTheAnswer, 0..=1), (SyncStop::AfterTheAnswer, 8..=9)] {
        let world = World::new();
        let app = App::of_alice(&world).await;
        let matrix = world.server.matrix();
        matrix.stop_syncs(Some(stop));
        Inbox::of(&app).send(&world, "one");
        all_rest().await;
        let (phone, time) = takes(&world, TENTH, app.close()).await;
        assert!(seconds.contains(&time.as_secs()), "{stop:?}: {time:?}");

        matrix.stop_syncs(None);
        let app = App::open(&world, phone).await;
        let inbox = Inbox::of(&app);
        inbox.gets("one").await;
    }
}

/// The user only looks at another app: what has come of a long answer does not
/// have to come once more. The rest of it does not come over another network.
#[tokio::test]
async fn only_another_network_ends_an_answer_that_comes() {
    let world = World::new();
    let app = App::of_alice(&world).await;
    app.settles(&world).await;
    let (matrix, inbox) = (world.server.matrix(), Inbox::of(&app));
    matrix.stop_syncs(Some(SyncStop::InTheAnswer));
    inbox.send(&world, "one");
    all_rest().await;
    let asked = world.server.requests();
    for lifecycle in [LifecycleState::Background, LifecycleState::Foreground] {
        app.host.set_lifecycle(lifecycle);
        all_rest().await;
        assert_eq!(world.server.requests(), asked, "{lifecycle:?}");
    }
    app.host.set_network(NetworkState::Cellular);
    eventually(|| world.server.requests() > asked).await;
    matrix.stop_syncs(None);
    inbox.gets("one").await;
}

/// iOS ends an app that it suspends while that has its databases open. When
/// everything rests for somebody else, it asks for what is there before that.
#[tokio::test]
async fn everything_rests_although_an_answer_does_not_end() {
    for (suspends, seconds) in [(true, 0..=1), (false, 10..=11)] {
        let world = World::new();
        let app = App::of_alice(&world).await;
        world.server.matrix().stop_syncs(Some(SyncStop::InTheAnswer));
        Inbox::of(&app).send(&world, "one");
        all_rest().await;
        let rests = async {
            if suspends {
                app.host.set_lifecycle(LifecycleState::Background);
                app.online.rest_at_once().await;
            } else {
                app.online.resting.rest().await.map(drop).unwrap();
            }
        };
        let ((), time) = takes(&world, TENTH, rests).await;
        assert!(seconds.contains(&time.as_secs()), "{suspends}: {time:?}");
    }
}
