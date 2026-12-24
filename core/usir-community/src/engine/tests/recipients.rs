// SPDX-License-Identifier: AGPL-3.0-only

//! Whoever gets the keys of a member's messages shows among the members,
//! also when the servers would rather not say that they are there.

use super::*;

impl Community {
    /// The server lets `localpart` into the space and every channel, and
    /// names them in no sync and in no state that it gives anybody else.
    async fn lets_in_unseen(&self, localpart: &str) -> Member {
        let member = self.cross_signed_member(localpart).await;
        for room in self.rooms.values().chain([&self.space]) {
            self.server.hide_member(room, &member.id).unwrap();
            self.server.force_join(room, &member.id).unwrap();
        }
        member.client.sync_once(Duration::ZERO).await.unwrap();
        member
    }
}

impl Member {
    fn sees(&self, c: &Community, user: &UserId) -> bool {
        let mut shown = self.engine.members(&c.space).unwrap().into_iter();
        shown.any(|member| self.engine.member(&c.space, &member.handle).as_ref() == Some(user))
    }

    /// Writes something in a chat channel. Whether `reader` can read it.
    async fn is_read_by(&self, c: &Community, reader: &Member) -> bool {
        let room = c.room("general");
        let event = send_text(self, room, "今晚八点").await;
        readable(reader, room, &event).await
    }
}

/// So much goes on in `room` that the next sync leaves some of it out. After
/// that a device asks for the whole list again before a message.
pub(super) async fn much_goes_on(c: &Community, room: &RoomId) {
    for topic in 0..=usir_testkit::matrix::TIMELINE_LIMIT {
        let topic = StateEvent::new("m.room.topic", json!({ "topic": topic.to_string() }));
        c.service.send_state(room, topic).await.unwrap();
    }
}

/// A device asks for the whole list of the members before a message, and
/// everybody on it can read along (R3 in the threat model).
#[tokio::test]
async fn who_can_read_along_shows_among_the_members() {
    let c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    let mallory = c.lets_in_unseen("mallory").await;
    much_goes_on(&c, &c.space).await;
    bob.settle().await;
    assert!(!bob.sees(&c, &mallory.id));

    assert!(bob.is_read_by(&c, &mallory).await);
    // The channel's own list makes no difference.
    assert_eq!(bob.settle().await, [Update::Changed(c.space.clone())]);
    assert!(bob.sees(&c, &mallory.id));

    // The server says the whole state once more, without them.
    bob.engine.adopt(c.here()).await.unwrap();
    assert!(bob.sees(&c, &mallory.id));
    let bob = bob.restart(&c).await;
    bob.engine.begin().await.unwrap();
    assert!(bob.sees(&c, &mallory.id));

    // Now it leaves them out of the list as well, and they still get the
    // keys: a device forgets nobody that it has.
    c.server.leave_out_member(&c.space, &mallory.id).unwrap();
    much_goes_on(&c, &c.space).await;
    bob.settle().await;
    assert!(bob.is_read_by(&c, &mallory).await);
    assert_eq!(bob.settle().await, [], "it has nobody new");
    assert!(bob.sees(&c, &mallory.id));
}

/// The whole list also has who left without the app hearing of it.
#[tokio::test]
async fn a_whole_list_corrects_who_is_a_member() {
    let c = Community::new("approval").await;
    let ((bob, knobs), eve) = (c.flaky_member("bob").await, c.member("eve").await);
    for member in [&bob, &eve] {
        c.server.force_join(&c.space, &member.id).unwrap();
        member.engine.adopt(c.here()).await.unwrap();
    }
    bob.settle().await;
    let whole = |room: &RoomId| SyncItem::Members { room_id: room.clone() };
    let changed = [Update::Changed(c.space.clone())];
    assert_eq!(bob.engine.handle(&whole(&c.space)).await.unwrap(), [], "no news");
    assert!(bob.sees(&c, &eve.id));

    // The sync that said so is lost.
    c.owner.kick(&c.space, &eve.id, None).await.unwrap();
    bob.client.sync_once(Duration::ZERO).await.unwrap();
    assert!(bob.sees(&c, &eve.id));
    // The app gives an item again that the engine could not take.
    knobs.unreadable.lock().unwrap().insert("m.room.member");
    bob.engine.handle(&whole(&c.space)).await.unwrap_err();
    knobs.unreadable.lock().unwrap().clear();
    assert_eq!(bob.engine.handle(&whole(&c.space)).await.unwrap(), changed);
    assert!(!bob.sees(&c, &eve.id));

    // Those of other rooms, and of a community that one is out of, are of no
    // interest.
    assert_eq!(bob.engine.handle(&whole(c.room("general"))).await.unwrap(), []);
    bob.engine.leave(&c.space).await.unwrap();
    assert_eq!(bob.engine.handle(&whole(&c.space)).await.unwrap(), []);
}
