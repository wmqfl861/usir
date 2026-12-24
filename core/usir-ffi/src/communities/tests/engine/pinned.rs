// SPDX-License-Identifier: AGPL-3.0-only

//! The pinned announcements, from what the owner pins to what every phone
//! shows.

use usir_types::MessageId;
use usir_types::archive::RecalledBy;

use super::*;

impl App {
    /// What the app shows as pinned, to which it listens all the time.
    fn pinned(&self, id: &str) -> Heard<Vec<MessageView>> {
        Heard::of(pinned(&self.phone.core, &named(id).unwrap()))
    }

    /// Announces these one after the other.
    async fn announces<const N: usize>(&self, room: &RoomId, texts: [&str; N]) -> [EventId; N] {
        let mut events = Vec::new();
        for text in texts {
            events.push(self.sends(room, json!({ "msgtype": "m.text", "body": text })).await);
        }
        // What this phone has sent it has as well.
        self.gets(room, events.last().unwrap()).await;
        events.try_into().unwrap()
    }
}

/// What the pinned ones say.
fn texts(list: &[MessageView]) -> Vec<&str> {
    let texts = list.iter().map(|message| match &message.content {
        MessageContent::Text { text, .. } => text.as_str(),
        other => panic!("{other:?}"),
    });
    texts.collect()
}

/// What the owner has the app do is over soon, whoever listens.
async fn soon(done: impl Future<Output = Result<(), UsirError>>) {
    let done = timeout(&SystemClock, Duration::from_secs(10), done).await;
    done.expect("it goes on and on").unwrap();
}

#[tokio::test]
async fn what_the_owner_pins_shows_on_every_phone() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let (mut hers, mut his) = (two.alice.pinned(&two.id), two.bob.pinned(&two.id));
    for list in [&mut hers, &mut his] {
        assert_eq!(list.next().await, Some(Vec::new()));
    }
    let _files = GroupFiles::open(&two.alice.phone.core, &named(&two.id).unwrap());
    let [one, other] = two.alice.announces(&two.room, ["one", "two"]).await;

    for (event, expected) in [(&one, &["one"][..]), (&other, &["two", "one"])] {
        soon(page.pin_announcement(event.to_string())).await;
        // The list has it when the call returns.
        assert_eq!(texts(&hers.now().unwrap()), expected);
        his.until(|list| texts(list) == expected).await;
    }
    soon(page.unpin_announcement(one.to_string())).await;
    assert_eq!(texts(&hers.now().unwrap()), ["two"]);
    let list = his.until(|list| list.len() == 1).await;
    let [shown] = &list[..] else {
        unreachable!("it has one");
    };
    assert_eq!((texts(&list), &shown.message_id), (vec!["two"], &other.to_string()));
    let author = shown.sender.as_ref().unwrap();
    assert_eq!((author.role, shown.outgoing), (Some(CommunityRole::Owner), false));
    assert!(shown.sent_at_ms > 0);
}

#[tokio::test]
async fn a_pinned_one_shows_as_it_is_by_now() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let mut his = two.bob.pinned(&two.id);
    let [one, other] = two.alice.announces(&two.room, ["one", "two"]).await;
    for event in [&one, &other] {
        page.pin_announcement(event.to_string()).await.unwrap();
    }
    his.until(|list| texts(list) == ["two", "one"]).await;

    let nickname = Some("爱丽丝".to_owned());
    page.set_nickname(nickname.clone()).await.unwrap();
    let is_by_her = |message: &MessageView| message.sender.as_ref().unwrap().name == nickname;
    his.until(|list| list.iter().all(is_by_her)).await;
    let mut recalled = two.bob.gets(&two.room, &other).await;
    recalled.recall(RecalledBy::Sender);
    two.bob.keeps(&recalled).await;
    his.until(|list| texts(list) == ["one"]).await;
}

/// The archive has what the phone got one after the other. An announcement
/// from before that comes for this list alone.
#[tokio::test]
async fn one_that_the_phone_does_not_have_comes_from_the_server() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    two.bob.has_network(false).await;
    let numbers: [String; 20] = std::array::from_fn(|number| number.to_string());
    let events = two.alice.announces(&two.room, numbers.each_ref().map(String::as_str));
    let events = events.await;
    for event in &events[..3] {
        page.pin_announcement(event.to_string()).await.unwrap();
    }
    let matrix = two.alice.modules().await.login.device.matrix;
    matrix.redact(&two.room, &events[1]).await.unwrap();

    two.bob.has_network(true).await;
    let mut his = two.bob.pinned(&two.id);
    his.until(|list| texts(list) == ["2", "0"]).await;
    let (archive, channel) = (two.bob.modules().await.archive, ConversationId::of_channel(&two.room));
    let kept = archive.message_of_event(&channel, &events[0]).await;
    assert_eq!(kept.unwrap(), None);

    // As when the user looks at them in the underground.
    two.bob.has_network(false).await;
    let mut his = two.bob.pinned(&two.id);
    assert_eq!(his.next().await, Some(Vec::new()));
    two.bob.has_network(true).await;
    his.until(|list| texts(list) == ["2", "0"]).await;
}

/// The server of an open community puts its members into the channels a
/// little later.
#[tokio::test]
async fn nothing_is_pinned_until_the_user_is_in_the_channel() {
    let world = World::new();
    let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
    let id = alice.creates("读书会", JoinMode::Open).await;
    let mut channels = alice.is_in(&id).await.channels.into_iter();
    let channel = channels.find(|channel| channel.kind == ChannelKind::Announcement);
    let room = RoomId::new(channel.unwrap().room_id.unwrap());
    let [one] = alice.announces(&room, ["one"]).await;
    let page = alice.opens(&id).await;
    page.pin_announcement(one.to_string()).await.unwrap();

    // His phone does not know the community yet.
    let mut his = bob.pinned(&id);
    assert_eq!(his.next().await, Some(Vec::new()));
    bob.api.join_community(id.clone()).await.unwrap();
    assert_eq!(bob.pinned(&id).next().await, Some(Vec::new()));
    world.matrix.force_join(&room, &UserId::new(bob.user.clone())).unwrap();
    his.until(|list| !list.is_empty() && texts(list) == ["one"]).await;
}

#[tokio::test]
async fn without_a_login_nothing_is_pinned() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let [one] = two.alice.announces(&two.room, ["one"]).await;
    page.pin_announcement(one.to_string()).await.unwrap();
    let mut hers = two.alice.pinned(&two.id);
    assert_eq!(texts(&hers.next().await.unwrap()), ["one"]);
    two.alice.phone.auth.log_out(true).await.unwrap();
    assert_eq!(hers.next().await, Some(Vec::new()));
    let refused = page.unpin_announcement(one.to_string()).await.unwrap_err();
    assert_eq!(refused, UsirError::no_session());
}

/// A message that a phone sends has an ID of its own there, and none of an
/// event until the server has it.
#[tokio::test]
async fn an_announcement_is_pinned_by_the_id_that_the_app_has() {
    let two = Two::meet_in("announcements").await;
    let page = two.alice.opens(&two.id).await;
    let [one] = two.alice.announces(&two.room, ["one"]).await;
    let (own, waits) = (MessageId::new("own"), MessageId::new("waits"));
    let kept = two.alice.gets(&two.room, &one).await;
    let archive = two.alice.modules().await.archive;
    let goes = Mutation::DeleteMessage {
        conversation: kept.conversation.clone(),
        id: kept.id.clone(),
    };
    archive.commit(vec![goes]).await.unwrap();
    // Of the others the app has the ID of the event, also of one that the
    // phone does not have.
    page.pin_announcement(one.to_string()).await.unwrap();
    page.unpin_announcement(one.to_string()).await.unwrap();
    let own = MessageRecord { id: own, ..kept };
    let waits = MessageRecord {
        id: waits,
        event_id: None,
        ..own.clone()
    };
    for message in [&own, &waits] {
        two.alice.keeps(message).await;
    }

    let (mut hers, mut his) = (two.alice.pinned(&two.id), two.bob.pinned(&two.id));
    assert_eq!(hers.next().await, Some(Vec::new()));
    page.pin_announcement(own.id.to_string()).await.unwrap();
    let ids = |list: &[MessageView]| {
        list.iter()
            .map(|message| message.message_id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&hers.now().unwrap()), [own.id.to_string()]);
    assert_eq!(ids(&his.until(|list| !list.is_empty()).await), [one.to_string()]);
    for nothing in [waits.id.as_str(), "$nothing"] {
        let refused = page.pin_announcement(nothing.to_owned()).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound);
    }
    page.unpin_announcement(own.id.to_string()).await.unwrap();
    assert_eq!(hers.now(), Some(Vec::new()));
    his.until(Vec::is_empty).await;
}
