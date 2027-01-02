// SPDX-License-Identifier: AGPL-3.0-only

//! Which rooms are a community's channels, and that they are encrypted,
//! whatever a server has the space say.

use super::*;

impl Member {
    /// The rooms that the app has for the channels of the community, by
    /// channel key.
    fn channels(&self, c: &Community) -> BTreeMap<String, RoomId> {
        let channels = self.view(c).channels.into_iter();
        channels.filter_map(|v| Some((v.key, v.room?))).collect()
    }

    /// The keys of [`Self::channels`].
    fn channel_keys(&self, c: &Community) -> Vec<String> {
        self.channels(c).into_keys().collect()
    }

    async fn cannot_write(&self, room: &RoomId) -> bool {
        let text = json!({ "msgtype": "m.text", "body": "只给社群看" });
        self.client.send_message(room, "m.room.message", text).await.is_err()
    }

    /// Whether the archive has `room` in what it keeps of the community.
    async fn archived(&self, c: &Community, room: &RoomId) -> bool {
        let key = format!("{RECORD_PREFIX}{}", c.space);
        let record = self.archive.record(ARCHIVE_MODULE, &key).await.unwrap().unwrap();
        String::from_utf8(record).unwrap().contains(room.as_str())
    }
}

/// The service account of a second community, the same as the first one's or
/// not, and whether the device knows what the rooms are before it acts.
const SERVICES_KNOWN: [(&str, bool); 4] = [
    ("other-service", true),
    ("other-service", false),
    ("usir-service", true),
    ("usir-service", false),
];

/// All [`CHANNELS`] but `key`, sorted.
fn all_but(key: &str) -> Vec<String> {
    let mut keys: Vec<String> = CHANNELS.iter().map(|(key, ..)| (*key).to_owned()).collect();
    keys.retain(|k| k != key);
    keys.sort();
    keys
}

/// The reconciler of a dishonest server joins the member to the room and
/// lists it as the channel `general`. It is none unless the service account
/// created it as that, for this community.
#[tokio::test]
async fn a_room_created_as_something_else_is_no_channel() {
    for mode in ["approval", "open"] {
        let mut c = Community::new(mode).await;
        let other = Community::on(c.server.clone(), c.clock.clone(), mode).await;
        let mallory = c.server.logged_in_client("mallory").await;
        let right = c.origin_of("general");
        let but = |field: &str, value: Value| {
            let mut origin = right.clone();
            origin[field] = value;
            origin
        };
        let elsewhere = but("space_id", json!(other.space));
        let (another, of_a_kind) = (but("key", json!("talk")), but("kind", json!("files")));
        let rooms = [
            ("by another account", c.channel_by(&mallory, right.clone()).await),
            ("for another community", c.channel_by(&c.service, elsewhere).await),
            ("another channel", c.channel_by(&c.service, another).await),
            ("of another kind", c.channel_by(&c.service, of_a_kind).await),
            ("not said as what", c.channel_by(&c.service, json!({})).await),
            ("a space", other.space.clone()),
        ];
        let bob = c.member("bob").await;
        c.server.force_join(&c.space, &bob.id).unwrap();
        c.reconcile_join(&bob.id);
        bob.settle().await;
        let general = c.room("general").clone();
        for (case, room) in rooms {
            c.server.force_join(&room, &bob.id).unwrap();
            c.show_as_channel("general", &room).await;
            bob.settle().await;
            assert_eq!(bob.channel_keys(&c), all_but("general"), "{mode}, {case}");
            assert_eq!(bob.client.key_rule(&room), None, "{mode}, {case}");
            // The app had not joined it.
            assert_eq!(
                membership_in(&c.owner, &room, &bob.id).await,
                Some(Membership::Join),
                "{mode}, {case}"
            );
            c.show_as_channel("general", &general).await;
            bob.settle().await;
            assert_eq!(bob.channels(&c), c.rooms, "{mode}, {case}");
        }
    }
}

/// What a listed room is turns out only when the member gets into it, which
/// changes nothing else in the community.
#[tokio::test]
async fn a_room_that_turns_out_to_be_no_channel_goes_from_the_list() {
    let mut c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    let mallory = c.server.logged_in_client("mallory").await;
    let room = c.channel_by(&mallory, c.origin_of("general")).await;
    c.show_as_channel("general", &room).await;
    bob.settle().await;
    assert_eq!(bob.channels(&c), c.rooms);

    c.server.force_join(&room, &bob.id).unwrap();
    assert_eq!(bob.settle().await, [Update::Changed(c.space.clone())]);
    assert_eq!(bob.channel_keys(&c), all_but("general"));
    assert!(!bob.archived(&c, &room).await);
}

/// A server lists a direct chat of the member as a channel. With the rule of
/// a community's channel, an account that the server adds to the chat would
/// read what comes next.
#[tokio::test]
async fn a_direct_chat_listed_as_a_channel_keeps_its_rule() {
    for mode in ["approval", "open"] {
        let mut c = Community::new(mode).await;
        let bob = c.member("bob").await;
        c.server.force_join(&c.space, &bob.id).unwrap();
        c.reconcile_join(&bob.id);
        bob.settle().await;
        let (chat, rule) = c.direct_chat(&bob, "amy").await;

        c.show_as_channel("general", &chat).await;
        bob.settle().await;
        assert_eq!(bob.client.key_rule(&chat), Some(rule.clone()), "{mode}");
        assert_eq!(bob.channel_keys(&c), all_but("general"), "{mode}");
        assert_eq!(bob.engine.lock().channel_of.get(&chat), None);
        assert!(!bob.archived(&c, &chat).await, "{mode}");
        let spy = c.cross_signed_member("spy").await;
        c.server.force_join(&chat, &spy.id).unwrap();
        bob.settle().await;
        let secret = send_text(&bob, &chat, "只给你看").await;
        spy.client.sync_once(Duration::ZERO).await.unwrap();
        assert!(!readable(&spy, &chat, &secret).await, "{mode}");

        // Nor does the engine set one of its own before WP5 sets it again,
        // or stay in the way of that.
        let bob = bob.restart(&c).await;
        bob.engine.begin().await.unwrap();
        assert_eq!(bob.client.key_rule(&chat), None, "{mode}");
        bob.client.set_key_rule(&chat, rule.clone()).await.unwrap();
        c.write_status(&[]).await;
        bob.settle().await;
        assert_eq!(bob.client.key_rule(&chat), Some(rule), "{mode}");
        // Leaving the community is not leaving the chat.
        bob.engine.leave(&c.space).await.unwrap();
        assert!(bob.client.state(&chat, "m.room.name", "").await.is_ok(), "{mode}");
    }
}

/// From now on the server says that one of the channels was created for an
/// open community, which lists it as well.
#[tokio::test]
async fn a_server_that_changes_its_word_takes_no_channel_from_its_community() {
    let c = Community::hiding_its_encryption().await;
    let carol = c.insider("carol").await;
    let mut open = Community::by("other-service", c.server.clone(), c.clock.clone(), "open").await;
    c.server.force_join(&open.space, &carol.id).unwrap();
    open.reconcile_join(&carol.id);
    carol.settle().await;
    let general = c.room("general").clone();
    c.show_as_created(&general, &user("other-service"), open.origin_of("general"));
    open.show_as_channel("general", &general).await;
    carol.settle().await;
    assert_eq!(carol.channel_keys(&open), all_but("general"));
    assert_eq!(carol.channels(&c), c.rooms);
    assert_eq!(carol.client.key_rule(&general), c.encrypted_rule());

    // After a restart this device can tell only that it is not true.
    let carol = carol.restart(&c).await;
    carol.engine.begin().await.unwrap();
    carol.settle().await;
    for community in [&c, &open] {
        assert_eq!(carol.channel_keys(community), all_but("general"));
    }
    assert_eq!(carol.client.key_rule(&general), None);
    assert!(carol.cannot_write(&general).await);
}

/// The server takes the member out of an encrypted channel, the channel out
/// of its community, lets the member join that anew, and shows the channel
/// in an open one it made up.
#[tokio::test]
async fn a_channel_moved_into_an_open_community_stays_encrypted() {
    let mut c = Community::hiding_its_encryption().await;
    let carol = c.insider("carol").await;
    let general = c.room("general").clone();
    c.service.kick(&general, &carol.id, None).await.unwrap();
    carol.settle().await;
    c.rooms.remove("general");
    c.write_status(&[]).await;
    c.service.kick(&c.space, &carol.id, None).await.unwrap();
    carol.settle().await;
    c.server.force_join(&c.space, &carol.id).unwrap();
    carol.settle().await;
    let mut open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
    open.rooms = BTreeMap::from([("general".to_owned(), general.clone())]);
    open.write_status(&[]).await;
    c.server.force_join(&open.space, &carol.id).unwrap();
    c.server.force_join(&general, &carol.id).unwrap();
    carol.settle().await;
    assert!(carol.channels(&open).is_empty());
    assert!(!carol.shown_encrypted(&open));

    let carol = carol.restart(&c).await;
    carol.engine.begin().await.unwrap();
    carol.settle().await;
    assert_ne!(carol.client.key_rule(&general), Some(KeyRule::Unencrypted));
    assert!(carol.cannot_write(&general).await);
}

/// Whichever community lists the channel first, and whichever of the two
/// spaces sorts last (`Inner::channel_of` goes by that).
#[tokio::test]
async fn a_channel_an_open_community_lists_as_well_stays_encrypted() {
    for (open_last, open_first) in [(false, true), (true, true), (false, false), (true, false)] {
        let case = format!("the open community sorts last: {open_last}, lists it first: {open_first}");
        let mut c = Community::hiding_its_encryption().await;
        let carol = c.insider("carol").await;
        let mut open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
        while (open.space > c.space) != open_last {
            open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
        }
        let news = c.create_channel("news").await;
        open.rooms = BTreeMap::from([("news".to_owned(), news.clone())]);
        for listed_by_open in [open_first, !open_first] {
            if listed_by_open {
                open.write_status(&[]).await;
                c.server.force_join(&open.space, &carol.id).unwrap();
            } else {
                c.write_status(&[]).await;
                carol.settle().await;
                c.server.force_join(&news, &carol.id).unwrap();
            }
            carol.settle().await;
        }
        assert_eq!(carol.client.key_rule(&news), c.encrypted_rule(), "{case}");

        // The server takes it out of the community it belongs to.
        c.rooms.remove("news");
        c.write_status(&[]).await;
        carol.settle().await;
        for restart in 1..=2 {
            let carol = carol.restart(&c).await;
            carol.engine.begin().await.unwrap();
            let rule = carol.client.key_rule(&news);
            assert_eq!(rule, c.encrypted_rule(), "restart {restart}; {case}");
        }
    }
}

/// Another server lists an open community's channel in an encrypted
/// community of its own: the member can still write in it.
#[tokio::test]
async fn another_community_cannot_make_an_open_ones_channel_count_as_encrypted() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    c.server.force_join(&c.space, &bob.id).unwrap();
    c.reconcile_join(&bob.id);
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);
    let mut other = Community::by("other-service", c.server.clone(), c.clock.clone(), "approval").await;
    c.server.force_join(&other.space, &bob.id).unwrap();
    other.show_as_channel("general", c.room("general")).await;
    // It also has a room that says to be the open one's, created encrypted.
    let mut origin = c.origin_of("news");
    origin["encrypted"] = json!(true);
    let false_news = other.channel_by(&other.service, origin).await;
    c.server.force_join(&false_news, &bob.id).unwrap();
    other.show_as_channel("talk", &false_news).await;
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);
    assert!(!bob.shown_encrypted(&c));
    let bob = bob.restart(&c).await;
    bob.engine.begin().await.unwrap();
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);
    assert!(!bob.shown_encrypted(&c));
}

/// A server lists a channel of another community. Leaving the first leaves
/// the member in it, also if the device learns only then what the room is.
#[tokio::test]
async fn leaving_a_community_leaves_no_other_ones_channel() {
    for (service, known) in SERVICES_KNOWN {
        let case = format!("{service}, known: {known}");
        let c = Community::new("approval").await;
        let bob = c.insider("bob").await;
        let mut other = Community::by(service, c.server.clone(), c.clock.clone(), "approval").await;
        c.server.force_join(&other.space, &bob.id).unwrap();
        other.reconcile_join(&bob.id);
        bob.settle().await;
        other.show_as_channel("general", c.room("general")).await;
        bob.settle().await;
        let knobs = Knobs::default();
        knobs.creator_unknown.store(!known, Ordering::SeqCst);
        let bob = bob.restart_flaky(&c, &knobs).await;
        bob.engine.begin().await.unwrap();
        bob.settle().await;

        knobs.creator_unknown.store(false, Ordering::SeqCst);
        bob.engine.leave(&other.space).await.unwrap();
        c.write_status(&[]).await;
        bob.settle().await;
        assert_eq!(
            membership_in(&other.service, other.room("talk"), &bob.id).await,
            Some(Membership::Leave),
            "{case}"
        );
        assert_eq!(
            membership_in(&c.owner, c.room("general"), &bob.id).await,
            Some(Membership::Join),
            "{case}"
        );
        assert_eq!(bob.access(&c, "general"), full(), "{case}");
        assert_eq!(bob.rules(&c), c.encrypted_rules(), "{case}");
    }
}

/// A server lists the space of another of its communities as a channel: the
/// owner of both lets nobody into it by an approval in the first, and stays
/// in it when they hand the first over and leave it.
#[tokio::test]
async fn a_space_listed_as_a_channel_is_none() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let mut other = Community::on(c.server.clone(), c.clock.clone(), "approval").await;
    owner.engine.adopt(other.here()).await.unwrap();
    other.show_as_channel("general", &c.space).await;
    owner.settle().await;
    let eve = other.approved(&owner, "eve").await;
    assert_eq!(membership_in(&c.owner, &c.space, &eve.id).await, None);
    let mut handed_over = settings("approval");
    handed_over.content["owner"] = json!(eve.id);
    other.show_settings(handed_over).await;
    let owner = owner.restart(&c).await;
    owner.engine.begin().await.unwrap();
    owner.settle().await;
    owner.engine.leave(&other.space).await.unwrap();
    for (space, expected) in [(&other.space, Membership::Leave), (&c.space, Membership::Join)] {
        assert_eq!(membership_in(&c.service, space, &owner.id).await, Some(expected));
    }
}

/// The app of a member on another server joins an open community's channels
/// itself, and learns only with the sync after that what the rooms are. One
/// that is no channel it leaves again.
#[tokio::test]
async fn a_room_of_someone_else_that_the_app_joined_is_left_again() {
    let mut c = Community::new("open").await;
    let stranger = c.server.logged_in_client("stranger").await;
    let public = stranger
        .create_room(CreateRoom {
            encrypted: false,
            initial_state: vec![StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }))],
            ..CreateRoom::default()
        })
        .await
        .unwrap();
    c.show_as_channel("general", &public).await;
    let bob = c.member("bob").await;
    bob.join_uninvited(&c).await;
    assert_eq!(bob.access(&c, "general"), full());
    // Until then the member can write in none of them.
    assert_eq!(bob.rules(&c), UNSET);

    let updates = bob.settle().await;
    assert!(changed(&updates, &c.space));
    let left = async || membership_in(&stranger, &public, &bob.id).await == Some(Membership::Leave);
    assert!(left().await);
    assert_eq!(bob.client.key_rule(&public), None);
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    for key in ["announcements", "files", "talk"] {
        assert_eq!(bob.access(&c, key), full(), "{key}");
        assert_eq!(bob.rule(&c, key), Some(KeyRule::Unencrypted), "{key}");
    }
    // Nor does the archive have it as one that the member is in.
    assert!(!bob.archived(&c, &public).await);

    // Not joined once more, by the next change or after a restart.
    c.write_status(&[]).await;
    bob.settle().await;
    let again = bob.restart(&c).await;
    again.engine.begin().await.unwrap();
    c.write_status(&[]).await;
    again.settle().await;
    assert!(left().await);
}

/// The same when somebody there had invited the member, which the app did not
/// go by, when the clock of the server is ahead of the phone's, and when the
/// phone hears of its join before it knows what the room was created as.
#[tokio::test]
async fn an_invitation_does_not_keep_the_app_in_a_room_of_someone_else() {
    let mut c = Community::new("open").await;
    let stranger = c.server.logged_in_client("stranger").await;
    let public = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
    let new = CreateRoom {
        encrypted: false,
        initial_state: vec![public],
        ..CreateRoom::default()
    };
    let public = stranger.create_room(new).await.unwrap();
    c.show_as_channel("general", &public).await;
    let (bob, knobs) = c.flaky_member("bob").await;
    stranger.invite(&public, &bob.id).await.unwrap();
    bob.settle().await;
    bob.join_uninvited(&c).await;
    assert_eq!(membership_in(&stranger, &public, &bob.id).await, Some(Membership::Join));

    knobs.creator_unknown.store(true, Ordering::SeqCst);
    let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
    for mut item in items {
        if let SyncItem::Timeline(event) = &mut item {
            event.origin_server_ts = event.origin_server_ts.saturating_add(Duration::from_secs(60));
        }
        bob.engine.handle(&item).await.unwrap();
    }
    assert_eq!(membership_in(&stranger, &public, &bob.id).await, Some(Membership::Join));
    knobs.creator_unknown.store(false, Ordering::SeqCst);
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(
        membership_in(&stranger, &public, &bob.id).await,
        Some(Membership::Leave)
    );
}

/// What the reconciler or the user joined is not the app's to leave, nor is
/// a channel of another community that it follows, or what may be one.
#[test]
fn only_rooms_the_app_joined_itself_are_left_again() {
    /// What the room was created as.
    #[derive(Debug, PartialEq)]
    enum As {
        NoChannel,
        /// A channel of another community, whose space this account created
        /// for all the device knows.
        ChannelOf(Option<&'static str>),
    }
    use {JoinedVia::*, Membership::*};
    let (space, other, room) = (RoomId::new("!space"), RoomId::new("!other"), RoomId::new("!room"));
    for (membership, joined_via, created, left) in [
        (Some(Join), Invitation, As::NoChannel, true),
        (Some(Join), OnTheirOwn, As::NoChannel, true),
        (Some(Join), Reconciler, As::NoChannel, false),
        (Some(Invite), Invitation, As::NoChannel, false),
        (Some(Leave), OnTheirOwn, As::NoChannel, false),
        (None, OnTheirOwn, As::NoChannel, false),
        (Some(Join), OnTheirOwn, As::ChannelOf(Some("usir-service")), false),
        (Some(Join), OnTheirOwn, As::ChannelOf(Some("mallory")), true),
        (Some(Join), OnTheirOwn, As::ChannelOf(None), false),
    ] {
        let case = format!("{membership:?} {joined_via:?} {created:?}");
        let mut inner = Inner::default();
        for space in [&space, &other] {
            let community = CommunityRef {
                server_name: SERVER.into(),
                space_id: space.clone(),
            };
            inner.followed.insert(space.clone(), Followed::new(community));
        }
        let state = ChannelState {
            membership,
            joined_via,
            ..UNKNOWN_CHANNEL
        };
        let channels = &mut inner.followed.get_mut(&space).unwrap().channels;
        channels.insert(room.clone(), state);
        inner.probed.insert(room.clone());
        inner.reindex(Timestamp::UNIX_EPOCH);
        assert!(inner.corrected.is_empty() && inner.to_leave.is_empty(), "{case}");

        let created = match created {
            As::NoChannel => None,
            As::ChannelOf(service) => {
                inner.followed.get_mut(&other).unwrap().space.service = service.map(user);
                let origin = json!({ "v": 1, "space_id": other, "key": "general", "kind": "chat", "encrypted": false });
                Created::from_creation(RoomCreation {
                    creator: user("usir-service"),
                    content: created_as(origin).into(),
                })
            }
        };
        inner.created.insert(room.clone(), created);
        inner.reindex(Timestamp::UNIX_EPOCH);
        assert_eq!(inner.to_leave.contains(&room), left, "{case}");
        assert_eq!(inner.corrected, BTreeSet::from([space.clone()]), "{case}");
        assert!(!inner.followed[&space].channels.contains_key(&room), "{case}");
        assert!(!inner.probed.contains(&room), "{case}");
    }
}

/// The app joins a channel because another community lists it, before its
/// own does. It is that one's all the same, and the app stays.
#[tokio::test]
async fn a_channel_joined_on_another_communitys_word_is_kept_for_its_own() {
    let mut c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;
    let news = c.create_channel("news").await;
    let mut other = Community::by("other-service", c.server.clone(), c.clock.clone(), "open").await;
    other.show_as_channel("general", &news).await;
    bob.join_uninvited(&other).await;
    assert_eq!(bob.access(&other, "general"), full());
    bob.settle().await;
    assert_eq!(bob.channel_keys(&other), all_but("general"));

    let mut listed = CHANNELS.to_vec();
    listed.push(("news", "新闻", "chat", 4));
    let listed = StateEvent::new(events::CHANNELS, channel_list(&listed));
    c.service.send_state(&c.space, listed).await.unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "news"), full());
    assert_eq!(bob.client.key_rule(&news), Some(KeyRule::Unencrypted));
    assert_eq!(membership_in(&c.owner, &news, &bob.id).await, Some(Membership::Join));
}

/// What comes with an invitation says that the room is somebody else's, or
/// a channel of another community of the same server. It is the user's to
/// answer, whichever comes first.
#[tokio::test]
async fn an_invitation_to_someone_elses_room_is_not_accepted_though_listed() {
    for (by_service, listed_first) in [(false, true), (false, false), (true, true), (true, false)] {
        let case = format!("by the service account: {by_service}, listed first: {listed_first}");
        let mut c = Community::new("approval").await;
        let bob = c.insider("bob").await;
        let (inviter, room) = if by_service {
            let other = Community::on(c.server.clone(), c.clock.clone(), "approval").await;
            (other.service.clone(), other.room("general").clone())
        } else {
            let stranger = c.server.logged_in_client("stranger").await;
            let room = stranger.create_room(CreateRoom::default()).await.unwrap();
            (stranger, room)
        };
        for lists in [listed_first, !listed_first] {
            if lists {
                c.show_as_channel("general", &room).await;
            } else {
                inviter.invite(&room, &bob.id).await.unwrap();
            }
            bob.settle().await;
        }
        assert_eq!(
            membership_in(&inviter, &room, &bob.id).await,
            Some(Membership::Invite),
            "{case}"
        );
        let access = bob.access(&c, "general");
        assert!(!matches!(access, ChannelAccess::Joined { .. }), "{case}: {access:?}");
        assert_eq!(bob.client.key_rule(&room), None, "{case}");
        // Nor declined with the community.
        bob.engine.leave(&c.space).await.unwrap();
        assert_eq!(
            membership_in(&inviter, &room, &bob.id).await,
            Some(Membership::Invite),
            "{case}"
        );
    }
}

/// Two communities of one server list the channel: the invitation is
/// accepted for the one it is from, whichever of the two sorts last.
#[tokio::test]
async fn an_invitation_to_a_channel_is_accepted_for_its_own_community() {
    for other_last in [true, false] {
        let c = Community::new("approval").await;
        let mut other = Community::on(c.server.clone(), c.clock.clone(), "approval").await;
        while (other.space > c.space) != other_last {
            other = Community::on(c.server.clone(), c.clock.clone(), "approval").await;
        }
        other.show_as_channel("general", c.room("general")).await;
        let dora = c.member("dora").await;
        for space in [&c.space, &other.space] {
            c.server.force_join(space, &dora.id).unwrap();
        }
        dora.settle().await;
        c.owner.invite(c.room("general"), &dora.id).await.unwrap();
        dora.settle().await;
        assert_eq!(dora.access(&c, "general"), full(), "{other_last}");
        assert_eq!(dora.rule(&c, "general"), c.encrypted_rule(), "{other_last}");
        assert_eq!(dora.channel_keys(&other), all_but("general"), "{other_last}");
    }
}

/// The device cannot tell yet whether the community made the room.
#[tokio::test]
async fn an_invitation_to_a_channel_waits_until_its_creator_is_known() {
    let c = Community::new("approval").await;
    let (dora, knobs) = c.flaky_member("dora").await;
    dora.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &dora.id).await.unwrap();
    dora.settle().await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    c.owner.invite(c.room("general"), &dora.id).await.unwrap();
    dora.settle().await;
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &dora.id).await,
        Some(Membership::Invite)
    );

    // Who created the room is enough to go by, until the app is in it.
    knobs.unmarked.store(true, Ordering::SeqCst);
    knobs.creator_unknown.store(false, Ordering::SeqCst);
    c.write_status(&[]).await;
    dora.settle().await;
    assert_eq!(dora.access(&c, "general"), full());
}

/// The space cannot be read yet, not even in the device's own store, when its
/// status and an invitation come: the engine does not know who created the
/// space, and takes no channel for someone else's.
#[tokio::test]
async fn channels_stay_while_the_creator_of_their_space_is_unknown() {
    let c = Community::new("approval").await;
    let (dora, knobs) = c.flaky_member("dora").await;
    dora.engine.apply(c.here(), None).await.unwrap();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    knobs.unreadable.lock().unwrap().insert("m.room.topic");
    c.owner.invite(&c.space, &dora.id).await.unwrap();
    c.owner.invite(c.room("general"), &dora.id).await.unwrap();
    dora.settle().await;
    c.server.force_join(c.room("talk"), &dora.id).unwrap();
    c.write_status(&[]).await;
    dora.settle().await;
    let creator = dora.client.room_creator(c.room("general")).await.unwrap();
    assert_eq!(creator, Some(user("usir-service")));
    {
        let inner = dora.engine.lock();
        let space = &inner.followed[&c.space].space;
        assert_eq!(space.service, None);
        assert_eq!(space.status.as_ref().unwrap().channels, c.rooms);
    }
    assert_eq!(dora.rules(&c), UNSET);

    knobs.state_unreadable.store(false, Ordering::SeqCst);
    knobs.unreadable.lock().unwrap().clear();
    c.write_status(&[]).await;
    dora.settle().await;
    for key in ["general", "talk"] {
        assert_eq!(dora.access(&c, key), full(), "{key}");
        assert_eq!(dora.rule(&c, key), c.encrypted_rule(), "{key}");
    }
}

/// The server shows another creation event for the space than its ID stands
/// for. Without knowing whose the channels must be, the member can write in
/// none, until the server tells the truth.
#[tokio::test]
async fn a_space_with_a_false_creation_has_no_channels() {
    let c = Community::new("open").await;
    let origin = json!({ "v": 1, "encrypted": false });
    c.show_as_created(&c.space, &user("mallory"), origin.clone());
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.view(&c).state, CommunityState::Member);
    assert_eq!(alice.rules(&c), UNSET);

    c.show_as_created(&c.space, &user("usir-service"), origin);
    let alice = alice.restart(&c).await;
    alice.engine.begin().await.unwrap();
    assert_eq!(alice.rules(&c), OPEN);
}

/// On another device the user joined rooms with the settings of a community:
/// a channel, and a space that the server shows another creation of.
#[tokio::test]
async fn a_room_that_only_looks_like_a_space_is_none() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let space = json!({ "v": 1, "encrypted": false });
    for (origin, honest) in [(c.origin_of("general"), true), (space.clone(), false)] {
        let public = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
        let request = CreateRoom {
            encrypted: false,
            initial_state: vec![public, settings("open")],
            creation_content: created_as(origin),
            ..CreateRoom::default()
        };
        let room = c.service.create_room(request).await.unwrap();
        if !honest {
            c.show_as_created(&room, &user("mallory"), space.clone());
        }
        alice.client.join_via(&room, &[SERVER.to_owned()]).await.unwrap();
        assert_eq!(alice.settle().await, [], "honest: {honest}");
        assert_eq!(alice.engine.view(&room), None, "honest: {honest}");
    }
}

/// The member can write nothing in a channel of an open community while the
/// device does not know whose it is, and nothing unencrypted once the server
/// showed it encrypted.
#[tokio::test]
async fn an_open_communitys_channel_is_not_always_unencrypted() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    c.server.force_join(&c.space, &bob.id).unwrap();
    bob.settle().await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    c.reconcile_join(&bob.id);
    bob.settle().await;
    assert_eq!(bob.rules(&c), UNSET);
    knobs.creator_unknown.store(false, Ordering::SeqCst);
    c.service.send_state(c.room("talk"), topic("随便聊")).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.rules(&c), [None, None, None, Some(KeyRule::Unencrypted)]);
    // Nor as long as it cannot read whether the others are encrypted.
    knobs.unreadable.lock().unwrap().insert("m.room.encryption");
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.rules(&c), [None, None, None, Some(KeyRule::Unencrypted)]);
    knobs.unreadable.lock().unwrap().clear();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);

    // The community asks for approval from now on. The channel's encryption
    // comes before the new settings.
    let encryption = StateEvent::new("m.room.encryption", json!({ "algorithm": "m.megolm.v1.aes-sha2" }));
    c.service.send_state(c.room("general"), encryption).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.rule(&c, "general"), c.encrypted_rule());
    assert_eq!(bob.rule(&c, "talk"), Some(KeyRule::Unencrypted));
}

/// The server says that anyone may join and hides that the channels are
/// encrypted. The space was created in an encrypted community, which cannot
/// have become an open one.
#[tokio::test]
async fn a_community_created_encrypted_is_not_open_whatever_the_server_says() {
    let c = Community::shown_open("open", true).await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    assert_eq!(alice.view(&c).join_mode, Some(JoinMode::Open));
    assert!(alice.shown_encrypted(&c));
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.rules(&c), c.encrypted_rules());
    assert!(alice.cannot_write(c.room("general")).await);
}

/// The community asked for approval at some time and the server keeps that
/// from its members. The first channel created since then gives it away, for
/// all of them.
#[tokio::test]
async fn one_channel_created_encrypted_tells_for_the_community() {
    let mut c = Community::new("open").await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.rules(&c), OPEN);
    assert!(!alice.shown_encrypted(&c));

    c.created_encrypted = true;
    let news = c.create_channel("news").await;
    c.write_status(&[]).await;
    alice.settle().await;
    c.server.force_join(&news, &alice.id).unwrap();
    let updates = alice.settle().await;
    assert!(changed(&updates, &c.space));
    assert!(alice.shown_encrypted(&c));
    assert_eq!(alice.rules(&c), c.encrypted_rules());
    assert_eq!(alice.client.key_rule(&news), c.encrypted_rule());

    // The device keeps that when it is no longer in the channel, and another
    // one, which never had it, has that from the backup.
    alice.client.leave(&news).await.unwrap();
    c.rooms.remove("news");
    c.write_status(&[]).await;
    alice.settle().await;
    let other = alice.new_flaky_phone(&c, alice.backup().await, &Knobs::default()).await;
    other.settle().await;
    assert_eq!(other.client.room_creation(&news).await.unwrap(), None);
    let alice = alice.restart(&c).await;
    alice.engine.begin().await.unwrap();
    for phone in [alice, other] {
        assert!(phone.shown_encrypted(&c));
        assert_eq!(phone.rules(&c), c.encrypted_rules());
    }
}

/// A rule set anew would have the user told of the same thing once more: in
/// these tests the service account has a device.
#[tokio::test]
async fn a_key_rule_that_is_right_is_not_set_again() {
    let c = Community::new("approval").await;
    let alice = c.insider("alice").await;
    c.write_status(&[]).await;
    c.service.send_state(c.room("general"), topic("随便聊")).await.unwrap();
    let updates = alice.settle().await;
    assert!(changed(&updates, &c.space));
    assert!(!updates.iter().any(|u| matches!(u, Update::Alert { .. })));
}

/// A transient error reading a room's creation is not "this is no community
/// space": it is passed on, so the community is not dropped. Only an unproven
/// creation reads as no space. (WP0 mutation survivor, WP6 2027-01-02.)
#[tokio::test]
async fn a_creation_that_cannot_be_read_is_not_taken_as_no_space() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.flaky_admin(c.owner.clone(), "owner").await;

    // A transient error reading the creation is passed on, not swallowed as
    // "no community space".
    *knobs.room_creation_error.lock().unwrap() = Some(UsirError::network("read creation: timed out"));
    assert!(owner.engine.space_here(&c.space).await.is_err());

    // Only an unproven creation reads as no space.
    *knobs.room_creation_error.lock().unwrap() = Some(UsirError::new(
        ErrorKind::Conflict,
        usir_types::matrix::codes::ROOM_CREATION_UNPROVEN,
        "the creation is not proven",
    ));
    assert!(owner.engine.space_here(&c.space).await.unwrap().is_none());
}

/// The approver's device does not know what the channels are, as before the
/// sync after it joined them. It hands over nothing yet and looks again as a
/// sync may bring the rooms, within a sync rather than after the minute a
/// stop of the member's own would wait.
#[tokio::test]
async fn an_approval_stops_at_a_channel_of_unknown_origin() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.flaky_admin(c.owner.clone(), "owner").await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    owner.engine.adopt(c.here()).await.unwrap();
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert!(sent.invited.is_empty());
    let (at, error) = sent.stopped.unwrap();
    assert_eq!((at.as_str(), error.kind), ("announcements", ErrorKind::NotFound));
    assert_eq!(error.code, CHANNEL_NOT_HERE);
    assert_eq!(knobs.history_tries(), 0);

    knobs.creator_unknown.store(false, Ordering::SeqCst);
    let all = ["announcements", "files", "general", "talk"];
    c.write_status(&[(&carol.id, c.clock.now(), &all)]).await;
    owner.settle().await;
    // A sync's worth of time later, not the minute a person-related stop
    // waits, the invitations go out.
    c.clock.advance(LOOK_AGAIN);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
}

/// The owner of one community is a member of another. A server lists the
/// other's channel in the first, and an account of its own applies there: an
/// approval must not hand over the other's messages, or let the account in.
#[tokio::test]
async fn an_approval_gives_nothing_of_another_communitys_channel() {
    for (service, known) in SERVICES_KNOWN {
        let case = format!("{service}, known: {known}");
        let c = Community::new("approval").await;
        let owner = c.owner_app().await;
        let earlier = one_message_each(&c, &owner, "以前的").await;
        let mut other = Community::by(service, c.server.clone(), c.clock.clone(), "approval").await;
        owner.engine.adopt(other.here()).await.unwrap();
        other.show_as_channel("general", c.room("general")).await;
        owner.settle().await;
        let knobs = Knobs::default();
        knobs.creator_unknown.store(!known, Ordering::SeqCst);
        let owner = owner.restart_flaky(&c, &knobs).await;
        owner.engine.begin().await.unwrap();

        let eve = other.cross_signed_member("eve").await;
        eve.engine.apply(other.here(), None).await.unwrap();
        owner.settle().await;
        knobs.creator_unknown.store(false, Ordering::SeqCst);
        let sent = owner.engine.approve(&other.space, &eve.id, &()).await.unwrap();
        if known {
            assert_eq!(sent.stopped, None, "{case}");
            assert_eq!(sent.invited, ["announcements", "files", "talk"], "{case}");
        } else {
            assert_eq!(sent.invited, ["announcements", "files"], "{case}");
            let (at, error) = sent.stopped.unwrap();
            assert_eq!((at.as_str(), error.kind), ("general", ErrorKind::NotFound), "{case}");
        }
        eve.settle().await;
        assert_eq!(
            membership_in(&c.owner, c.room("general"), &eve.id).await,
            None,
            "{case}"
        );
        // Even if she gets into the channel some other way.
        c.server.force_join(c.room("general"), &eve.id).unwrap();
        eve.settle().await;
        for (key, event) in earlier.iter().filter(|(key, _)| key == "general") {
            assert!(!readable(&eve, c.room(key), event).await, "{case}");
        }
    }
}

/// New members get every message of the announcements. The server lists a
/// chat channel as those, for its account to get older messages of the chat
/// than the community keeps. The approver's device may learn what the rooms
/// are before or while it invites.
#[tokio::test]
async fn an_approval_takes_no_chat_for_the_announcements() {
    for known in [true, false] {
        let mut c = Community::new("approval").await;
        let (owner, knobs) = c.flaky_admin(c.owner.clone(), "owner").await;
        knobs.creator_unknown.store(!known, Ordering::SeqCst);
        owner.engine.adopt(c.here()).await.unwrap();
        owner.settle().await;
        let (chat, announcements) = (c.room("talk").clone(), c.room("announcements").clone());
        c.rooms.insert("talk".to_owned(), announcements);
        c.show_as_channel("announcements", &chat).await;
        let eve = c.cross_signed_member("eve").await;
        eve.engine.apply(c.here(), None).await.unwrap();
        owner.settle().await;

        knobs.creator_unknown.store(false, Ordering::SeqCst);
        let sent = owner.engine.approve(&c.space, &eve.id, &()).await.unwrap();
        if known {
            assert_eq!(sent.invited, ["files", "general"]);
            assert_eq!(sent.stopped, None);
        } else {
            assert!(sent.invited.is_empty());
            let (at, error) = sent.stopped.unwrap();
            assert_eq!((at.as_str(), error.kind), ("announcements", ErrorKind::NotFound));
            // It goes on with the others.
            let all = ["announcements", "files", "general", "talk"];
            c.write_status(&[(&eve.id, c.clock.now(), &all)]).await;
            owner.settle().await;
            c.clock.advance(RETRY_AFTER);
            owner.engine.tick().await.unwrap();
        }
        eve.settle().await;
        for (room, let_in) in [
            (c.room("files"), true),
            (c.room("general"), true),
            (&chat, false),
            (c.room("talk"), false),
        ] {
            let membership = membership_in(&c.owner, room, &eve.id).await;
            assert_eq!(membership, let_in.then_some(Membership::Join), "known: {known}");
        }
    }
}
