// SPDX-License-Identifier: AGPL-3.0-only

//! The server of an account goes back to a backup from before the account
//! came into the community ([`Engine::come_back`]).

use usir_types::matrix::ROOM_LIST_INTERVAL;

use super::manage::applied;
use super::profile::everywhere;
use super::server::preview;
use super::*;

const NICKNAME: &str = "书虫";
/// How many rooms a community has: the space and the channels.
const ROOMS: u32 = CHANNELS.len() as u32 + 1;

impl Community {
    /// The server of `member` loses the space and all channels.
    fn is_lost_to(&self, member: &Member) {
        for room in std::iter::once(&self.space).chain(self.rooms.values()) {
            self.server.lose_room(room, &member.id).unwrap();
        }
    }

    /// `localpart` from another server, in the space and every channel, with
    /// the knobs of the device.
    async fn guest(&self, localpart: &str) -> (Member, Knobs) {
        self.modules.add_community_elsewhere(&self.elsewhere(), Some(preview()));
        let client = self.server.logged_in_client(localpart).await;
        let (guest, knobs) = self.flaky_admin(client, localpart).await;
        if self.created_encrypted {
            guest.engine.apply(self.elsewhere(), None).await.unwrap();
            for room in std::iter::once(&self.space).chain(self.rooms.values()) {
                self.owner.invite(room, &guest.id).await.unwrap();
                guest.settle().await;
            }
        } else {
            guest.engine.join(self.elsewhere()).await.unwrap();
            self.reconcile_join(&guest.id);
            guest.settle().await;
        }
        assert_eq!(guest.access(self, "general"), full());
        knobs.joins_tried.store(0, Ordering::SeqCst);
        (guest, knobs)
    }

    /// The membership of `member` in the space, for everybody else.
    async fn has(&self, member: &Member) -> Option<Membership> {
        membership_in(&self.service, &self.space, &member.id).await
    }
}

impl Member {
    async fn says(&self, room: &RoomId) -> usir_types::Result<EventId> {
        let text = json!({ "msgtype": "m.text", "body": "还在吗" });
        self.client.send_message(room, "m.room.message", text).await
    }

    /// Lets the engine do what it wants to do by now.
    async fn goes_on(&self, c: &Community) {
        while self.engine.next_deadline().is_some_and(|at| at <= c.clock.now()) {
            self.engine.tick().await.unwrap();
            self.settle().await;
        }
    }

    /// Gets a nickname, which shows everywhere.
    async fn is_called(&self, c: &Community, nickname: &str) {
        self.engine.set_nickname(&c.space, Some(nickname)).await.unwrap();
        self.goes_on(c).await;
        assert_eq!(c.names_of(&self.id).await, everywhere(nickname));
    }
}

fn joins(knobs: &Knobs) -> u32 {
    knobs.joins_tried.swap(0, Ordering::SeqCst)
}

/// The phone finds the rooms missing in the server's list. The app joins
/// them once more, also after a restart in between, and nothing of all that
/// shows, for the user or for the others. The nickname is back as well,
/// which the server has lost too.
#[tokio::test]
async fn the_app_comes_back_by_itself() {
    for (mode, closed) in [("open", false), ("open", true), ("approval", false), ("approval", true)] {
        let c = Community::new(mode).await;
        let (mut alice, knobs) = c.guest("alice").await;
        alice.is_called(&c, NICKNAME).await;
        let before = without_warning(alice.view(&c));
        c.is_lost_to(&alice);
        let owner = c.owner_app().await;
        let missed = send_text(&owner, c.room("general"), "周六见").await;

        assert_eq!(alice.comes_back(&c, ROOM_LIST_INTERVAL).await, []);
        assert_eq!(without_warning(alice.view(&c)), before);
        if closed {
            alice = alice.restart_flaky(&c, &knobs).await;
            alice.engine.begin().await.unwrap();
            assert_eq!(without_warning(alice.view(&c)), before);
        }
        assert_eq!(joins(&knobs), 0);
        alice.goes_on(&c).await;
        assert_eq!(joins(&knobs), ROOMS, "{mode}");
        assert_eq!(without_warning(alice.view(&c)), before, "{mode}");
        assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
        alice.says(c.room("general")).await.unwrap();
        let encrypted = mode != "open";
        assert_eq!(readable(&alice, c.room("general"), &missed).await, encrypted);
        alice.settle().await;

        // From now on nothing is missing.
        assert_eq!(alice.comes_back(&c, ROOM_LIST_INTERVAL).await, []);
        alice.goes_on(&c).await;
        assert_eq!(joins(&knobs), 0);
        // A new phone knows the nickname as well.
        let phone = c.member("alice").await;
        phone.settle().await;
        assert_eq!(phone.view(&c).nickname.as_deref(), Some(NICKNAME));
    }
}

/// The backup is older than one channel only. The community is there, so
/// nobody has to ask what became of it.
#[tokio::test]
async fn the_app_comes_back_into_a_channel_alone() {
    for closed in [false, true] {
        let c = Community::new("approval").await;
        let (mut alice, knobs) = c.guest("alice").await;
        let before = without_warning(alice.view(&c));
        let chat = c.room("general");
        c.server.lose_room(chat, &alice.id).unwrap();
        assert_eq!(alice.comes_back(&c, ROOM_LIST_INTERVAL).await, []);
        if closed {
            alice = alice.restart_flaky(&c, &knobs).await;
            alice.engine.begin().await.unwrap();
        }
        alice.engine.tick().await.unwrap();
        assert_eq!((joins(&knobs), c.script.questions()), (1, 0));
        assert_eq!(alice.engine.next_deadline(), None);
        alice.settle().await;
        assert_eq!(without_warning(alice.view(&c)), before);
        alice.says(chat).await.unwrap();
    }
}

/// Into a channel that the account was not in, nobody brings it, nor into
/// those of a community that is over.
#[tokio::test]
async fn the_app_goes_nowhere_else() {
    let c = Community::new("approval").await;
    let (alice, knobs) = c.guest("alice").await;
    let chat = c.room("general");
    alice.engine.leave(&c.space).await.unwrap();
    alice.settle().await;
    let room_id = chat.clone();
    assert_eq!(alice.engine.handle(&SyncItem::Gone { room_id }).await.unwrap(), []);
    alice.goes_on(&c).await;

    let (bob, _) = c.guest("bob").await;
    let marker = StateEvent::new(events::DISSOLVED, json!({ "v": 1, "dissolved_ts": 5 }));
    c.service.send_state(&c.space, marker).await.unwrap();
    bob.settle().await;
    c.server.delete_room(chat).unwrap();
    bob.comes_back(&c, ROOM_LIST_INTERVAL).await;
    bob.goes_on(&c).await;
    assert_eq!(joins(&knobs), 0);
    assert_eq!(bob.engine.next_deadline(), None);
}

/// The account got out of the community on another phone, or somebody took
/// it out, before the app came back into a channel. The sync says so. Into
/// what somebody invites it to again only the user brings it.
#[tokio::test]
async fn whoever_is_out_by_now_stays_out() {
    for (left, invited) in [(true, false), (false, false), (false, true)] {
        let c = Community::new("approval").await;
        let (alice, knobs) = c.guest("alice").await;
        if invited {
            c.is_lost_to(&alice);
        } else {
            c.server.lose_room(c.room("general"), &alice.id).unwrap();
        }
        alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        if left {
            alice.client.leave(&c.space).await.unwrap();
        } else {
            c.owner.kick(&c.space, &alice.id, None).await.unwrap();
        }
        if invited {
            c.owner.invite(&c.space, &alice.id).await.unwrap();
        }
        alice.settle().await;
        let after = alice.view(&c);
        let state = match (left, invited) {
            (true, _) => CommunityState::Left,
            (_, true) => CommunityState::Invited,
            _ => CommunityState::Removed { by_operator: false },
        };
        assert_eq!(after.state, state);
        assert_eq!(alice.engine.next_deadline(), None);
        alice.engine.tick().await.unwrap();
        assert_eq!((joins(&knobs), alice.view(&c)), (0, after));
        assert_eq!(knobs.accepted_via.lock().unwrap().len(), ROOMS as usize);
    }
}

/// Somebody else wrote there meanwhile, and the server found out by itself.
#[tokio::test]
async fn the_app_does_nothing_where_the_server_was_faster() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    let before = alice.view(&c);
    c.is_lost_to(&alice);
    alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
    for room in std::iter::once(&c.space).chain(c.rooms.values()) {
        alice.client.join_via(room, &[ELSEWHERE.to_owned()]).await.unwrap();
    }
    assert_eq!(joins(&knobs), ROOMS);
    alice.settle().await;
    for alice in [&alice, &alice.restart_flaky(&c, &knobs).await] {
        alice.engine.begin().await.unwrap();
        alice.goes_on(&c).await;
        assert_eq!(joins(&knobs), 0);
        assert_eq!(alice.view(&c), before);
    }
}

/// The same while the app asks what became of the community. What it hears
/// then is out of date.
#[tokio::test]
async fn the_app_forgets_the_question_when_the_server_was_faster() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    let before = alice.view(&c);
    c.is_lost_to(&alice);
    alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
    c.modules.add_community_elsewhere(&c.elsewhere(), None);
    c.script.stuck.store(true, Ordering::SeqCst);
    let mut tick = Box::pin(alice.engine.tick());
    while c.script.questions() == 0 {
        assert!(futures::poll!(tick.as_mut()).is_pending());
    }
    for room in std::iter::once(&c.space).chain(c.rooms.values()) {
        alice.client.join_via(room, &[ELSEWHERE.to_owned()]).await.unwrap();
    }
    assert_eq!(joins(&knobs), ROOMS);
    alice.settle().await;
    c.script.stuck.store(false, Ordering::SeqCst);
    tick.await.unwrap();
    assert_eq!(alice.view(&c), before);
    assert_eq!((joins(&knobs), alice.engine.next_deadline()), (0, None));
}

/// The community's server cannot be reached, or not any more when the app
/// joins. The app tries less and less often, and shows everything as before.
/// Whoever writes something meanwhile does not wait for the next time.
#[tokio::test]
async fn the_app_tries_until_somebody_answers() {
    for (answered, user_acts) in [(false, false), (false, true), (true, false)] {
        let c = Community::new("open").await;
        let (alice, knobs) = c.guest("alice").await;
        let before = alice.view(&c);
        c.is_lost_to(&alice);
        alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        c.modules.set_server_answers(ELSEWHERE, answered);
        knobs.joins_unanswered.store(true, Ordering::SeqCst);
        for minutes in [1, 2, 4, 8] {
            assert_eq!(alice.engine.tick().await.unwrap(), []);
            assert_eq!(joins(&knobs), u32::from(answered), "nothing works without the space");
            assert_eq!(alice.view(&c), before);
            let next = c.clock.now().saturating_add(Duration::from_secs(minutes * 60));
            assert_eq!(alice.engine.next_deadline(), Some(next));
            c.clock.set(next.saturating_sub(Duration::from_millis(1)));
            alice.engine.tick().await.unwrap();
            assert_eq!(joins(&knobs), 0, "not yet");
            c.clock.set(next);
        }
        let chat = c.room("general");
        if user_acts {
            alice.engine.tick().await.unwrap();
            assert!(alice.engine.next_deadline() > Some(c.clock.now()));
            let failed = alice.engine.come_back(chat).await.unwrap_err();
            assert_eq!(failed.kind, ErrorKind::Unavailable);
        }
        c.modules.set_server_answers(ELSEWHERE, true);
        knobs.joins_unanswered.store(false, Ordering::SeqCst);
        if user_acts {
            assert!(alice.engine.come_back(chat).await.unwrap());
            alice.says(chat).await.unwrap();
        }
        alice.goes_on(&c).await;
        assert_eq!(alice.view(&c), before);
        alice.says(chat).await.unwrap();
        assert_eq!(alice.engine.next_deadline(), None);
    }
}

/// What the app went through with one loss does not count for the next.
#[tokio::test]
async fn each_loss_begins_with_a_short_wait() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    let chat = c.room("general");
    let fails = async |waits: &[u64]| {
        c.server.lose_room(chat, &alice.id).unwrap();
        alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        knobs.joins_unanswered.store(true, Ordering::SeqCst);
        for minutes in waits {
            alice.engine.tick().await.unwrap();
            let next = c.clock.now().saturating_add(Duration::from_secs(minutes * 60));
            assert_eq!(alice.engine.next_deadline(), Some(next));
            c.clock.set(next);
        }
        knobs.joins_unanswered.store(false, Ordering::SeqCst);
    };
    fails(&[1, 2, 4, 8, 16, 32, 64, 128]).await;
    // The server finds the room by itself.
    alice.client.join_via(chat, &[ELSEWHERE.to_owned()]).await.unwrap();
    alice.settle().await;
    fails(&[1, 2]).await;
}

/// A channel that nobody lets the account into does not keep it from the
/// others, unless there is no network at all.
#[tokio::test]
async fn a_channel_that_does_not_answer_waits_its_turn() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    for key in ["general", "talk"] {
        c.server.lose_room(c.room(key), &alice.id).unwrap();
    }
    alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    alice.engine.tick().await.unwrap();
    assert_eq!(joins(&knobs), 1);
    let minute = |minutes: u64| c.clock.now().saturating_add(Duration::from_secs(minutes * 60));
    assert_eq!(alice.engine.next_deadline(), Some(minute(1)));

    // Listed, and gone all the same: the reconciler will take it out.
    c.server.delete_room(c.room("talk")).unwrap();
    c.clock.set(minute(1));
    for minutes in [1, 2, 4] {
        alice.engine.tick().await.unwrap();
        alice.settle().await;
        assert_eq!(alice.engine.next_deadline(), Some(minute(minutes)));
        alice.says(c.room("general")).await.unwrap();
        c.clock.set(minute(minutes));
    }
    assert_eq!(joins(&knobs), 2 + 1 + 1);
}

/// The community gave up a channel meanwhile, and its room is gone everywhere.
/// To whoever wants to join, that looks like servers that do not answer. It
/// holds up no other channel, and the app does not try for ever.
#[tokio::test]
async fn a_channel_that_was_given_up_holds_up_no_other() {
    for key in CHANNELS.map(|(key, ..)| key) {
        let mut c = Community::new("open").await;
        let (alice, knobs) = c.guest("alice").await;
        c.is_lost_to(&alice);
        let given_up = c.rooms.remove(key).unwrap();
        c.write_status(&[]).await;
        c.server.delete_room(&given_up).unwrap();
        alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        alice.goes_on(&c).await;
        assert_eq!(joins(&knobs), ROOMS, "{key}");
        for left in c.rooms.keys() {
            assert_eq!(alice.access(&c, left), full(), "{key}: {left}");
            alice.says(c.room(left)).await.unwrap();
        }
        while let Some(at) = alice.engine.next_deadline() {
            c.clock.set(at);
            alice.goes_on(&c).await;
        }
        let later = alice.restart_flaky(&c, &knobs).await;
        later.engine.begin().await.unwrap();
        assert_eq!((joins(&knobs), later.engine.next_deadline()), (0, None), "{key}");
    }
}

/// The member writes before the phone has found anything missing. The server
/// refuses it, and the app joins the space and that channel once more.
#[tokio::test]
async fn who_writes_first_comes_back() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    alice.is_called(&c, NICKNAME).await;
    let before = alice.view(&c);
    c.clock.advance(Duration::from_secs(60));
    c.is_lost_to(&alice);
    let chat = c.room("general");
    assert_eq!(alice.settle().await, []);
    assert_eq!(alice.says(chat).await.unwrap_err().kind, ErrorKind::Forbidden);
    assert!(alice.engine.come_back(chat).await.unwrap());
    alice.says(chat).await.unwrap();
    assert_eq!(joins(&knobs), 2);
    alice.settle().await;
    alice.goes_on(&c).await;
    assert_eq!(alice.view(&c), before);
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));

    // Of the other channels the phone hears with the next comparison.
    alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
    alice.goes_on(&c).await;
    assert_eq!(joins(&knobs), ROOMS - 2);
    assert_eq!(alice.view(&c), before);
}

/// Several messages can be refused at once. The member comes back once, and
/// all of them hear of it.
#[tokio::test]
async fn the_member_comes_back_once_for_all() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    c.is_lost_to(&alice);
    let chat = c.room("general");
    let back = futures::future::join_all((0..3).map(|_| alice.engine.come_back(chat))).await;
    assert!(back.into_iter().all(|back| back.unwrap()));
    assert_eq!(joins(&knobs), 2);

    // Once the sync has brought the new join, the server is asked again.
    alice.settle().await;
    assert!(!alice.engine.come_back(chat).await.unwrap());
    c.server.lose_room(chat, &alice.id).unwrap();
    // It may ask to wait.
    knobs.joins_limited.store(2, Ordering::SeqCst);
    assert!(with_time(&c.clock, alice.engine.come_back(chat)).await.unwrap());
}

/// What a server refuses in a room that it knows stays refused: the app does
/// not even try to join, least of all when somebody removed or banned the
/// member and this phone has not heard of it yet.
#[tokio::test]
async fn a_refusal_for_another_reason_stands() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    let chat = c.room("general");
    assert!(!alice.engine.come_back(chat).await.unwrap());

    c.owner.kick(&c.space, &alice.id, None).await.unwrap();
    c.service.kick(chat, &alice.id, None).await.unwrap();
    assert!(!alice.engine.come_back(chat).await.unwrap());
    alice.settle().await;
    assert!(!alice.engine.come_back(chat).await.unwrap());
    assert_eq!(joins(&knobs), 0);

    alice.engine.join(c.elsewhere()).await.unwrap();
    alice.settle().await;
    c.owner.ban(&c.space, &alice.id, None).await.unwrap();
    joins(&knobs);
    assert!(!alice.engine.come_back(&c.space).await.unwrap());
    // Nor is a room of no community any of the engine's business.
    assert!(!alice.engine.come_back(&RoomId::new("!other")).await.unwrap());
    assert_eq!(joins(&knobs), 0);

    // No sync has brought bob's join yet: there is nothing to ask for.
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    joins(&knobs);
    assert!(!bob.engine.come_back(&c.space).await.unwrap());
    assert_eq!(joins(&knobs), 0);
}

/// Whoever is suspended by their server's operator joins nothing. The
/// community has not said a word about that: everything shows as before, and
/// the app tries again.
#[tokio::test]
async fn a_suspended_member_comes_back_later() {
    let c = Community::new("approval").await;
    let (alice, knobs) = c.guest("alice").await;
    let (before, chat) = (without_warning(alice.view(&c)), c.room("general"));
    c.is_lost_to(&alice);
    c.server.set_suspended(&alice.id, true);
    alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
    alice.engine.tick().await.unwrap();
    assert!(alice.engine.come_back(chat).await.unwrap_err().is_suspended());
    assert_eq!(joins(&knobs), 2, "nothing works without the space");
    assert_eq!(without_warning(alice.view(&c)), before);

    c.server.set_suspended(&alice.id, false);
    let next = alice.engine.next_deadline().expect("it tries again");
    c.clock.set(next);
    alice.goes_on(&c).await;
    assert_eq!(without_warning(alice.view(&c)), before);
    alice.says(chat).await.unwrap();
}

/// The community has removed the member while their server did not know it,
/// and does not take them back. No sync will ever say so.
#[tokio::test]
async fn who_is_no_member_any_more_shows_as_out() {
    for writes in [false, true] {
        let c = Community::new("approval").await;
        let (alice, knobs) = c.guest("alice").await;
        c.is_lost_to(&alice);
        c.owner.kick(&c.space, &alice.id, None).await.unwrap();
        if writes {
            assert!(!alice.engine.come_back(c.room("general")).await.unwrap());
        } else {
            alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        }
        let updates = alice.engine.tick().await.unwrap();
        assert_eq!(updates, [Update::Changed(c.space.clone())]);
        assert_eq!(joins(&knobs), 1);
        let after = without_warning(alice.view(&c));
        assert_eq!(after.state, CommunityState::Left);
        if !writes {
            let mut channels = after.channels.iter();
            assert!(channels.all(|channel| channel.access == ChannelAccess::NotJoined));
        }
        let later = alice.restart_flaky(&c, &knobs).await;
        later.engine.begin().await.unwrap();
        later.goes_on(&c).await;
        assert_eq!(later.view(&c), after);
        for app in [&alice, &later] {
            assert!(!app.engine.come_back(c.room("general")).await.unwrap());
        }
        assert_eq!(joins(&knobs), 0);
    }
}

/// The same with a channel alone.
#[tokio::test]
async fn who_is_out_of_a_channel_shows_as_out_of_it() {
    let c = Community::new("approval").await;
    let (alice, _) = c.guest("alice").await;
    let chat = c.room("general");
    c.server.lose_room(chat, &alice.id).unwrap();
    c.service.ban(chat, &alice.id, None).await.unwrap();
    for _ in 0..2 {
        assert!(!alice.engine.come_back(chat).await.unwrap());
    }
    assert_eq!(alice.view(&c).state, CommunityState::Member);
    assert_eq!(alice.access(&c, "general"), ChannelAccess::NotJoined);
    assert_eq!(alice.access(&c, "announcements"), full());
}

/// Without the network the app learns nothing, and changes nothing: whoever
/// asked can ask again.
#[tokio::test]
async fn it_works_once_there_is_a_network() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.guest("alice").await;
    alice.is_called(&c, NICKNAME).await;
    let before = alice.view(&c);
    c.is_lost_to(&alice);
    let chat = c.room("general");
    let fails = async |room: &RoomId| {
        let failed = alice.engine.come_back(room).await.unwrap_err();
        assert_eq!(failed.kind, ErrorKind::Network);
        assert_eq!(alice.view(&c), before);
    };
    knobs.messages_unreadable.store(true, Ordering::SeqCst);
    fails(chat).await;
    knobs.messages_unreadable.store(false, Ordering::SeqCst);
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    fails(chat).await;
    knobs.account_data_offline.store(false, Ordering::SeqCst);
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    fails(chat).await;
    assert!(alice.engine.come_back(&c.space).await.unwrap());
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    fails(chat).await;
    // The nickname went ahead with the space.
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    assert!(alice.engine.come_back(chat).await.unwrap());
    knobs.account_data_offline.store(false, Ordering::SeqCst);
    alice.settle().await;
    alice.goes_on(&c).await;
    assert_eq!(alice.view(&c), before);
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
}

/// What an admin does goes through as well, whether or not the phone has
/// found the rooms missing.
#[tokio::test]
async fn what_an_admin_does_goes_through() {
    for found_missing in [false, true] {
        let c = Community::new("approval").await;
        let owner = c.owner_app().await;
        let (bob, carol) = (c.insider("bob").await, c.approved(&owner, "carol").await);
        let (dave, erin) = (c.member("dave").await, c.member("erin").await);
        let said = send_text(&owner, c.room("announcements"), "周六见").await;
        let is_lost = async || {
            owner.settle().await;
            c.is_lost_to(&owner);
            if found_missing {
                owner.comes_back(&c, ROOM_LIST_INTERVAL).await;
            }
        };
        is_lost().await;
        owner.engine.remove(&c.space, &bob.id, None).await.unwrap();
        assert_eq!(c.has(&bob).await, Some(Membership::Leave));
        is_lost().await;
        owner.engine.ban(&c.space, &carol.id, None).await.unwrap();
        assert_eq!(c.has(&carol).await, Some(Membership::Ban));
        is_lost().await;
        owner.engine.unban(&c.space, &carol.id).await.unwrap();
        assert_eq!(c.has(&carol).await, Some(Membership::Leave));
        dave.engine.apply(c.here(), None).await.unwrap();
        is_lost().await;
        owner.engine.reject(&c.space, &dave.id, None).await.unwrap();
        assert_eq!(c.has(&dave).await, Some(Membership::Leave));
        // Her server hears of an invitation taken back, not of a ban.
        c.server.make_remote_applicant(&erin.id);
        c.owner.invite(&c.space, &erin.id).await.unwrap();
        erin.settle().await;
        is_lost().await;
        owner.engine.ban(&c.space, &erin.id, None).await.unwrap();
        erin.settle().await;
        assert_eq!(erin.engine.view(&c.space), None);
        is_lost().await;
        applied(&c, &owner, Change::Name("读诗会".into())).await;
        assert_eq!(owner.view(&c).name, "读诗会");
        is_lost().await;
        let other = owner.engine.pin(&c.space, &EventId::new("$other"), false).await;
        assert_eq!(other.unwrap_err().code, codes::NOT_FOUND);
        is_lost().await;
        owner.engine.pin(&c.space, &said, false).await.unwrap();
        owner.settle().await;
        let pinned = owner.engine.pinned(&c.space).await.unwrap();
        assert_eq!(pinned, std::slice::from_ref(&said));
        is_lost().await;
        owner.engine.unpin(&c.space, &said).await.unwrap();
        owner.settle().await;
        assert_eq!(owner.engine.pinned(&c.space).await.unwrap(), []);
    }
}

/// Whoever an admin lets in gets into the space and every channel, with the
/// messages from before or without them.
#[tokio::test]
async fn whom_an_admin_invites_gets_in_everywhere() {
    for (found_missing, history) in [(false, false), (false, true), (true, false), (true, true)] {
        let c = Community::new("approval").await;
        if !history {
            c.show_settings(settings_without_history()).await;
        }
        let owner = c.owner_app().await;
        let carol = c.cross_signed_member("carol").await;
        c.is_lost_to(&owner);
        if found_missing {
            owner.comes_back(&c, ROOM_LIST_INTERVAL).await;
        }
        owner.engine.invite(&c.space, &carol.id, &()).await.unwrap();
        for room in std::iter::once(&c.space).chain(c.rooms.values()) {
            let there = membership_in(&c.service, room, &carol.id).await;
            assert_eq!(
                there,
                Some(Membership::Invite),
                "missing: {found_missing}, history: {history}"
            );
        }
    }
}

/// An admin who is none any more comes back, and may still not do it.
#[tokio::test]
async fn whoever_comes_back_may_do_no_more_than_before() {
    let c = Community::new("open").await;
    let (admin, bob) = (c.admin_app("alice").await, c.joined("bob").await);
    admin.settle().await;
    c.is_lost_to(&admin);
    let nobody = StateEvent::new(
        "m.room.power_levels",
        json!({ "users": { user("usir-service").as_str(): 100 } }),
    );
    c.service.send_state(&c.space, nobody).await.unwrap();
    let refused = admin.engine.remove(&c.space, &bob.id, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    assert_eq!(c.has(&bob).await, Some(Membership::Join));
    admin.says(c.room("general")).await.unwrap_err();
}

/// A member can leave a community that their server has lost, and everybody
/// hears of it. The server alone would say that it worked, and nobody would.
#[tokio::test]
async fn a_member_can_leave() {
    for found_missing in [false, true] {
        let c = Community::new("approval").await;
        let (alice, knobs) = c.guest("alice").await;
        let is_lost = async |member: &Member| {
            c.is_lost_to(member);
            if found_missing {
                member.comes_back(&c, ROOM_LIST_INTERVAL).await;
            }
        };
        is_lost(&alice).await;
        // Without a network the member stays.
        knobs.joins_to_fail.store(1, Ordering::SeqCst);
        let failed = alice.engine.leave(&c.space).await.unwrap_err();
        assert_eq!(failed.kind, ErrorKind::Network);
        assert_eq!(alice.view(&c).state, CommunityState::Member);
        alice.engine.leave(&c.space).await.unwrap();
        assert_eq!(c.has(&alice).await, Some(Membership::Leave));
        assert_eq!(alice.view(&c).state, CommunityState::Left);
        alice.settle().await;
        assert_eq!(alice.view(&c).state, CommunityState::Left);
        assert_eq!(alice.engine.next_deadline(), None);

        // Somebody was removed meanwhile.
        let (bob, _) = c.guest("bob").await;
        is_lost(&bob).await;
        c.owner.kick(&c.space, &bob.id, None).await.unwrap();
        bob.engine.leave(&c.space).await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Left);
        assert_eq!(bob.engine.next_deadline(), None);
        // He applies again, and thinks better of it on another phone.
        bob.engine.apply(c.elsewhere(), None).await.unwrap();
        bob.settle().await;
        assert_eq!(bob.view(&c).state, CommunityState::Applied);
        bob.client.leave(&c.space).await.unwrap();
        bob.settle().await;
        assert_eq!(bob.view(&c).state, CommunityState::Left);

        // The community's server does not answer. Nobody has to wait for it.
        let (carol, knobs) = c.guest("carol").await;
        is_lost(&carol).await;
        knobs.joins_unanswered.store(true, Ordering::SeqCst);
        carol.engine.leave(&c.space).await.unwrap();
        assert_eq!(carol.view(&c).state, CommunityState::Left);
        assert_eq!(carol.engine.next_deadline(), None);
        carol.engine.tick().await.unwrap();
        assert_eq!(joins(&knobs), 1);
    }
}

/// On the account's own server nobody else has the account for a member. An
/// open community lets it in again; for another one the user has to apply.
#[tokio::test]
async fn a_community_of_the_same_server_begins_anew() {
    for (mode, state) in [("open", CommunityState::Member), ("approval", CommunityState::Left)] {
        let c = Community::new(mode).await;
        let alice = c.member("alice").await;
        if mode == "open" {
            alice.engine.join(c.here()).await.unwrap();
            c.reconcile_join(&alice.id);
        } else {
            alice.engine.apply(c.here(), None).await.unwrap();
            for room in std::iter::once(&c.space).chain(c.rooms.values()) {
                c.owner.invite(room, &alice.id).await.unwrap();
                alice.settle().await;
            }
        }
        alice.settle().await;
        c.is_lost_to(&alice);
        for room in std::iter::once(&c.space).chain(c.rooms.values()) {
            c.service.kick(room, &alice.id, None).await.unwrap();
        }
        alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        alice.engine.tick().await.unwrap();
        alice.settle().await;
        assert_eq!(alice.view(&c).state, state, "{mode}");
    }
}
