// SPDX-License-Identifier: AGPL-3.0-only

//! What whoever shows the communities hears of them.

use std::pin::pin;

use usir_community::Update;
use usir_community::view::Hint;
use usir_types::{CommunityRef, RoomId};

use super::modules::{SECOND, TENTH, in_time, takes};
use super::*;
use crate::test_phone::BOB;

fn changed(space: &str) -> Update {
    Update::Changed(RoomId::new(space))
}

/// Whoever is slow gets one long list instead of many short ones.
#[tokio::test]
async fn what_has_changed_comes_at_once() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let communities = app.modules().await.communities;
    let mut updates = communities.updates();
    communities.tell(vec![changed("!one")]);
    communities.tell(Vec::new());
    communities.tell(vec![changed("!two"), changed("!one")]);
    let all = vec![changed("!one"), changed("!two"), changed("!one")];
    assert_eq!(updates.next().now_or_never(), Some(Some(all)));
    assert_eq!(updates.next().now_or_never(), None);
    communities.tell(vec![changed("!three")]);
    assert_eq!(updates.next().await, Some(vec![changed("!three")]));

    // It ends with the login.
    drop(communities);
    app.close().await;
    assert_eq!(updates.next().await, None);
}

/// A call of the user's returns when its outcome shows.
#[tokio::test]
async fn a_call_waits_for_those_who_show_it() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let communities = app.modules().await.communities;
    let show = || communities.show(vec![changed("!one")]);
    assert_eq!(show().now_or_never(), Some(()), "nobody looks");

    let (mut one, mut other) = (communities.updates(), communities.updates());
    let mut shown = pin!(show());
    assert_eq!(shown.as_mut().now_or_never(), None);
    // They get it, and are at it until they ask for the next one.
    for updates in [&mut one, &mut other] {
        assert_eq!(updates.next().await, Some(vec![changed("!one")]));
    }
    assert_eq!(shown.as_mut().now_or_never(), None);
    assert_eq!(one.next().now_or_never(), None);
    assert_eq!(shown.as_mut().now_or_never(), None, "the other one is still at it");
    assert_eq!(other.next().now_or_never(), None);
    assert_eq!(shown.now_or_never(), Some(()));

    // Nobody waits for one who is gone, and not for long for one who does not
    // get to it.
    let mut shown = pin!(show());
    assert_eq!(shown.as_mut().now_or_never(), None);
    drop((one, other));
    assert_eq!(shown.now_or_never(), Some(()));
    let _slow = communities.updates();
    let ((), time) = takes(&world, TENTH, show()).await;
    assert!((SECOND..2 * SECOND).contains(&time), "{time:?}");
}

/// While the user looks at a community of another server, the app says when
/// that does not answer.
#[tokio::test]
async fn somebody_asks_whether_the_server_of_a_community_answers() {
    const ELSEWHERE: &str = "other.usir.test";
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let space = App::set_up(&world, BOB).await.create_community().await.space_id;
    let there = CommunityRef {
        server_name: ELSEWHERE.to_owned(),
        space_id: space.clone(),
    };
    let communities = app.modules().await.communities;
    communities.engine().await.join(there).await.unwrap();
    let warns = async || {
        let view = communities.engine().await.view(&space).unwrap();
        view.hints.contains(&Hint::ServerUnreachable)
    };
    let let_pass = |time: Duration| takes(&world, SECOND, world.clock.sleep(time));
    let minutes = |minutes: u64| Duration::from_secs(60 * minutes);

    // Nobody looks: nobody knows.
    world.server.set_server_answers(ELSEWHERE, false);
    let_pass(minutes(3)).await;
    assert!(!warns().await);

    let mut updates = communities.updates();
    let watching = tokio::spawn({
        let (communities, space) = (communities.clone(), space.clone());
        async move { communities.watch_server(&space).await }
    });
    assert_eq!(updates.next().await, Some(vec![changed(space.as_str())]));
    assert!(warns().await);
    // It stays so for as long as the server does not answer.
    let_pass(minutes(5)).await;
    assert!(warns().await);
    world.server.set_server_answers(ELSEWHERE, true);
    let_pass(minutes(1) + SECOND).await;
    assert!(!warns().await);

    // The app is not in front, and then it is without a network.
    world.server.set_server_answers(ELSEWHERE, false);
    app.host.set_lifecycle(LifecycleState::Background);
    let_pass(minutes(5)).await;
    assert!(!warns().await);
    app.host.set_network(NetworkState::Offline);
    app.host.set_lifecycle(LifecycleState::Foreground);
    let_pass(minutes(5)).await;
    assert!(!warns().await);
    app.host.set_network(NetworkState::Wifi);
    in_time(&world, &warns).await;

    watching.abort();
    let_pass(minutes(3)).await;
    assert!(!warns().await, "that was long ago");
}
