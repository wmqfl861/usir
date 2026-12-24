// SPDX-License-Identifier: AGPL-3.0-only

//! The pinned announcements ([`Engine::pinned`]).

use super::*;
use crate::codes::TOO_MANY_PINNED;

const PINNED: &str = "m.room.pinned_events";

impl Community {
    /// What the server has pinned.
    async fn pinned(&self) -> Value {
        let content = self.service.state(self.room("announcements"), PINNED, "").await;
        content.unwrap().unwrap_or_default()
    }

    /// The event that says so.
    async fn pinned_event(&self) -> Option<EventId> {
        let state = self.service.room_state(self.room("announcements")).await.unwrap();
        state.into_iter().find(|e| e.event_type == PINNED).map(|e| e.event_id)
    }

    /// Another admin pins these, on a device of theirs.
    async fn pin_elsewhere(&self, content: Value) {
        let pinned = StateEvent::new(PINNED, content);
        self.service
            .send_state(self.room("announcements"), pinned)
            .await
            .unwrap();
    }
}

impl Member {
    async fn announce(&self, c: &Community, text: &str) -> EventId {
        send_text(self, c.room("announcements"), text).await
    }

    async fn pinned(&self, c: &Community) -> Vec<EventId> {
        self.engine.pinned(&c.space).await.unwrap()
    }
}

/// The owner's app, and that of a member.
async fn with_a_member() -> (Community, Member, Member) {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let alice = c.insider("alice").await;
    owner.settle().await;
    (c, owner, alice)
}

#[tokio::test]
async fn announcements_are_pinned_for_everyone_the_last_one_first() {
    let (c, owner, alice) = with_a_member().await;
    let mut said = Vec::new();
    for text in ["one", "two", "three"] {
        said.push(owner.announce(&c, text).await);
    }
    let [one, two, three] = said.try_into().unwrap();
    assert_eq!(owner.pinned(&c).await, []);

    owner.engine.pin(&c.space, &three).await.unwrap();
    owner.engine.pin(&c.space, &one).await.unwrap();
    assert_eq!(owner.pinned(&c).await, [one.clone(), three.clone()]);
    assert!(alice.settle().await.contains(&Update::Pinned(c.space.clone())));
    assert_eq!(alice.pinned(&c).await, [one.clone(), three.clone()]);
    assert_eq!(c.pinned().await, json!({ "pinned": [three, one] }));

    // Nothing happens to one that is pinned, or to one that is not.
    let before = c.pinned_event().await;
    owner.engine.pin(&c.space, &three).await.unwrap();
    owner.engine.unpin(&c.space, &two).await.unwrap();
    assert_eq!(owner.pinned(&c).await, [one.clone(), three.clone()]);
    assert_eq!(c.pinned_event().await, before);

    owner.engine.unpin(&c.space, &one).await.unwrap();
    assert_eq!(owner.pinned(&c).await, std::slice::from_ref(&three));
    owner.settle().await;
    alice.settle().await;
    for member in [&owner, &alice] {
        assert_eq!(member.pinned(&c).await, std::slice::from_ref(&three));
    }
}

/// Whoever is let into the community waits for the invitation to the channel.
#[tokio::test]
async fn nothing_is_pinned_until_the_account_is_in_the_channel() {
    let (c, owner, _) = with_a_member().await;
    let news = owner.announce(&c, "news").await;
    owner.engine.pin(&c.space, &news).await.unwrap();
    let bob = c.member("bob").await;
    bob.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &bob.id).await.unwrap();
    bob.settle().await;
    let channel = bob.engine.fixed_channel(&c.space, ChannelKind::Announcement);
    assert_eq!(channel.as_ref(), Some(c.room("announcements")));
    assert_eq!(bob.pinned(&c).await, []);

    c.owner.invite(c.room("announcements"), &bob.id).await.unwrap();
    assert!(bob.settle().await.contains(&Update::Pinned(c.space.clone())));
    assert_eq!(bob.pinned(&c).await, [news]);
}

#[tokio::test]
async fn what_this_phone_pinned_shows_before_a_sync_brings_it() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let one = owner.announce(&c, "one").await;
    let two = owner.announce(&c, "two").await;
    owner.settle().await;

    // Until its next sync the phone has what was pinned before.
    let hold = |content: Value| knobs.held.lock().unwrap().insert(PINNED.to_owned(), content);
    hold(json!(null));
    owner.engine.pin(&c.space, &one).await.unwrap();
    owner.engine.pin(&c.space, &two).await.unwrap();
    assert_eq!(owner.pinned(&c).await, [two.clone(), one.clone()]);
    owner.settle().await;
    knobs.release();
    assert_eq!(owner.pinned(&c).await, [two.clone(), one.clone()]);

    // Then what another admin pinned after it counts.
    hold(c.pinned().await);
    owner.engine.unpin(&c.space, &two).await.unwrap();
    owner.engine.unpin(&c.space, &one).await.unwrap();
    c.pin_elsewhere(json!({ "pinned": [two] })).await;
    assert_eq!(owner.pinned(&c).await, []);
    owner.settle().await;
    knobs.release();
    assert_eq!(owner.pinned(&c).await, [two]);
}

#[tokio::test]
async fn what_the_app_does_not_know_in_the_event_stays() {
    let (c, owner, _) = with_a_member().await;
    let one = owner.announce(&c, "one").await;
    let two = owner.announce(&c, "two").await;
    c.pin_elsewhere(json!({ "pinned": [one, 7, one, two], "org.example": 1 }))
        .await;
    owner.settle().await;
    assert_eq!(owner.pinned(&c).await, [two.clone(), one.clone()]);
    owner.engine.unpin(&c.space, &two).await.unwrap();
    assert_eq!(c.pinned().await, json!({ "pinned": [one], "org.example": 1 }));
    // What is no list of messages shows as nothing.
    for broken in [json!({ "pinned": "$one" }), json!({}), json!("x")] {
        c.pin_elsewhere(broken).await;
        owner.settle().await;
        assert_eq!(owner.pinned(&c).await, []);
    }
}

#[tokio::test]
async fn at_most_ten_are_pinned_not_counting_those_that_are_gone() {
    let (c, owner, _) = with_a_member().await;
    let mut said = Vec::new();
    for number in 0..=MAX_PINNED {
        said.push(owner.announce(&c, &number.to_string()).await);
    }
    for announcement in &said[..MAX_PINNED] {
        owner.engine.pin(&c.space, announcement).await.unwrap();
    }
    let full = owner.engine.pin(&c.space, &said[MAX_PINNED]).await.unwrap_err();
    assert_eq!((full.kind, full.code.as_str()), (ErrorKind::Conflict, TOO_MANY_PINNED));
    // One of the ten is still pinned.
    owner.engine.pin(&c.space, &said[0]).await.unwrap();
    assert_eq!(owner.pinned(&c).await.len(), MAX_PINNED);

    // One that was deleted, and one of another channel, leave their places.
    let deleted = owner.announce(&c, "gone").await;
    owner.client.redact(c.room("announcements"), &deleted).await.unwrap();
    let elsewhere = send_text(&owner, c.room("general"), "hi").await;
    let mut pinned = said[2..MAX_PINNED].to_vec();
    pinned.extend([deleted, elsewhere]);
    c.pin_elsewhere(json!({ "pinned": pinned })).await;
    owner.settle().await;
    owner.engine.pin(&c.space, &said[MAX_PINNED]).await.unwrap();
    let left: Vec<EventId> = said[2..=MAX_PINNED].iter().rev().cloned().collect();
    assert_eq!(owner.pinned(&c).await, left);

    // Of what another app pinned beyond that, the last ones show.
    c.pin_elsewhere(json!({ "pinned": said })).await;
    owner.settle().await;
    let last: Vec<EventId> = said[1..].iter().rev().cloned().collect();
    assert_eq!(owner.pinned(&c).await, last);
}

#[tokio::test]
async fn only_the_owner_and_admins_pin_and_only_announcements() {
    let (c, owner, alice) = with_a_member().await;
    let news = owner.announce(&c, "news").await;
    let chat = send_text(&owner, c.room("general"), "hi").await;
    let state = c.owner.room_state(c.room("announcements")).await.unwrap();
    let name = state.iter().find(|e| e.event_type == "m.room.name").unwrap();
    for other in [&chat, &name.event_id, &EventId::new("$nope")] {
        let refused = owner.engine.pin(&c.space, other).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound, "{other}");
    }
    for change in [
        alice.engine.pin(&c.space, &news).await,
        alice.engine.unpin(&c.space, &news).await,
    ] {
        assert_eq!(change.unwrap_err().code, codes::M_FORBIDDEN);
    }
    assert_eq!(c.pinned().await, json!(null));

    // Only the announcements channel has pinned announcements.
    alice.settle().await;
    let pinned = StateEvent::new(PINNED, json!({ "pinned": [chat] }));
    c.service.send_state(c.room("general"), pinned).await.unwrap();
    // And there only this event says what is pinned.
    for other in [
        StateEvent::new("m.room.topic", json!({ "topic": "news" })),
        StateEvent::with_key(PINNED, "x", json!({ "pinned": [news] })),
    ] {
        c.service.send_state(c.room("announcements"), other).await.unwrap();
    }
    assert_eq!(alice.settle().await, []);
    assert_eq!(alice.pinned(&c).await, []);

    // Where there is no such channel yet, there is nothing to pin.
    let elsewhere = RoomId::new("!elsewhere");
    assert_eq!(owner.engine.pinned(&elsewhere).await.unwrap(), []);
    assert_eq!(
        owner.engine.fixed_channel(&c.space, ChannelKind::Files).as_ref(),
        Some(c.room("files"))
    );
}
