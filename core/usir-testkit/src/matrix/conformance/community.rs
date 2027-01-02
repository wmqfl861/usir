// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of the rooms of a community: what the ID of a room proves about
//! its creation, and that the members of the space decide who gets the room
//! keys of a channel.
//!
//! As in a real community, an account that plays the server's service account
//! (`operator`) creates the space and its channels.

use usir_types::RoomCreation;
use usir_types::matrix::{OUTSIDE_COMMUNITY_AFTER, ReplacedState};
use usir_types::room_creation::PROVABLE_VERSION;

use super::*;

/// The space and an encrypted channel of a community that `operator` creates.
/// The `members` are in both and have set the rule of the channel.
async fn community(harness: &dyn MatrixHarness, operator: &TestAccount, members: &[&TestAccount]) -> (RoomId, RoomId) {
    let space = plain_room(operator, Vec::new()).await;
    for member in members {
        invite_and_join(harness, operator, member, &space).await;
    }
    let channel = channel_of(harness, operator, &space, members).await;
    (space, channel)
}

/// An encrypted channel of the community with `space` that `operator`
/// creates. The `members` are in it and have set its rule.
async fn channel_of(
    harness: &dyn MatrixHarness,
    operator: &TestAccount,
    space: &RoomId,
    members: &[&TestAccount],
) -> RoomId {
    let channel = encrypted_room(harness, operator, members).await;
    for member in members {
        let space = space.clone();
        set_rule(harness, member, &channel, KeyRule::Community { space }).await;
    }
    channel
}

/// `account` syncs until it sees that `member` has `membership` in `room`.
async fn sees_member(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    room: &RoomId,
    member: &TestAccount,
    membership: &str,
) {
    let what = format!("{} is at {membership} in {room}", member.user_id);
    sync_until(harness, account, &what, |item| {
        membership_event(item, room, &member.user_id, membership)
    })
    .await;
}

/// What the ID of `room` proves on `account`, which syncs until it has the
/// creation event.
async fn known_creation(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    room: &RoomId,
) -> usir_types::Result<RoomCreation> {
    for _ in 0..harness.max_syncs() {
        if let Some(creation) = account.matrix.room_creation(room).await? {
            return Ok(creation);
        }
        account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    panic!("{} does not get the creation of {room}", account.user_id);
}

/// A member of a room can prove from its ID who created it, and with which
/// content, once a sync brought the whole event. What comes with an invite
/// does not prove it. A room is a channel only from then on.
pub async fn the_ids_of_rooms_prove_their_creation(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let owner = harness.new_account().await;
    let bob = harness.new_account().await;
    let mut content = json!({
        "type": "m.space",
        "org.usir.test.origin": { "v": 1, "encrypted": true, "n": [0, -1, null, "中文 \u{1}"] },
        "additional_creators": [owner.user_id],
    });
    let request = CreateRoom {
        encrypted: false,
        invite: vec![bob.user_id.clone()],
        creation_content: content.as_object().cloned().expect("an object"),
        ..CreateRoom::default()
    };
    let room = operator.matrix.create_room(request).await.expect("create room");
    let early = operator.matrix.room_creation(&room).await;
    assert_eq!(early, Ok(None), "before a sync");
    let creation = known_creation(harness, &operator, &room).await.expect("proven");
    content["room_version"] = json!(PROVABLE_VERSION);
    let expected = RoomCreation {
        creator: operator.user_id.clone(),
        content,
    };
    assert_eq!(creation, expected);
    let creators = [operator.user_id.clone(), owner.user_id.clone()];
    assert_eq!(creation.creators(), creators.into());

    let as_channel = async || {
        let set = bob.matrix.set_key_rule(&room, its_own_space(&room)).await;
        set.map_err(|refused| refused.kind)
    };
    sync_until(harness, &bob, "the invite", |item| invited(item, &room)).await;
    let invited = bob.matrix.room_creation(&room).await;
    assert_eq!(invited, Ok(None), "an invite comes without the time");
    assert_eq!(as_channel().await, Err(ErrorKind::NotFound));
    bob.matrix.join(&room).await.expect("join");
    let joined = bob.matrix.room_creation(&room).await;
    assert_eq!(joined, Ok(None), "until the next sync");
    let creator = bob.matrix.room_creator(&room).await;
    assert_eq!(creator, Ok(None), "nor does it say so any more");
    assert_eq!(as_channel().await, Err(ErrorKind::NotFound));
    assert_eq!(known_creation(harness, &bob, &room).await, Ok(expected));
    let creator = bob.matrix.room_creator(&room).await;
    assert_eq!(creator, Ok(Some(operator.user_id.clone())));
    assert_eq!(as_channel().await, Ok(()));

    assert_eq!(owner.matrix.room_creation(&room).await, Ok(None), "not in the room");
    let unknown = RoomId::new("!AAAAns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM");
    assert_eq!(owner.matrix.room_creation(&unknown).await, Ok(None));
}

/// A server that names another creator of a room, so that its own account
/// gets the room keys as a member, is found out: the room is no channel of a
/// community and nobody's.
pub async fn false_creations_are_found_out(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let mallory = harness.new_account().await;
    let bob = harness.new_deceivable_account().await;
    let room = encrypted_room(harness, &operator, &[]).await;
    harness.show_creation(&bob, &room, &mallory.user_id).await;
    invite_and_join(harness, &operator, &bob, &room).await;

    let unproven = (ErrorKind::Conflict, codes::ROOM_CREATION_UNPROVEN);
    let refused = known_creation(harness, &bob, &room).await.expect_err("a false creator");
    assert_eq!((refused.kind, refused.code.as_str()), unproven);
    assert_eq!(bob.matrix.room_creator(&room).await, Ok(None));
    let rule = bob.matrix.set_key_rule(&room, its_own_space(&room)).await;
    let refused = rule.expect_err("a false creator");
    assert_eq!((refused.kind, refused.code.as_str()), unproven);
    assert_eq!(bob.matrix.key_rule(&room), None);
}

/// A server can put an account into a channel that is in no member list the
/// members of the community look at: the one of the space. It gets no room
/// key. Before somebody goes without, the server is asked once more who is in
/// the space, for those who came a moment ago.
pub async fn only_members_of_the_space_get_room_keys(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let erin = cross_signed_account(harness).await;
    let (space, channel) = community(harness, &operator, &[&bob, &carol]).await;
    invite_and_join(harness, &operator, &dave, &channel).await;
    sees_member(harness, &bob, &channel, &dave, "join").await;

    let first = send_text(&bob, &channel, "members only").await;
    harness.check_no_to_device_from(&dave, &[&bob]).await;
    reads(harness, &carol, &first, "members only").await;
    cannot_read(harness, &dave, &[&first]).await;

    invite_and_join(harness, &operator, &erin, &channel).await;
    sees_member(harness, &bob, &channel, &erin, "join").await;
    // Bob has not seen this one yet. Like in a channel, an invite is enough.
    let invited = operator.matrix.invite(&space, &erin.user_id).await;
    invited.expect("invite to the space");
    let second = send_text(&bob, &channel, "erin as well").await;
    harness.check_no_to_device_from(&dave, &[&bob]).await;
    reads(harness, &erin, &second, "erin as well").await;
    cannot_read(harness, &dave, &[&second]).await;
}

/// The history of a channel goes only to somebody who is in the space. The
/// invite to the space counts at once, as the app sends the two one after the
/// other.
pub async fn history_goes_only_to_members_of_the_space(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let (space, channel) = community(harness, &operator, &[&bob]).await;
    let earlier = send_text(&bob, &channel, "before the invites").await;
    let since = sees(harness, &bob, &earlier).await.origin_server_ts;
    let invite = async || {
        let invite = bob.matrix.invite_with_history(&channel, &dave.user_id, since, None);
        invite.await
    };

    let refused = invite().await.expect_err("not in the space");
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Conflict, codes::OUTSIDE_COMMUNITY)
    );
    let state = bob.matrix.room_state(&channel).await.expect("the state of the channel");
    let members: Vec<UserId> = state.iter().filter_map(member_of).collect();
    assert!(!members.contains(&dave.user_id), "nobody was invited: {members:?}");

    let invited = bob.matrix.invite(&space, &dave.user_id).await;
    invited.expect("invite to the space");
    invite().await.expect("invite with history");
    join_after_invite(harness, &dave, &channel).await;
    fetches(&dave, &channel, &earlier, "before the invites").await;
}

/// Whoever leaves the community gets no later room key, also while the server
/// keeps them in a channel: the next message starts a new one. That goes for
/// a room key too that they got with the history of an invite, from another
/// member than the one who sends with it, as `dave` got `carol`'s here. It
/// goes for every channel of the community. And they send nothing there any
/// more.
pub async fn leaving_the_space_ends_the_room_keys(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let (space, channel) = community(harness, &operator, &[&bob, &carol]).await;
    let other = channel_of(harness, &operator, &space, &[&bob, &carol]).await;
    let session = async |room: &RoomId, event: &EventId| harness.session_of(&carol, room, event).await;
    invite_and_join(harness, &bob, &dave, &space).await;
    sees_member(harness, &carol, &space, &dave, "join").await;

    let mut handed_over = Vec::new();
    for room in [&channel, &other] {
        let first = send_text(&carol, room, "first").await;
        sees(harness, &carol, &first).await;
        let last = send_text(&carol, room, "last").await;
        let key = session(room, &last).await;
        assert_eq!(session(room, &first).await, key, "a sync alone ends no room key");

        let since = sees(harness, &bob, &last).await.origin_server_ts;
        let invite = bob.matrix.invite_with_history(room, &dave.user_id, since, None);
        invite.await.expect("invite with history");
        join_after_invite(harness, &dave, room).await;
        fetches(&dave, room, &last, "last").await;
        handed_over.push(key);
    }

    // Carol never gave Dave a room key, so the SDK does not see a reason to
    // start a new one.
    dave.matrix.leave(&space).await.expect("leave the space");
    sees_member(harness, &carol, &space, &dave, "leave").await;
    let mut later = Vec::new();
    for (room, handed_over) in [&channel, &other].into_iter().zip(handed_over) {
        let next = send_text(&carol, room, "next").await;
        assert_ne!(session(room, &next).await, handed_over, "in {room}");
        reads(harness, &bob, &next, "next").await;
        later.push(next);
    }
    cannot_read(harness, &dave, &[&later[0], &later[1]]).await;

    // Bob has the room key from Carol herself.
    bob.matrix.leave(&space).await.expect("leave the space");
    sees_member(harness, &carol, &space, &bob, "leave").await;
    let third = send_text(&carol, &channel, "third").await;
    assert_ne!(session(&channel, &third).await, session(&channel, &later[0]).await);
    cannot_read(harness, &bob, &[&third]).await;
    let refused = refused_text(&bob, &channel).await;
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Conflict, codes::OUTSIDE_COMMUNITY)
    );
}

/// An account that stays in a channel without being in the space is reported,
/// once, and not before the server had the time to take out somebody who
/// left. The next sync says so again when somebody asks for that.
pub async fn accounts_outside_the_community_are_reported(harness: &dyn MatrixHarness) {
    const MINUTE: Duration = Duration::from_secs(60);
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = harness.new_account().await;
    let dave = harness.new_account().await;
    let (space, channel) = community(harness, &operator, &[&bob]).await;
    bob.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    invite_and_join(harness, &operator, &carol, &space).await;
    for account in [&carol, &dave] {
        invite_and_join(harness, &operator, account, &channel).await;
    }
    sees_member(harness, &bob, &channel, &dave, "join").await;

    let mut reported = Vec::new();
    for minute in 1..=40_u32 {
        harness.pass(MINUTE);
        let items = bob.matrix.sync_once(Duration::ZERO).await.expect("sync");
        reported.extend(items.into_iter().filter_map(|item| match item {
            SyncItem::KeyRuleAlert(alert @ KeyRuleAlert::OutsideCommunity { .. }) => Some((minute, alert)),
            _ => None,
        }));
    }
    let outside = KeyRuleAlert::OutsideCommunity {
        room_id: channel.clone(),
        user_id: dave.user_id.clone(),
        membership: Membership::Join,
    };
    let [(minute, alert)] = &reported[..] else {
        panic!("reported once: {reported:?}");
    };
    assert_eq!(*alert, outside);
    let least = u32::try_from(OUTSIDE_COMMUNITY_AFTER.as_secs() / 60).expect("minutes");
    assert!((least..=2 * least).contains(minute), "reported after {minute} minutes");

    bob.matrix.repeat_alerts();
    let items = bob.matrix.sync_once(Duration::ZERO).await.expect("sync");
    assert!(items.contains(&SyncItem::KeyRuleAlert(outside)), "{items:?}");
}

/// The complete list of members includes an invite that no sync has shown
/// yet. Only a member gets it.
pub async fn member_lists_can_be_completed(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
    let members = alice.matrix.complete_members(&room).await.expect("the members");
    let membership_of = |account: &TestAccount| {
        let member = members.iter().find(|member| member.user_id == account.user_id);
        member.map(|member| member.membership)
    };
    assert_eq!(membership_of(&alice), Some(Membership::Join));
    assert_eq!(membership_of(&bob), Some(Membership::Invite));

    sync_until(harness, &bob, "the invite", |item| invited(item, &room)).await;
    let refused = bob.matrix.complete_members(&room).await.expect_err("only invited");
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Forbidden, M_FORBIDDEN)
    );
    let refused = carol.matrix.complete_members(&room).await.expect_err("a stranger");
    assert_eq!(refused.kind, ErrorKind::NotFound);
}

/// The lists that `account` is told of ([`SyncItem::Members`]) until the sync
/// that brings `event`, sorted. In each sync they come after everything else
/// but the alerts.
pub(super) async fn lists_until(harness: &dyn MatrixHarness, account: &TestAccount, event: &EventId) -> Vec<RoomId> {
    let mut lists = Vec::new();
    for _ in 0..harness.max_syncs() {
        let items = account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        let is_list = |item: &SyncItem| matches!(item, SyncItem::Members { .. });
        let first = items.iter().position(is_list).unwrap_or(items.len());
        for item in &items[first..] {
            match item {
                SyncItem::Members { room_id } => lists.push(room_id.clone()),
                SyncItem::KeyRuleAlert(_) => {}
                other => panic!("after the lists: {other:?}"),
            }
        }
        if items.iter().any(|item| timeline_event(item, event).is_some()) {
            lists.sort();
            return lists;
        }
    }
    panic!("{} did not see the message", account.user_id);
}

/// Before a message in a channel the device has the server give it the whole
/// member lists of the channel and of its space, unless nothing can be
/// missing in what it has. The next sync tells of each list that it has anew.
pub async fn whole_member_lists_are_told(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = harness.new_account().await;
    let (space, channel) = community(harness, &operator, &[&bob]).await;
    let lists = async |body: &str| {
        let event = send_text(&bob, &channel, body).await;
        lists_until(harness, &bob, &event).await
    };
    let mut both = [space.clone(), channel.clone()];
    both.sort();
    assert_eq!(lists("the first message").await, both);
    assert_eq!(lists("another one").await, []);
    // The answer to an invite says nothing of the others who came meanwhile.
    bob.matrix.invite(&space, &carol.user_id).await.expect("invite");
    assert_eq!(lists("after an invite").await, [space]);
    assert_eq!(lists("the last one").await, []);
}

/// A state event says which one it took the place of, in a sync and in what a
/// sync left out also with which content. So the app can tell a new name from
/// somebody who joined.
pub async fn state_events_say_what_they_replaced(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let topic = |n: usize| json!({ "topic": format!("topic {n}") });
    let state = vec![StateEvent::new("m.room.topic", topic(0))];
    let room = plain_room(&alice, state).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let what = "the own join";
    let joined = sync_until(harness, &bob, what, |item| {
        member_event(item, &room, &bob.user_id, "join")
    })
    .await;
    let invite = joined.replaces.expect("the invite").content.expect("its content");
    assert_eq!(invite["membership"], "invite");

    // More of them than a sync gives.
    let mut sent = Vec::new();
    for n in 1..=15 {
        let event = StateEvent::new("m.room.topic", topic(n));
        sent.push(alice.matrix.send_state(&room, event).await.expect("set the topic"));
    }
    let last = sent.last().expect("topics");
    let items = items_until(harness, &bob, "the last topic", |item| {
        timeline_event(item, last).is_some()
    })
    .await;
    let mut seen = Vec::new();
    for item in items {
        match item {
            SyncItem::Gap { room_id, gap } if room_id == room => {
                let page = bob.matrix.fill_gap(&room, &gap, 100).await.expect("fill the gap");
                seen.extend(page.events);
            }
            SyncItem::Timeline(event) if event.room_id == room => seen.push(event),
            _ => {}
        }
    }
    seen.retain(|event| event.event_type == "m.room.topic");
    assert_eq!(
        seen.iter().map(|event| &event.event_id).collect::<Vec<_>>(),
        sent.iter().collect::<Vec<_>>()
    );
    for (n, event) in seen.iter().enumerate() {
        let replaced = event.replaces.as_ref().expect("the topic before");
        assert_eq!(replaced.content, Some(topic(n)));
        if n > 0 {
            assert_eq!(replaced.event_id, sent[n - 1]);
        }
    }

    let replaced = |event: RoomEvent| event.replaces.map(|replaced: ReplacedState| replaced.event_id);
    let before = Some(sent[sent.len() - 2].clone());
    let fetched = bob.matrix.event(&room, last).await.expect("fetch the event");
    assert_eq!(replaced(fetched), before);
    let state = bob.matrix.room_state(&room).await.expect("the state of the room");
    let of_type = |event_type: &str| {
        let event = state.iter().find(|event| event.event_type == event_type).cloned();
        event.unwrap_or_else(|| panic!("no {event_type}"))
    };
    assert_eq!(replaced(of_type("m.room.topic")), before);
    assert_eq!(replaced(of_type("m.room.create")), None, "the first of its type");
}
