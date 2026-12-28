// SPDX-License-Identifier: AGPL-3.0-only

//! The nickname of the account in each community. The fake server fills
//! the global name in when an account joins a room, and writes it into every
//! room when it changes, as Synapse does.

use usir_types::matrix::RoomProfile;

use super::*;

/// The global name of the accounts of these tests, and a nickname.
const GLOBAL: &str = "爱丽丝";
const NICKNAME: &str = "书虫";

/// The names of an account in the space and the [`CHANNELS`] of a
/// community; empty where it has none or is not in.
pub(super) type Names = [String; 5];

pub(super) fn everywhere(name: &str) -> Names {
    [const { String::new() }; 5].map(|_| name.to_owned())
}

/// The space alone shows `space`, the channels `channels`.
fn names(space: &str, channels: &str) -> Names {
    let mut names = everywhere(channels);
    names[0] = space.to_owned();
    names
}

impl Community {
    /// `localpart` with a global name, joined and in every channel.
    pub(super) async fn named_member(&self, localpart: &str) -> (Member, Knobs) {
        self.server.logged_in_client(localpart).await;
        self.server.set_global_name(&user(localpart), Some(GLOBAL)).unwrap();
        let (member, knobs) = self.flaky_member(localpart).await;
        member.engine.join(self.here()).await.unwrap();
        self.reconcile_join(&member.id);
        member.settle().await;
        assert_eq!(self.names_of(&member.id).await, everywhere(GLOBAL));
        assert_eq!(member.engine.next_deadline(), None);
        (member, knobs)
    }

    /// Another phone of the same account, after its first sync.
    pub(super) async fn other_phone(&self, member: &Member) -> (Member, Knobs) {
        let (phone, knobs) = self.flaky_member(member.id.localpart().unwrap()).await;
        phone.settle().await;
        (phone, knobs)
    }

    /// What the server shows of `user` in the community's rooms.
    pub(super) async fn names_of(&self, user: &UserId) -> Names {
        let mut names = everywhere("");
        let rooms = std::iter::once(&self.space).chain(CHANNELS.iter().map(|(key, ..)| self.room(key)));
        for (name, room) in names.iter_mut().zip(rooms) {
            let state = self.service.room_state(room).await.unwrap();
            let own = |e: &&RoomEvent| e.event_type == "m.room.member" && e.state_key.as_deref() == Some(user.as_str());
            let Some(event) = state.iter().find(own) else {
                continue;
            };
            if event.content["membership"] == "join" {
                *name = event.content["displayname"].as_str().unwrap_or_default().to_owned();
            }
        }
        names
    }

    fn global_name(&self, member: &Member, name: &str) {
        self.server.set_global_name(&member.id, Some(name)).unwrap();
    }
}

impl Member {
    pub(super) async fn set_nickname(&self, c: &Community, nickname: Option<&str>) -> usir_types::Result<()> {
        let updates = self.engine.set_nickname(&c.space, nickname).await?;
        assert_eq!(updates, [Update::Changed(c.space.clone())]);
        Ok(())
    }

    fn nickname(&self, c: &Community) -> Option<String> {
        self.view(c).nickname
    }

    /// Waits until the engine wants to do something, and lets it. How long
    /// that was.
    pub(super) async fn at_the_deadline(&self, c: &Community) -> Duration {
        let now = c.clock.now();
        let at = self.engine.next_deadline().expect("something to do");
        let wait = at.saturating_duration_since(now);
        c.clock.advance(wait);
        self.engine.tick().await.unwrap();
        self.settle().await;
        wait
    }
}

impl Knobs {
    /// How often the device set a name in a room since the last call.
    fn names_set(&self) -> usize {
        std::mem::take(&mut *self.names_set.lock().unwrap()).len()
    }
}

/// Whether a device waits as long as it does the first time before it
/// corrects what it did not cause.
fn soon(wait: Duration) -> bool {
    (Duration::from_secs(2)..=Duration::from_secs(10)).contains(&wait)
}

/// R04-18: the same account has another name in each community, for all
/// others in the space and in every channel. Its global profile stays.
#[tokio::test]
async fn each_community_has_a_nickname_of_its_own() {
    let c = Community::new("open").await;
    let other = Community::by("other-service", c.server.clone(), c.clock.clone(), "open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.engine.join(other.here()).await.unwrap();
    other.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.nickname(&c), None);

    alice.set_nickname(&c, Some("  书虫 ")).await.unwrap();
    // The space shows it at once, and with it the member list.
    assert_eq!(alice.nickname(&c).as_deref(), Some(NICKNAME));
    assert_eq!(c.names_of(&alice.id).await, names(NICKNAME, GLOBAL));
    assert_eq!(alice.engine.next_deadline(), Some(c.clock.now()));
    assert_eq!(alice.at_the_deadline(&c).await, Duration::ZERO);
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    assert_eq!(knobs.names_set(), 5);
    assert_eq!(alice.engine.next_deadline(), None);

    assert_eq!(other.names_of(&alice.id).await, everywhere(GLOBAL));
    assert_eq!(alice.nickname(&other), None);
    alice.set_nickname(&other, Some("老王")).await.unwrap();
    alice.at_the_deadline(&c).await;
    assert_eq!(other.names_of(&alice.id).await, everywhere("老王"));
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    let third = Community::by("third-service", c.server.clone(), c.clock.clone(), "open").await;
    alice.engine.join(third.here()).await.unwrap();
    assert_eq!(third.names_of(&alice.id).await[0], GLOBAL);

    let owner = c.owner_app().await;
    let listed = owner.engine.members(&c.space).unwrap();
    assert!(listed.iter().any(|m| m.display_name.as_deref() == Some(NICKNAME)));

    // Another name and back, before a sync has shown the other one.
    for name in ["书生", NICKNAME] {
        alice.set_nickname(&c, Some(name)).await.unwrap();
        alice.engine.tick().await.unwrap();
        assert_eq!(c.names_of(&alice.id).await, everywhere(name));
    }
}

/// The account keeps the nickname, so its other devices know it, also one
/// that is new, and leave the rooms to the one that set it.
#[tokio::test]
async fn every_device_knows_the_nickname() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    let (phone, knobs) = c.other_phone(&alice).await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;

    assert_eq!(phone.nickname(&c), None);
    assert!(changed(&phone.settle().await, &c.space));
    assert_eq!(phone.nickname(&c).as_deref(), Some(NICKNAME));
    assert!(soon(phone.at_the_deadline(&c).await));
    let (new_phone, new_knobs) = c.other_phone(&alice).await;
    assert_eq!(new_phone.nickname(&c).as_deref(), Some(NICKNAME));
    assert!(soon(new_phone.at_the_deadline(&c).await));
    assert_eq!((knobs.names_set(), new_knobs.names_set()), (0, 0));

    let kept = alice.client.room_account_data(&c.space, events::PROFILE).await.unwrap();
    assert_eq!(kept, Some(json!({ "v": 1, "displayname": NICKNAME })));
    let tags = json!({ "tags": { "m.favourite": {} } });
    alice
        .client
        .set_room_account_data(&c.space, "m.tag", tags)
        .await
        .unwrap();
    alice.settle().await;
    assert_eq!(alice.nickname(&c).as_deref(), Some(NICKNAME));
}

/// No sync brings a nickname a second time, so each device keeps it at
/// once: what the user set here as well as what comes from another device,
/// also before that one showed it in a room.
#[tokio::test]
async fn a_restart_does_not_lose_the_nickname() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    let restarted = alice.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(restarted.nickname(&c).as_deref(), Some(NICKNAME));
    restarted.settle().await;

    let elsewhere = json!({ "v": 1, "displayname": "书生" });
    let client = &restarted.client;
    client
        .set_room_account_data(&c.space, events::PROFILE, elsewhere)
        .await
        .unwrap();
    restarted.settle().await;
    let again = restarted.restart_flaky(&c, &knobs).await;
    again.engine.begin().await.unwrap();
    assert_eq!(again.nickname(&c).as_deref(), Some("书生"));
}

/// A device that knows how the account shows, and has seen to it, does not
/// ask the server again after every restart.
#[tokio::test]
async fn a_restart_asks_for_nothing_this_device_knows() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.flaky_member("alice").await;
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    // It learns on the second try that there is no nickname.
    knobs.account_data_offline.store(false, Ordering::SeqCst);
    alice.at_the_deadline(&c).await;
    for nickname in [None, Some(NICKNAME)] {
        if nickname.is_some() {
            alice.set_nickname(&c, nickname).await.unwrap();
            // Then it stops, before a sync says that the rooms show it.
            alice.engine.tick().await.unwrap();
        }
        knobs.account_data_offline.store(true, Ordering::SeqCst);
        let restarted = alice.restart_flaky(&c, &knobs).await;
        restarted.engine.begin().await.unwrap();
        restarted.settle().await;
        if nickname.is_some() {
            restarted.at_the_deadline(&c).await;
        }
        assert_eq!(restarted.engine.next_deadline(), None, "{nickname:?}");
        knobs.account_data_offline.store(false, Ordering::SeqCst);
    }
}

/// Changing the global name writes it into every room. Where the account
/// has a nickname one of its devices puts that back; elsewhere the new name
/// stays.
#[tokio::test]
async fn a_new_global_name_does_not_replace_the_nickname_for_long() {
    let c = Community::new("open").await;
    let other = Community::by("other-service", c.server.clone(), c.clock.clone(), "open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.engine.join(other.here()).await.unwrap();
    other.reconcile_join(&alice.id);
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    let (phone, phone_knobs) = c.other_phone(&alice).await;
    phone.at_the_deadline(&c).await;
    assert_eq!(phone.engine.next_deadline(), None);
    knobs.names_set();

    c.global_name(&alice, "爱丽丝二");
    alice.settle().await;
    phone.settle().await;
    alice.engine.tick().await.unwrap();
    assert_eq!(c.names_of(&alice.id).await, everywhere("爱丽丝二"), "not at once");
    // Both see it, the first to come does it, the other finds it done.
    assert!(soon(alice.at_the_deadline(&c).await));
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    assert_eq!(other.names_of(&alice.id).await, everywhere("爱丽丝二"));
    phone.settle().await;
    c.clock.advance(Duration::from_secs(10));
    phone.engine.tick().await.unwrap();
    assert_eq!((knobs.names_set(), phone_knobs.names_set()), (5, 0));
    assert_eq!(alice.engine.next_deadline(), None);
    assert_eq!(phone.engine.next_deadline(), None);
}

/// Taking the nickname away gives the rooms back to the global profile:
/// also when the device that did it was gone before it came to them, or
/// another one was still at the nickname. Another name than that stays.
#[tokio::test]
async fn without_a_nickname_the_global_name_shows() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    let (phone, phone_knobs) = c.other_phone(&alice).await;
    alice.set_nickname(&c, None).await.unwrap();
    assert_eq!(alice.nickname(&c), None);
    assert_eq!(c.names_of(&alice.id).await, names(GLOBAL, NICKNAME));
    drop(alice);

    let other_name = RoomProfile {
        displayname: Some("别的名字".to_owned()),
        ..RoomProfile::default()
    };
    let general = c.room("general");
    phone.client.set_own_room_profile(general, &other_name).await.unwrap();
    phone.settle().await;
    assert_eq!(phone.nickname(&c), None);
    let late = RoomProfile {
        displayname: Some(NICKNAME.to_owned()),
        ..RoomProfile::default()
    };
    phone.client.set_own_room_profile(&c.space, &late).await.unwrap();
    phone.settle().await;
    phone_knobs.names_set();
    assert!(soon(phone.at_the_deadline(&c).await));
    let mut shown = everywhere(GLOBAL);
    shown[1] = "别的名字".to_owned();
    assert_eq!(c.names_of(&phone.id).await, shown);
    assert_eq!(phone_knobs.names_set(), 4);
    assert_eq!(phone.engine.next_deadline(), None);

    // There is none to take away.
    phone.set_nickname(&c, None).await.unwrap();
    phone.at_the_deadline(&c).await;
    assert_eq!(phone_knobs.names_set(), 0);

    // Once it is done, a global name like the old nickname is no trace of it.
    c.global_name(&phone, NICKNAME);
    phone.settle().await;
    assert_eq!(phone.engine.next_deadline(), None);
    let restarted = phone.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    restarted.settle().await;
    assert_eq!(restarted.engine.next_deadline(), None);
}

/// A member who comes back, also with an app that knew nothing of the
/// nickname, and one whose nickname was changed meanwhile.
#[tokio::test]
async fn the_nickname_is_back_when_the_member_is() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    let (phone, _) = c.other_phone(&alice).await;
    alice.engine.leave(&c.space).await.unwrap();
    for room in c.rooms.values() {
        c.service.kick(room, &alice.id, None).await.unwrap_or_default();
    }
    alice.settle().await;
    phone.settle().await;
    let changed = json!({ "v": 1, "displayname": "新昵称" });
    let set = phone.client.set_room_account_data(&c.space, events::PROFILE, changed);
    set.await.unwrap();
    c.clock.advance(Duration::from_secs(60 * 60));
    knobs.names_set();

    // This device joins, so it need not wait for the others.
    alice.engine.join(c.here()).await.unwrap();
    assert_eq!(alice.nickname(&c).as_deref(), Some("新昵称"));
    assert_eq!(alice.at_the_deadline(&c).await, Duration::ZERO);
    assert_eq!(c.names_of(&alice.id).await, names("新昵称", ""));
    // The reconciler takes the name along from the space. An old one does not.
    for room in c.rooms.values() {
        c.server.force_join(room, &alice.id).unwrap();
    }
    assert_eq!(c.names_of(&alice.id).await, names("新昵称", GLOBAL));
    alice.settle().await;
    assert!(soon(alice.at_the_deadline(&c).await));
    assert_eq!(c.names_of(&alice.id).await, everywhere("新昵称"));
    assert_eq!(knobs.names_set(), 5);

    phone.settle().await;
    assert_eq!(phone.nickname(&c).as_deref(), Some("新昵称"));
}

/// Who took the nickname away and left before every room showed that comes
/// back with nothing to write.
#[tokio::test]
async fn a_nickname_taken_away_leaves_nothing_to_do_after_coming_back() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    alice.set_nickname(&c, None).await.unwrap();
    alice.engine.leave(&c.space).await.unwrap();
    alice.settle().await;
    alice.engine.tick().await.unwrap();
    knobs.names_set();
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    alice.at_the_deadline(&c).await;
    assert_eq!(alice.engine.next_deadline(), None);
    assert_eq!(knobs.names_set(), 0);
}

/// A new phone has the community from the backup, but only the server knows
/// how the account shows there. What the user changes before the phone has
/// heard that counts in every room all the same.
#[tokio::test]
async fn a_nickname_that_a_new_phone_has_not_heard_of_can_be_changed() {
    for nickname in [None, Some("新昵称")] {
        let c = Community::new("open").await;
        let (alice, _) = c.named_member("alice").await;
        let backup = alice.backup().await;
        alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
        alice.at_the_deadline(&c).await;
        assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));

        let phone = alice.new_phone(&c, backup).await;
        phone.set_nickname(&c, nickname).await.unwrap();
        // It cannot tell the channels yet from other rooms.
        phone.engine.tick().await.unwrap();
        let shown = nickname.unwrap_or(GLOBAL);
        assert_eq!(c.names_of(&alice.id).await, names(shown, NICKNAME));
        phone.does_the_rest(&c).await;
        assert_eq!(phone.nickname(&c).as_deref(), nickname);
        assert_eq!(c.names_of(&alice.id).await, everywhere(shown));
        assert_eq!(phone.engine.next_deadline(), None);
    }
}

/// The phone that took the nickname away can be gone for good before every
/// room shows that, or even the one before. The next one sees to the others.
#[tokio::test]
async fn the_next_phone_takes_the_nickname_out_of_the_other_rooms() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some("旧昵称")).await.unwrap();
    alice.at_the_deadline(&c).await;
    // The space and one channel show the next one, and the network is gone.
    knobs.names_until_offline.store(2, Ordering::SeqCst);
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    knobs.names_until_offline.store(1, Ordering::SeqCst);
    alice.set_nickname(&c, None).await.unwrap();
    let mut shown = names(GLOBAL, "旧昵称");
    shown[2] = NICKNAME.to_owned();
    assert_eq!(c.names_of(&alice.id).await, shown);

    let (phone, knobs) = c.other_phone(&alice).await;
    assert_eq!(phone.nickname(&c), None);
    assert!(soon(phone.at_the_deadline(&c).await));
    assert_eq!(c.names_of(&alice.id).await, everywhere(GLOBAL));
    assert_eq!(knobs.names_set(), 4);
    assert_eq!(phone.engine.next_deadline(), None);
}

/// Who took the nickname away and was out of the space for a moment, before
/// every room showed that and anybody took them out of the channels, still
/// has it there.
#[tokio::test]
async fn a_nickname_taken_away_goes_from_the_channels_the_member_stayed_in() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    alice.set_nickname(&c, None).await.unwrap();
    c.clock.advance(Duration::from_secs(1));
    alice.client.leave(&c.space).await.unwrap();
    c.clock.advance(Duration::from_secs(1));
    alice.client.join_via(&c.space, &[]).await.unwrap();
    alice.settle().await;
    assert_eq!(c.names_of(&alice.id).await, names(GLOBAL, NICKNAME));
    alice.at_the_deadline(&c).await;
    assert_eq!(c.names_of(&alice.id).await, everywhere(GLOBAL));
    assert_eq!(alice.engine.next_deadline(), None);
}

/// A device that cannot read the nickname when it joins asks again.
#[tokio::test]
async fn a_nickname_that_could_not_be_read_comes_later() {
    let c = Community::new("open").await;
    c.server.logged_in_client("erin").await;
    let (erin, knobs) = c.flaky_member("erin").await;
    let kept = json!({ "v": 1, "displayname": NICKNAME });
    erin.client
        .set_room_account_data(&c.space, events::PROFILE, kept)
        .await
        .unwrap();
    // What a sync brings before the join it does not bring again.
    erin.settle().await;
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    erin.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&erin.id);
    erin.settle().await;
    assert_eq!(erin.nickname(&c), None);

    knobs.account_data_offline.store(false, Ordering::SeqCst);
    let retry = c.clock.now().saturating_add(Duration::from_secs(60));
    assert_eq!(erin.engine.next_deadline(), Some(retry));
    c.clock.advance(Duration::from_secs(60));
    assert!(changed(&erin.engine.tick().await.unwrap(), &c.space));
    assert_eq!(erin.nickname(&c).as_deref(), Some(NICKNAME));
}

/// One room that shows something else is enough, also a channel that the
/// member was in before the community listed it.
#[tokio::test]
async fn a_room_alone_is_corrected() {
    let mut c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    alice.settle().await;
    let other = RoomProfile {
        displayname: Some("别的名字".to_owned()),
        ..RoomProfile::default()
    };
    for room in [&c.space, c.room("talk")] {
        alice.client.set_own_room_profile(room, &other).await.unwrap();
        alice.settle().await;
        alice.at_the_deadline(&c).await;
        assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
        alice.settle().await;
        assert_eq!(alice.engine.next_deadline(), None);
    }
    // What the others are called is up to them.
    c.named_member("bob").await;
    alice.settle().await;
    assert_eq!(alice.engine.next_deadline(), None);

    let new = c.create_channel("new").await;
    c.server.force_join(&new, &alice.id).unwrap();
    alice.settle().await;
    let mut channels = CHANNELS.to_vec();
    channels.push(("new", "新的", "chat", 9));
    let channels = StateEvent::new(events::CHANNELS, channel_list(&channels));
    c.owner.send_state(&c.space, channels).await.unwrap();
    c.write_status(&[]).await;
    alice.settle().await;
    knobs.names_set();
    alice.at_the_deadline(&c).await;
    let own = alice.client.state(&new, "m.room.member", alice.id.as_str()).await;
    assert_eq!(own.unwrap().unwrap()["displayname"], NICKNAME);
    // The others are none the worse for a new channel.
    assert_eq!(knobs.names_set(), 1);
}

/// What overwrote the nickname did so in more rooms than the device hears of.
/// One is enough for it to see to all of them, whichever it is: also when
/// the app closed in between, and when the account came into another channel
/// since, which says nothing about the others.
#[tokio::test]
async fn a_change_that_no_sync_brought_is_corrected_with_the_others() {
    let mut c = Community::new("open").await;
    let (mut alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    let new = c.create_channel("new").await;
    let mut channels = CHANNELS.to_vec();
    channels.push(("new", "新的", "chat", 9));
    let channels = StateEvent::new(events::CHANNELS, channel_list(&channels));
    c.owner.send_state(&c.space, channels).await.unwrap();
    c.write_status(&[]).await;
    alice.settle().await;
    let (space, talk) = (&c.space, c.room("talk"));
    for (n, (heard, meanwhile)) in [
        (space, "joined"),
        (talk, "nothing"),
        (talk, "closed"),
        (space, "offline, closed"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut missed = BTreeMap::new();
        for room in std::iter::once(space).chain(c.rooms.values()).filter(|r| *r != heard) {
            // The account is not in the new channel yet, the first time.
            let own = alice.client.state(room, "m.room.member", alice.id.as_str()).await;
            missed.extend(own.ok().flatten().map(|own| (room.clone(), own)));
        }
        *knobs.missed.lock().unwrap() = missed;
        let name = format!("爱丽丝{n}");
        c.global_name(&alice, &name);
        alice.settle().await;
        if meanwhile == "joined" {
            c.server.force_join(&new, &alice.id).unwrap();
            alice.settle().await;
        }
        if meanwhile.contains("offline") {
            knobs.names_until_offline.store(0, Ordering::SeqCst);
            alice.at_the_deadline(&c).await;
            knobs.names_until_offline.store(u32::MAX, Ordering::SeqCst);
        }
        if meanwhile.contains("closed") {
            alice = alice.restart_flaky(&c, &knobs).await;
            alice.engine.begin().await.unwrap();
        }
        assert_eq!(c.names_of(&alice.id).await, everywhere(&name));
        alice.at_the_deadline(&c).await;
        assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME), "{n}, {meanwhile}");
        knobs.missed.lock().unwrap().clear();
        assert_eq!(alice.engine.next_deadline(), None);
    }
}

/// The channels this device joins on its own, by an invitation or by the
/// join rule, show the nickname right after.
#[tokio::test]
async fn a_channel_the_app_joins_shows_the_nickname_at_once() {
    let mut c = Community::new("approval").await;
    c.server.logged_in_client("dave").await;
    c.server.set_global_name(&user("dave"), Some(GLOBAL)).unwrap();
    let dave = c.insider("dave").await;
    dave.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    dave.at_the_deadline(&c).await;
    assert_eq!(c.names_of(&dave.id).await, everywhere(NICKNAME));
    let mut listed = CHANNELS.to_vec();
    for key in ["new", "newer", "newest"] {
        let new = c.create_channel(key).await;
        listed.push((key, "新的", "chat", 9));
        let channels = StateEvent::new(events::CHANNELS, channel_list(&listed));
        c.owner.send_state(&c.space, channels).await.unwrap();
        c.write_status(&[]).await;
        c.owner.invite(&new, &dave.id).await.unwrap();
        dave.settle().await;
        assert_eq!(dave.access(&c, key), full());
        assert_eq!(dave.at_the_deadline(&c).await, Duration::ZERO);
        let own = dave.client.state(&new, "m.room.member", dave.id.as_str()).await;
        assert_eq!(own.unwrap().unwrap()["displayname"], NICKNAME);
    }
    // However often, that is not what makes a correction wait longer.
    c.global_name(&dave, "爱丽丝二");
    dave.settle().await;
    assert!(soon(dave.at_the_deadline(&c).await));

    // A member on another server, who is back.
    let c = Community::new("open").await;
    c.server.logged_in_client("bob").await;
    c.server.set_global_name(&user("bob"), Some(GLOBAL)).unwrap();
    let bob = c.member("bob").await;
    let kept = json!({ "v": 1, "displayname": NICKNAME });
    bob.client
        .set_room_account_data(&c.space, events::PROFILE, kept)
        .await
        .unwrap();
    bob.engine.join(c.elsewhere()).await.unwrap();
    assert_eq!(bob.at_the_deadline(&c).await, Duration::ZERO);
    assert_eq!(c.names_of(&bob.id).await, names(NICKNAME, ""));
    // Who created the channels this device learns only with the sync, after
    // which it does not wait either.
    bob.stay_uninvited(&c).await;
    assert_eq!(c.names_of(&bob.id).await, names(NICKNAME, GLOBAL));
    bob.settle().await;
    assert_eq!(bob.at_the_deadline(&c).await, Duration::ZERO);
    assert_eq!(c.names_of(&bob.id).await, everywhere(NICKNAME));

    // One on this server joins only the space.
    c.server.logged_in_client("erin").await;
    c.server.set_global_name(&user("erin"), Some(GLOBAL)).unwrap();
    let erin = c.member("erin").await;
    let kept = json!({ "v": 1, "displayname": NICKNAME });
    erin.client
        .set_room_account_data(&c.space, events::PROFILE, kept)
        .await
        .unwrap();
    erin.engine.join(c.here()).await.unwrap();
    assert_eq!(erin.at_the_deadline(&c).await, Duration::ZERO);
    assert_eq!(c.names_of(&erin.id).await, names(NICKNAME, ""));
}

/// The device writes no room that the member is not in, and none at all
/// once the member has left or the community is dissolved.
#[tokio::test]
async fn only_the_rooms_of_a_member_get_the_nickname() {
    for end in ["dissolved", "left"] {
        let c = Community::new("open").await;
        let (alice, knobs) = c.named_member("alice").await;
        c.service.kick(c.room("talk"), &alice.id, None).await.unwrap();
        alice.settle().await;
        alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
        alice.at_the_deadline(&c).await;
        let tried = std::mem::take(&mut *knobs.names_set.lock().unwrap());
        assert_eq!(tried.len(), 4);
        assert!(!tried.contains(c.room("talk")));

        c.global_name(&alice, "爱丽丝二");
        alice.settle().await;
        if end == "left" {
            alice.engine.leave(&c.space).await.unwrap();
        } else {
            let marker = json!({ "v": 1, "dissolved_ts": c.clock.now().as_millis() });
            let marker = StateEvent::new(events::DISSOLVED, marker);
            c.owner.send_state(&c.space, marker).await.unwrap();
        }
        alice.settle().await;
        assert!(soon(alice.at_the_deadline(&c).await), "{end}");
        assert_eq!(knobs.names_set(), 0, "{end}");
        let error = alice.set_nickname(&c, Some("新昵称")).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Forbidden, "{end}");
    }
}

/// Whatever the network stops goes on by itself, less and less often, also
/// after a restart. Only what was not kept is an error.
#[tokio::test]
async fn setting_a_nickname_survives_a_bad_network() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    let error = alice.set_nickname(&c, Some(NICKNAME)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!((alice.nickname(&c), alice.engine.next_deadline()), (None, None));
    knobs.account_data_offline.store(false, Ordering::SeqCst);

    // The space gets it, then two channels.
    knobs.names_until_offline.store(3, Ordering::SeqCst);
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    assert_eq!(alice.at_the_deadline(&c).await, Duration::ZERO);
    let shown = c.names_of(&alice.id).await;
    assert_eq!(shown.iter().filter(|name| *name == NICKNAME).count(), 3);
    for minutes in [1, 2, 4] {
        assert_eq!(alice.at_the_deadline(&c).await, Duration::from_secs(60 * minutes));
    }
    // It stops at the first room that does not work.
    assert_eq!(knobs.names_set(), 3 + 4);
    let restarted = alice.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(restarted.nickname(&c).as_deref(), Some(NICKNAME));
    knobs.names_until_offline.store(u32::MAX, Ordering::SeqCst);
    assert!(soon(restarted.at_the_deadline(&c).await));
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    // It wrote those that were left, not all of them again.
    assert_eq!(knobs.names_set(), 2);
    assert_eq!(restarted.engine.next_deadline(), None);

    // The waits begin small again, and at an hour they no longer grow.
    c.global_name(&restarted, "爱丽丝二");
    restarted.settle().await;
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    assert!(soon(restarted.at_the_deadline(&c).await));
    let mut waits = Vec::new();
    for _ in 0..8 {
        waits.push(restarted.at_the_deadline(&c).await.as_secs() / 60);
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
    knobs.account_data_offline.store(false, Ordering::SeqCst);
    restarted.at_the_deadline(&c).await;
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    c.global_name(&restarted, "爱丽丝三");
    restarted.settle().await;
    knobs.names_until_offline.store(0, Ordering::SeqCst);
    restarted.at_the_deadline(&c).await;
    assert_eq!(restarted.at_the_deadline(&c).await, Duration::from_secs(60));
}

/// A name set in the rooms before the device stopped goes out after the
/// restart, and with nothing to do no request does.
#[tokio::test]
async fn after_a_start_the_rooms_are_looked_over() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    c.global_name(&alice, "爱丽丝二");
    // The sync brought it, but the device stopped before it did something.
    alice.settle().await;
    let restarted = alice.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    restarted.settle().await;
    assert!(soon(restarted.at_the_deadline(&c).await));
    assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    knobs.names_set();
    knobs.account_data_read.store(0, Ordering::SeqCst);

    let again = restarted.restart_flaky(&c, &knobs).await;
    again.engine.begin().await.unwrap();
    assert!(soon(again.at_the_deadline(&c).await));
    assert_eq!(
        (knobs.names_set(), knobs.account_data_read.load(Ordering::SeqCst)),
        (0, 0)
    );
    assert_eq!(again.engine.next_deadline(), None);
}

/// A server that puts another name there each time does not keep the device
/// busy; after a calm day a correction comes soon again.
#[tokio::test]
async fn a_name_that_never_stays_is_corrected_less_and_less_often() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    let started = c.clock.now();
    let mut waits = Vec::new();
    while c.clock.now() < started.saturating_add(Duration::from_secs(24 * 60 * 60)) {
        c.global_name(&alice, &format!("爱丽丝{}", waits.len()));
        alice.settle().await;
        waits.push(alice.at_the_deadline(&c).await);
        assert_eq!(c.names_of(&alice.id).await, everywhere(NICKNAME));
    }
    assert!(waits.len() < 40, "{waits:?}");
    for (n, wait) in waits.iter().enumerate() {
        let factor = 1 << n.min(12);
        let (least, most) = (Duration::from_secs(2) * factor, Duration::from_secs(10) * factor);
        let hour = Duration::from_secs(60 * 60);
        assert!((least.min(hour)..=most.min(hour)).contains(wait), "{n}: {wait:?}");
    }
    // By chance, so that the devices of the account take turns.
    assert_ne!(waits[1], waits[0] * 2);
    knobs.names_set();

    c.clock.advance(Duration::from_secs(24 * 60 * 60));
    c.global_name(&alice, "爱丽丝");
    alice.settle().await;
    assert!(soon(alice.at_the_deadline(&c).await));

    // Once the user sets another one, that starts over as well.
    let correction = async |name: &str| {
        c.global_name(&alice, name);
        alice.settle().await;
        alice.at_the_deadline(&c).await
    };
    for name in ["一", "二", "三"] {
        correction(name).await;
    }
    alice.set_nickname(&c, Some("新昵称")).await.unwrap();
    assert_eq!(alice.at_the_deadline(&c).await, Duration::ZERO);
    assert!(soon(correction("四").await));
}

/// A room gets the nickname only as a channel of this community: not one
/// that another account created, and not one that another community has too.
#[tokio::test]
async fn no_other_room_gets_the_nickname() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    let mut other = Community::by("usir-service", c.server.clone(), c.clock.clone(), "open").await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    alice.engine.join(other.here()).await.unwrap();
    other.reconcile_join(&alice.id);
    alice.settle().await;
    // Its status lists a channel of the first community.
    let shared = c.room("talk").clone();
    other.show_as_channel("talk", &shared).await;
    alice.settle().await;
    alice.set_nickname(&other, Some("老王")).await.unwrap();
    alice.at_the_deadline(&c).await;
    assert_eq!(
        other.names_of(&alice.id).await,
        names("老王", GLOBAL),
        "whose they are is not known"
    );
    knobs.creator_unknown.store(false, Ordering::SeqCst);

    alice.set_nickname(&other, Some("老王")).await.unwrap();
    alice.at_the_deadline(&c).await;
    let mut shown = everywhere("老王");
    shown[4] = GLOBAL.to_owned();
    assert_eq!(other.names_of(&alice.id).await, shown);
    assert_eq!(c.names_of(&alice.id).await, everywhere(GLOBAL));
    assert_eq!(alice.engine.next_deadline(), None);
}

/// Only a member has a nickname, of 1 to 64 characters; and setting it
/// brings nobody back who is out.
#[tokio::test]
async fn who_is_not_in_sets_no_nickname() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    let unknown = dave.engine.set_nickname(&c.space, Some(NICKNAME)).await.unwrap_err();
    assert_eq!(unknown.kind, ErrorKind::NotFound);
    dave.engine.apply(c.here(), None).await.unwrap();
    let applied = dave.set_nickname(&c, Some(NICKNAME)).await.unwrap_err();
    assert_eq!(applied.kind, ErrorKind::Forbidden);
    let kept = dave.client.room_account_data(&c.space, events::PROFILE).await.unwrap();
    assert_eq!(kept, None);

    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    for name in ["", "  \n", &"字".repeat(65)] {
        let error = alice.set_nickname(&c, Some(name)).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{name:?}");
    }
    let longest = "字".repeat(64);
    alice.set_nickname(&c, Some(&longest)).await.unwrap();
    alice.at_the_deadline(&c).await;
    assert_eq!(c.names_of(&alice.id).await, everywhere(&longest));

    // Removed, and this device has not heard of it yet.
    c.owner.kick(&c.space, &alice.id, None).await.unwrap();
    c.service.kick(c.room("talk"), &alice.id, None).await.unwrap();
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.engine.tick().await.unwrap();
    let mut shown = everywhere(NICKNAME);
    shown[0].clear();
    shown[4].clear();
    assert_eq!(c.names_of(&alice.id).await, shown);
    assert_eq!(alice.engine.next_deadline(), None);
    alice.settle().await;
    assert_eq!(alice.engine.next_deadline(), None);
    let removed = alice.set_nickname(&c, Some("新昵称")).await.unwrap_err();
    assert_eq!(removed.kind, ErrorKind::Forbidden);
}

/// Another name is no other join: the channels go on showing the same
/// messages, and the member list the same times, also after the space is
/// read anew.
#[tokio::test]
async fn a_nickname_does_not_change_since_when_the_member_is_in() {
    let mut without_history = settings("open");
    without_history.content["history_visible"] = json!(false);
    let c = Community::new("open").await;
    c.show_settings(without_history).await;
    let (alice, _) = c.named_member("alice").await;
    let joined_at = Some(c.clock.now());
    c.clock.advance(Duration::from_secs(60 * 60));
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;

    let restarted = alice.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    for device in [&alice, &restarted] {
        let history = HistoryAccess::SinceJoined {
            joined_at,
            reason: SinceJoinedReason::HistoryOff,
        };
        for key in ["general", "talk"] {
            assert_eq!(device.access(&c, key), ChannelAccess::Joined { history }, "{key}");
        }
        let inner = device.engine.lock();
        let own = &inner.followed[&c.space].space.members[&alice.id];
        assert_eq!((own.since, own.display_name.as_deref()), (joined_at, Some(NICKNAME)));
    }

    // Leaving and joining is.
    c.service.kick(c.room("talk"), &alice.id, None).await.unwrap();
    c.server.force_join(c.room("talk"), &alice.id).unwrap();
    alice.settle().await;
    let history = HistoryAccess::SinceJoined {
        joined_at: Some(c.clock.now()),
        reason: SinceJoinedReason::HistoryOff,
    };
    assert_eq!(alice.access(&c, "talk"), ChannelAccess::Joined { history });
}

/// What a later version keeps with the nickname stays, and a picture shows.
#[tokio::test]
async fn the_rest_of_the_profile_stays() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    let picture = "mxc://usir.test/worm";
    let kept = json!({ "v": 2, "displayname": "旧昵称", "avatar_url": picture, "later": [1] });
    alice
        .client
        .set_room_account_data(&c.space, events::PROFILE, kept)
        .await
        .unwrap();
    assert!(changed(&alice.settle().await, &c.space));
    assert_eq!(alice.nickname(&c).as_deref(), Some("旧昵称"));
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    alice.at_the_deadline(&c).await;
    let kept = alice.client.room_account_data(&c.space, events::PROFILE).await.unwrap();
    let expected = json!({
        "v": 2, "displayname": NICKNAME, "avatar_url": picture, "later": [1],
        "former": [{ "displayname": "旧昵称" }],
    });
    assert_eq!(kept, Some(expected));
    for room in [&c.space, c.room("files")] {
        let own = alice
            .client
            .state(room, "m.room.member", alice.id.as_str())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (&own["displayname"], &own["avatar_url"]),
            (&json!(NICKNAME), &json!(picture))
        );
    }

    alice.set_nickname(&c, None).await.unwrap();
    alice.at_the_deadline(&c).await;
    let own = alice
        .client
        .state(&c.space, "m.room.member", alice.id.as_str())
        .await
        .unwrap();
    assert_eq!(
        own,
        Some(json!({ "membership": "join", "displayname": GLOBAL, "avatar_url": picture }))
    );

    // Another picture and nothing else.
    let picture = "mxc://usir.test/moth";
    let kept = json!({ "v": 1, "avatar_url": picture });
    alice
        .client
        .set_room_account_data(&c.space, events::PROFILE, kept)
        .await
        .unwrap();
    alice.settle().await;
    assert!(soon(alice.at_the_deadline(&c).await));
    for room in [&c.space, c.room("files")] {
        let own = alice
            .client
            .state(room, "m.room.member", alice.id.as_str())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(own["avatar_url"], picture);
    }
}

/// Two devices set different nicknames at once: the one the account keeps
/// shows everywhere in the end, on both.
#[tokio::test]
async fn two_devices_agree_on_the_nickname() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    let (phone, _) = c.other_phone(&alice).await;
    alice.set_nickname(&c, Some("一")).await.unwrap();
    phone.set_nickname(&c, Some("二")).await.unwrap();
    phone.engine.tick().await.unwrap();
    // Before it writes the channels it asks, and before the sync it knows.
    assert!(changed(&alice.engine.tick().await.unwrap(), &c.space));
    assert_eq!(alice.nickname(&c).as_deref(), Some("二"));
    for _ in 0..4 {
        for device in [&alice, &phone] {
            device.settle().await;
            c.clock.advance(Duration::from_secs(60));
            device.engine.tick().await.unwrap();
        }
    }
    assert_eq!(c.names_of(&alice.id).await, everywhere("二"));
    for device in [&alice, &phone] {
        assert_eq!(device.nickname(&c).as_deref(), Some("二"));
        assert_eq!(device.engine.next_deadline(), None);
    }
}

/// While the device writes the nickname into many channels, the sync and
/// the user wait for one of them at most.
#[tokio::test]
async fn the_rooms_hold_nobody_up() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some(NICKNAME)).await.unwrap();
    knobs.names_set();
    let renamed = SyncItem::Timeline(alice.client.room_state(&c.space).await.unwrap().remove(0));
    let handled = async {
        alice.engine.handle(&renamed).await.unwrap();
        knobs.names_set.lock().unwrap().len()
    };
    let (ticked, written) = futures::join!(alice.engine.tick(), handled);
    ticked.unwrap();
    assert!(written <= 1, "{written} rooms first");
    assert_eq!(knobs.names_set(), 4);

    // When that is another nickname, or none, the next look sees to the
    // rooms that have the first one already.
    let none = json!({ "v": 1 });
    let news = async {
        while knobs.names_set.lock().unwrap().len() < 3 {
            tokio::task::yield_now().await;
        }
        let client = &alice.client;
        client
            .set_room_account_data(&c.space, events::PROFILE, none.clone())
            .await?;
        let changed = SyncItem::RoomAccountData {
            room_id: c.space.clone(),
            event_type: events::PROFILE.to_owned(),
            content: none.clone(),
        };
        alice.engine.handle(&changed).await
    };
    alice.set_nickname(&c, Some("书生")).await.unwrap();
    alice.settle().await;
    let (ticked, handled) = futures::join!(alice.engine.tick(), news);
    ticked.and(handled).unwrap();
    let shown = c.names_of(&alice.id).await;
    let first = shown.iter().filter(|name| *name == "书生").count();
    assert!((3..5).contains(&first), "{shown:?}");
    alice.settle().await;
    assert!(soon(alice.at_the_deadline(&c).await));
    assert_eq!(c.names_of(&alice.id).await, everywhere(GLOBAL));

    // When that is the removal of the member, the other rooms are left.
    alice.set_nickname(&c, Some("新昵称")).await.unwrap();
    knobs.names_set();
    c.owner.kick(&c.space, &alice.id, None).await.unwrap();
    let news = alice.client.sync_once(Duration::ZERO).await.unwrap();
    let is_removal = |item: &&SyncItem| matches!(item, SyncItem::Timeline(e) if e.content["membership"] == "leave");
    let removal = news.iter().find(is_removal).unwrap();
    let (ticked, handled) = futures::join!(alice.engine.tick(), alice.engine.handle(removal));
    ticked.and(handled).unwrap();
    assert!(knobs.names_set() <= 1);
}
