// SPDX-License-Identifier: AGPL-3.0-only

//! How many messages wait for the user, in the list of the communities and
//! on the page of one.

use super::*;

/// The numbers of the channels, and that of all together.
fn counts(view: &CommunityView) -> ([u32; 3], u32) {
    let in_channel = |key: &str| {
        let mut channels = view.channels.iter();
        channels.find(|channel| channel.key == key).unwrap().unread
    };
    (CHANNELS.map(in_channel), view.unread)
}

fn text() -> Value {
    json!({ "msgtype": "m.text", "body": "今晚八点" })
}

#[tokio::test]
async fn what_the_user_has_not_read_counts() {
    let two = Two::meet_in("general").await;
    let (alice, bob) = (&two.alice, &two.bob);
    let mut channels = bob.shows(&two.id).await.channels.into_iter();
    let news = channels.find(|channel| channel.key == "announcements").unwrap();
    let news = RoomId::new(news.room_id.unwrap());
    let mut list = bob.communities().await;
    let page = bob.opens(&two.id).await;
    let mut views = Heard::of(page.shown());
    assert_eq!(counts(&list.now()[0]), ([0, 0, 0], 0));
    assert_eq!(counts(&views.next().await.unwrap()), ([0, 0, 0], 0));

    alice.sends(&news, text()).await;
    let first = alice.sends(&two.room, text()).await;
    alice.sends(&two.room, text()).await;
    list.until(|list| counts(&list[0]) == ([1, 0, 2], 3)).await;
    views.until(|view| counts(view) == ([1, 0, 2], 3)).await;
    // Whoever looks only now sees the same.
    assert_eq!(counts(&bob.shows(&two.id).await), ([1, 0, 2], 3));

    let first = bob.gets(&two.room, &first).await;
    let modules = bob.modules().await;
    modules.channels.mark_read(&two.room, &first.id).await.unwrap();
    list.until(|list| counts(&list[0]) == ([1, 0, 1], 2)).await;
    views.until(|view| counts(view) == ([1, 0, 1], 2)).await;

    // The phone shows what it has kept.
    bob.phone.auth.log_out(true).await.unwrap();
    list.until(|list| list[0].actions.is_empty()).await;
    assert_eq!(counts(&list.now()[0]), ([1, 0, 1], 2));
    assert_eq!(counts(&bob.shows(&two.id).await), ([1, 0, 1], 2));
}

/// Nothing waits in a community that the user is out of, or in a channel
/// that is gone.
#[tokio::test]
async fn nothing_waits_where_the_user_is_not() {
    let two = Two::meet_in("general").await;
    let mut list = two.bob.communities().await;
    let mut hers = two.alice.communities().await;
    two.bob.sends(&two.room, text()).await;
    hers.until(|list| counts(&list[0]) == ([0, 0, 1], 1)).await;
    let room = ConversationId::of_channel(&two.room);
    let archive = two.alice.modules().await.archive;
    let deleted = Mutation::DeleteConversation(room.clone());
    archive.commit(vec![deleted]).await.unwrap();
    hers.until(|list| counts(&list[0]) == ([0, 0, 0], 0)).await;

    two.alice.sends(&two.room, text()).await;
    list.until(|list| counts(&list[0]) == ([0, 0, 1], 1)).await;
    two.bob.api.leave_community(two.id.clone()).await.unwrap();
    let [view] = list.now() else {
        panic!("it stays in the list");
    };
    assert_eq!((view.state, counts(view)), (CommunityState::Left, ([0, 0, 0], 0)));
    // Whatever the archive says.
    let count = Mutation::SetUnread {
        conversation: room,
        count: 4,
    };
    two.bob.modules().await.archive.commit(vec![count]).await.unwrap();
    assert_eq!(counts(&two.bob.shows(&two.id).await), ([0, 0, 0], 0));
}
