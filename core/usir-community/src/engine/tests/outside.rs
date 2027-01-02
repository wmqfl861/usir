// SPDX-License-Identifier: AGPL-3.0-only

//! Communities the account is not in: it was invited to them or applied, on
//! this device or on another one. The app lists them with what came along
//! for as long as the invitation or the application stands, and does
//! nothing on that word.

use usir_types::archive::record_kind;
use usir_types::matrix::ReplacedState;

use super::*;

impl Community {
    /// The owner invites `user` into the space.
    pub(super) async fn invites(&self, user: &UserId) {
        self.owner.invite(&self.space, user).await.unwrap();
    }

    fn knocked(&self) -> SyncItem {
        SyncItem::Knocked {
            room_id: self.space.clone(),
        }
    }

    /// Two devices of an applicant from another server than the
    /// community's.
    async fn two_devices_of_a_remote_applicant(&self) -> [(Member, Knobs); 2] {
        self.two_devices_of("dave").await
    }

    async fn two_devices_of(&self, applicant: &str) -> [(Member, Knobs); 2] {
        let devices = [self.flaky_member(applicant).await, self.flaky_member(applicant).await];
        for (_, knobs) in &devices {
            *knobs.creator.lock().unwrap() = Some(elsewhere_service());
        }
        devices[0].0.engine.apply(self.elsewhere(), None).await.unwrap();
        for (device, _) in &devices {
            device.settle().await;
            assert_eq!(device.state(self), Some(CommunityState::Applied));
        }
        self.clock.advance(Duration::from_secs(5));
        devices
    }

    /// The community's server tells `device`, or all devices of `applicant`,
    /// that the application was turned down just now. The applicant's own
    /// server does not hear of it: the knock stays.
    fn turn_down(&self, applicant: &UserId, device: Option<&Member>) {
        self.tell(applicant, device, "refused");
    }

    /// The same for an application that ended with `outcome`.
    fn tell(&self, applicant: &UserId, device: Option<&Member>, outcome: &str) {
        let device = device.map(|d| d.client.session().unwrap().device_id);
        let now = self.clock.now();
        let event_id = format!("$ended-{}", now.as_millis());
        let content = closing(&self.space, ELSEWHERE, outcome, &event_id, now, Some("名额满了"));
        self.server
            .send_plain_to_device(
                &elsewhere_service(),
                applicant,
                device.as_ref(),
                events::APPLICATION_CLOSED,
                content,
            )
            .unwrap();
    }
}

fn elsewhere_service() -> UserId {
    UserId::new(format!("@usir-service:{ELSEWHERE}"))
}

impl Member {
    /// Where the app shows the user with the community; `None` if it does
    /// not list it.
    pub(super) fn state(&self, c: &Community) -> Option<CommunityState> {
        self.engine.view(&c.space).map(|view| view.state)
    }

    /// The app gets to `items`, which a sync has brought.
    async fn gets_to(&self, items: &[SyncItem]) {
        for item in items {
            self.engine.handle(item).await.unwrap();
        }
    }

    /// What the archive keeps of the community: which kinds of records.
    async fn records(&self, c: &Community) -> Vec<&'static str> {
        let mut kinds = Vec::new();
        for prefix in [RECORD_PREFIX, DEVICE_RECORD_PREFIX] {
            let records = self.archive.records(ARCHIVE_MODULE, prefix).await.unwrap();
            if records.iter().any(|(key, _)| *key == format!("{prefix}{}", c.space)) {
                kinds.push(prefix);
            }
        }
        kinds
    }

    /// What the backup of this device has now: what matters only on one
    /// device is not in it.
    pub(super) async fn backup(&self) -> Arc<MemoryArchive> {
        let backup = Arc::new(MemoryArchive::new());
        self.back_up_into(&backup).await;
        backup
    }

    async fn back_up_into(&self, archive: &MemoryArchive) {
        let records = self.archive.records(ARCHIVE_MODULE, "").await.unwrap();
        let carried = |key: &str| record_kind(ARCHIVE_MODULE, key).unwrap().carried;
        let records = records.into_iter().filter(|(key, _)| carried(key));
        let records = records.map(|(key, value)| Mutation::SetRecord {
            module: ARCHIVE_MODULE.to_owned(),
            key,
            value: Some(value),
        });
        archive.commit(records.collect()).await.unwrap();
    }

    /// A new phone of the account that starts with `backup`, before its
    /// first sync.
    pub(super) async fn new_phone(&self, c: &Community, backup: Arc<MemoryArchive>) -> Member {
        self.new_flaky_phone(c, backup, &Knobs::default()).await
    }

    /// The same for a [`Flaky`] device.
    pub(super) async fn new_flaky_phone(&self, c: &Community, backup: Arc<MemoryArchive>, knobs: &Knobs) -> Member {
        let client = Flaky {
            inner: c.server.logged_in_client(self.id.localpart().unwrap()).await,
            knobs: knobs.clone(),
        };
        let phone = Member::new(c, client, backup, self.id.clone());
        phone.engine.begin().await.unwrap();
        phone
    }
}

#[tokio::test]
async fn an_invitation_lists_the_community_with_what_came_along() {
    let c = Community::new("approval").await;
    let picture = "mxc://usir.test/book";
    let avatar = StateEvent::new("m.room.avatar", json!({ "url": picture }));
    for state in [topic("每周一本"), avatar] {
        c.owner.send_state(&c.space, state).await.unwrap();
    }
    let dave = c.member("dave").await;
    c.invites(&dave.id).await;
    assert_eq!(dave.settle().await, [Update::Changed(c.space.clone())]);

    // No sync brings the invitation to this device again.
    let restarted = dave.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    for dave in [&dave, &restarted] {
        let view = dave.view(&c);
        assert_eq!(view.state, CommunityState::Invited);
        assert_eq!(view.name, "读书会");
        assert_eq!(view.description.as_deref(), Some("每周一本"));
        // The server that has it would learn that somebody looks at it.
        assert_eq!(view.avatar, None);
        assert_eq!(view.join_mode, Some(JoinMode::Approval));
        assert_eq!(view.community, c.here());
        assert_eq!(view.since, None);
        assert_eq!((view.channels, view.actions), (vec![], vec![]));
        assert_eq!(dave.rules(&c), UNSET);
    }

    // It waits for the user.
    let own = membership_in(&c.owner, &c.space, &dave.id).await;
    assert_eq!(own, Some(Membership::Invite));
    let community = restarted.view(&c).community;
    restarted.engine.join(community).await.unwrap();
    let view = restarted.view(&c);
    assert_eq!((view.state, view.channels.len()), (CommunityState::Member, 4));
    assert_eq!(view.avatar.as_deref(), Some(picture));
}

/// The app shows who sent the invitation by the name they give themselves,
/// and has a handle to block them with, but not their account.
#[tokio::test]
async fn an_invitation_says_who_sent_it() {
    let c = Community::new("approval").await;
    let owner = user("owner");
    c.server.set_global_name(&owner, Some("老王")).unwrap();
    let dave = c.member("dave").await;
    c.invites(&dave.id).await;
    dave.settle().await;
    let restarted = dave.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    for dave in [&dave, &restarted] {
        let by = dave.view(&c).invited_by.expect("known");
        assert_eq!(
            (by.user_id.clone(), by.display_name.as_deref()),
            (owner.clone(), Some("老王"))
        );
        assert_eq!(dave.engine.member(&c.space, &by.handle), Some(owner.clone()));
        assert!(!by.handle.contains("owner"));
        // The same one every time, also in the list.
        assert_eq!(dave.view(&c).invited_by, Some(by.clone()));
        assert_eq!(dave.engine.communities()[0].invited_by, Some(by));
    }

    // Another admin, who has no name, invites the account once more.
    let carol = user("carol");
    let admin = c.server.logged_in_client("carol").await;
    c.server.force_join(&c.space, &carol).unwrap();
    c.server.set_global_name(&carol, None).unwrap();
    admin.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    let by = dave.view(&c).invited_by.expect("known");
    assert_eq!((by.user_id, by.display_name), (carol.clone(), None));
    assert_eq!(dave.engine.member(&c.space, &by.handle), Some(carol));

    // Once accepted, or gone, there is nobody to name.
    dave.engine.join(c.here()).await.unwrap();
    assert_eq!(dave.view(&c).invited_by, None);
    dave.settle().await;
    assert_eq!(dave.view(&c).invited_by, None);
    let erin = c.member("erin").await;
    c.invites(&erin.id).await;
    erin.settle().await;
    let handle = erin.view(&c).invited_by.expect("known").handle;
    erin.engine.leave(&c.space).await.unwrap();
    assert_eq!(erin.engine.member(&c.space, &handle), None);
}

/// The phone's own store fails at the moment when a sync brings a community.
/// The app hands the item over once more, and nothing is missing.
#[tokio::test]
async fn a_community_is_not_missed_because_the_store_failed() {
    let c = Community::new("open").await;
    let (alice, hers) = c.flaky_member("alice").await;
    let (dave, his) = c.flaky_member("dave").await;
    alice.client.join_via(&c.space, &[SERVER.to_owned()]).await.unwrap();
    c.invites(&dave.id).await;
    for (phone, knobs, state) in [
        (alice, hers, CommunityState::Member),
        (dave, his, CommunityState::Invited),
    ] {
        let unreadable = || knobs.unreadable.lock().unwrap();
        unreadable().insert(events::SETTINGS);
        for item in phone.client.sync_once(Duration::ZERO).await.unwrap() {
            if phone.engine.handle(&item).await.is_err() {
                assert_eq!(phone.engine.communities(), []);
                unreadable().clear();
                phone.engine.handle(&item).await.unwrap();
            }
        }
        assert_eq!(phone.state(&c), Some(state));
        assert_eq!(phone.view(&c).name, "读书会");
    }
}

/// Whoever the user blocked cannot put a community on the list. What the
/// user asked for goes on, whoever does it.
#[tokio::test]
async fn invitations_from_blocked_accounts_do_not_show() {
    let c = Community::new("approval").await;
    let (dave, erin, frank) = (c.member("dave").await, c.member("erin").await, c.member("frank").await);
    for account in [&dave, &erin] {
        account.contacts.block(&user("owner"));
    }
    c.invites(&dave.id).await;
    assert_eq!(dave.settle().await, []);
    assert_eq!(dave.engine.communities(), []);
    assert_eq!(dave.records(&c).await, [""; 0]);
    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    dave.settle().await;
    assert_eq!(dave.engine.communities(), []);

    erin.engine.apply(c.here(), None).await.unwrap();
    c.invites(&erin.id).await;
    for (key, ..) in CHANNELS {
        c.owner.invite(c.room(key), &erin.id).await.unwrap();
    }
    erin.settle().await;
    assert_eq!(erin.state(&c), Some(CommunityState::Member));
    assert_eq!(c.channels_of(&erin.id).await, [Some(Membership::Join); 4]);

    // The chats cannot say: it shows.
    frank.contacts.broken.store(true, Ordering::SeqCst);
    c.invites(&frank.id).await;
    frank.settle().await;
    assert_eq!(frank.state(&c), Some(CommunityState::Invited));

    // What somebody else sent before stays, also after a restart.
    frank.contacts.broken.store(false, Ordering::SeqCst);
    let carol = c.server.logged_in_client("carol").await;
    c.server.force_join(&c.space, &user("carol")).unwrap();
    frank.contacts.block(&user("carol"));
    carol.invite(&c.space, &frank.id).await.unwrap();
    assert_eq!(frank.settle().await, []);
    let frank = frank.restart(&c).await;
    frank.engine.begin().await.unwrap();
    let by = frank.view(&c).invited_by.expect("known");
    assert_eq!(by.user_id, user("owner"));
}

/// The invitations to the channels came before the user accepted the one to
/// the community, and the app was closed in between.
#[tokio::test]
async fn accepting_after_a_restart_brings_the_user_into_the_channels() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "以前的消息").await;
    let dave = c.cross_signed_member("dave").await;
    let sent = owner.engine.invite(&c.space, &dave.id, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
    dave.settle().await;
    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    assert_eq!(c.channels_of(&dave.id).await, [Some(Membership::Invite); 4]);

    dave.engine.join(c.here()).await.unwrap();
    assert_eq!(c.channels_of(&dave.id).await, [Some(Membership::Join); 4]);
    reads_every_channel(&c, &dave, &earlier).await;
}

/// A channel that the member's app could not join for good shows the
/// invitation, and is not tried over and over.
#[tokio::test]
async fn a_channel_that_refuses_an_invited_member_shows_the_invitation() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let (phone, knobs) = c.flaky_admin(c.server.logged_in_client("dave").await, "dave").await;
    owner.engine.invite(&c.space, &phone.id, &()).await.unwrap();
    phone.settle().await;
    let phone = phone.restart_flaky(&c, &knobs).await;
    phone.engine.begin().await.unwrap();

    // The user accepts on another device, whose app is closed right away.
    c.member("dave").await.client.join(&c.space).await.unwrap();
    knobs.joins_over_limit.store(1, Ordering::SeqCst);
    phone.settle().await;
    c.owner.send_state(&c.space, topic("每周一本")).await.unwrap();
    phone.settle().await;
    let access = ["announcements", "files", "general", "talk"].map(|key| phone.access(&c, key));
    assert_eq!(access, [ChannelAccess::Invited, full(), full(), full()]);
    let own = membership_in(&c.owner, c.room("announcements"), &phone.id).await;
    assert_eq!(own, Some(Membership::Invite));
}

/// The app takes itself to be in a channel, yet the server has it out and
/// invites it back in. The invitation means it is not in the channel, so the
/// app forgets what it thought and joins afresh, rather than staying out for
/// good.
#[tokio::test]
async fn an_invitation_takes_a_seemingly_joined_channel_back_in() {
    let c = Community::new("approval").await;
    let dave = c.joined("dave").await;
    let general = c.room("general").clone();
    // As far as the app knows, it is in the channel.
    assert!(matches!(dave.access(&c, "general"), ChannelAccess::Joined { .. }));
    assert_eq!(
        membership_in(&c.owner, &general, &dave.id).await,
        Some(Membership::Join)
    );

    // On the server it is out and invited back, but no sync has said so: the
    // app still believes it is in.
    dave.client.leave(&general).await.unwrap();
    c.owner.invite(&general, &dave.id).await.unwrap();
    assert_eq!(
        membership_in(&c.owner, &general, &dave.id).await,
        Some(Membership::Invite)
    );
    assert!(matches!(dave.access(&c, "general"), ChannelAccess::Joined { .. }));

    let invited = SyncItem::Invited {
        room_id: general.clone(),
        inviter: Some(user("owner")),
    };
    dave.engine.handle(&invited).await.unwrap();

    // It joined the channel afresh instead of staying out.
    assert_eq!(
        membership_in(&c.owner, &general, &dave.id).await,
        Some(Membership::Join)
    );
    assert!(matches!(dave.access(&c, "general"), ChannelAccess::Joined { .. }));
}

#[tokio::test]
async fn a_declined_invitation_leaves_nothing_behind() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    c.invites(&dave.id).await;
    dave.settle().await;
    assert_eq!(dave.records(&c).await, [RECORD_PREFIX, DEVICE_RECORD_PREFIX]);
    // The app looked at it.
    assert_eq!(dave.engine.members(&c.space).map(|m| m.len()), Some(1));

    let updates = dave.engine.leave(&c.space).await.unwrap();
    assert_eq!(updates, [Update::Changed(c.space.clone())]);
    {
        let inner = dave.engine.lock();
        assert!(!inner.invitations.contains_key(&c.space));
        assert!(inner.handles.is_empty());
        assert!(inner.handle_of.is_empty());
    }
    let own = membership_in(&c.owner, &c.space, &dave.id).await;
    assert_eq!(own, Some(Membership::Leave));
    for _ in 0..2 {
        assert_eq!(dave.state(&c), None);
        assert_eq!(dave.engine.communities(), []);
        assert_eq!(dave.records(&c).await, [""; 0]);
        // The event of it comes with the next sync.
        dave.settle().await;
    }

    // Invited again, it is on the list again.
    c.invites(&dave.id).await;
    dave.settle().await;
    assert_eq!(dave.state(&c), Some(CommunityState::Invited));
}

/// Declined on another device, taken back by the owner, or the account
/// banned: whatever ends the invitation takes the community off the list.
/// To be done with a community takes no more than a login, and that is what
/// an account still has that the operator of its server has suspended.
#[tokio::test]
async fn a_suspended_account_can_decline_withdraw_and_leave() {
    let c = Community::new("approval").await;
    let open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
    let [invited, applicant, member] = [
        c.member("dave").await,
        c.member("erin").await,
        open.member("alice").await,
    ];
    c.invites(&invited.id).await;
    applicant.engine.apply(c.here(), None).await.unwrap();
    member.engine.join(open.here()).await.unwrap();
    open.reconcile_join(&member.id);
    for (one, community, state) in [
        (&invited, &c, CommunityState::Invited),
        (&applicant, &c, CommunityState::Applied),
        (&member, &open, CommunityState::Member),
    ] {
        one.settle().await;
        assert_eq!(one.state(community), Some(state));
        c.server.set_suspended(&one.id, true);
        one.engine.leave(&community.space).await.unwrap();
        let own = membership_in(&community.owner, &community.space, &one.id).await;
        assert_eq!(own, Some(Membership::Leave));
        one.settle().await;
        assert!(matches!(one.state(community), None | Some(CommunityState::Left)));
    }
}

/// Whoever is not in does not know who the admins are, or not any more. A ban
/// by one of them is not the operator's for that.
#[tokio::test]
async fn who_is_not_in_knows_whether_the_operator_banned_them() {
    let c = Community::new("approval").await;
    // Members who left before there was the admin, and applicants who were
    // approved, whom nobody tells how the application ended.
    let mut outside = Vec::new();
    for name in ["dave", "erin"] {
        let member = c.insider(name).await;
        member.engine.leave(&c.space).await.unwrap();
        member.settle().await;
        outside.push(member);
    }
    let admin = c.admin_app("admin").await;
    for name in ["frank", "grace"] {
        let applicant = c.cross_signed_member(name).await;
        applicant.engine.apply(c.here(), None).await.unwrap();
        applicant.settle().await;
        c.invites(&applicant.id).await;
        outside.push(applicant);
    }
    for (n, account) in outside.into_iter().enumerate() {
        let by_operator = n % 2 == 1;
        match by_operator {
            true => c.service.ban(&c.space, &account.id, Some("发广告")).await.unwrap(),
            false => admin.client.ban(&c.space, &account.id, Some("发广告")).await.unwrap(),
        }
        account.settle().await;
        let banned = CommunityState::Banned { by_operator };
        assert_eq!(account.state(&c), Some(banned), "{}", account.id);
        let account = account.restart(&c).await;
        account.engine.begin().await.unwrap();
        assert_eq!(account.state(&c), Some(banned), "{}", account.id);

        // Whoever lifts it, nobody removed them.
        c.owner.unban(&c.space, &account.id, None).await.unwrap();
        assert!(changed(&account.settle().await, &c.space));
        assert_eq!(account.state(&c), Some(CommunityState::Left), "{}", account.id);
    }
}

#[tokio::test]
async fn an_invitation_that_ends_elsewhere_leaves_nothing_behind() {
    let c = Community::new("approval").await;
    for end in ["declined", "taken back", "banned"] {
        let (phone, tablet) = (c.member("dave").await, c.member("dave").await);
        c.invites(&phone.id).await;
        phone.settle().await;
        tablet.settle().await;
        assert_eq!(phone.state(&c), Some(CommunityState::Invited), "{end}");
        match end {
            "declined" => drop(tablet.engine.leave(&c.space).await.unwrap()),
            "taken back" => c.owner.kick(&c.space, &phone.id, None).await.unwrap(),
            _ => c.owner.ban(&c.space, &phone.id, Some("发广告")).await.unwrap(),
        }
        for device in [&phone, &tablet] {
            device.settle().await;
            assert_eq!(device.state(&c), None, "{end}");
            assert_eq!(device.records(&c).await, [""; 0], "{end}");
        }
    }

    // No server tells an account of another one of a ban, but the user can
    // take it off.
    let erin = c.member("erin").await;
    c.server.make_remote_applicant(&erin.id);
    c.invites(&erin.id).await;
    erin.settle().await;
    c.owner.ban(&c.space, &erin.id, None).await.unwrap();
    erin.settle().await;
    assert_eq!(erin.state(&c), Some(CommunityState::Invited));
    erin.engine.leave(&c.space).await.unwrap();
    assert_eq!(erin.state(&c), None);
    assert_eq!(erin.records(&c).await, [""; 0]);
}

/// Of a community that the account was in, the phone has more than the
/// invitation: it stays on the list, and what comes along changes nothing.
#[tokio::test]
async fn a_former_member_keeps_the_community_when_an_invitation_ends() {
    let c = Community::new("approval").await;
    let dave = c.insider("dave").await;
    for declined in [true, false] {
        let known = dave.view(&c).description;
        dave.engine.leave(&c.space).await.unwrap();
        dave.settle().await;
        assert_eq!(dave.state(&c), Some(CommunityState::Left));
        let since = topic(if declined { "换了一个" } else { "又换了一个" });
        c.owner.send_state(&c.space, since).await.unwrap();
        c.invites(&dave.id).await;
        dave.settle().await;
        let view = dave.view(&c);
        assert_eq!((view.state, view.channels.len()), (CommunityState::Invited, 4));
        assert_eq!(view.description, known);
        if declined {
            dave.engine.leave(&c.space).await.unwrap();
        } else {
            c.owner.kick(&c.space, &dave.id, None).await.unwrap();
        }
        dave.settle().await;
        let view = dave.view(&c);
        assert_eq!((view.state, view.channels.len()), (CommunityState::Left, 4));

        c.invites(&dave.id).await;
        dave.settle().await;
        dave.engine.join(c.here()).await.unwrap();
        dave.settle().await;
        assert_eq!(dave.state(&c), Some(CommunityState::Member));
    }
    // Taking an invitation back removes nobody; this does.
    c.owner.kick(&c.space, &dave.id, None).await.unwrap();
    dave.settle().await;
    assert!(matches!(dave.state(&c), Some(CommunityState::Removed { .. })));
}

#[tokio::test]
async fn invitations_to_other_rooms_list_no_community() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.flaky_member("alice").await;
    let mallory = c.server.logged_in_client("mallory").await;
    // A direct chat that also looks like a community, a room like any
    // other, and a space whose creator the servers do not say.
    let chat = vec![
        settings("open"),
        StateEvent::new(events::DIRECT_CHAT_MARKER, json!({ "v": 1 })),
    ];
    let broken = vec![StateEvent::new(events::SETTINGS, json!({ "v": 1 }))];
    for initial_state in [chat, broken, Vec::new()] {
        let request = CreateRoom {
            name: Some("读书会".into()),
            initial_state,
            invite: vec![alice.id.clone()],
            ..CreateRoom::default()
        };
        mallory.create_room(request).await.unwrap();
        assert_eq!(alice.settle().await, []);
    }
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    c.invites(&alice.id).await;
    assert_eq!(alice.settle().await, []);
    assert_eq!(alice.engine.communities(), []);
}

/// What came along is signed by nobody. The app shows it until the user is
/// in, and lets no channel go unencrypted on its word.
#[tokio::test]
async fn made_up_settings_do_not_count_once_the_user_is_in() {
    let c = Community::new("approval").await;
    let (dave, knobs) = c.flaky_member("dave").await;
    let made_up = settings("open").content;
    knobs.held.lock().unwrap().insert(events::SETTINGS.into(), made_up);
    let service = UserId::new(format!("@usir-service:{ELSEWHERE}"));
    *knobs.creator.lock().unwrap() = Some(service);
    c.invites(&dave.id).await;
    dave.settle().await;
    let view = dave.view(&c);
    assert_eq!(view.join_mode, Some(JoinMode::Open));
    assert_eq!(view.community, c.elsewhere());

    // In, but this device cannot read the space yet.
    *knobs.creator.lock().unwrap() = None;
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    dave.engine.join(view.community).await.unwrap();
    let view = dave.view(&c);
    assert_eq!((view.state, view.join_mode), (CommunityState::Member, None));
    assert_eq!(view.name, "读书会");

    knobs.state_unreadable.store(false, Ordering::SeqCst);
    dave.settle().await;
    let view = dave.view(&c);
    assert_eq!(view.join_mode, Some(JoinMode::Approval));
    assert_eq!(view.community, c.here());
}

/// The user applied on the phone. The tablet shows it too, and both go in
/// with the approval.
#[tokio::test]
async fn an_application_shows_on_every_device() {
    let c = Community::new("approval").await;
    let picture = "mxc://usir.test/book";
    let avatar = StateEvent::new("m.room.avatar", json!({ "url": picture }));
    c.owner.send_state(&c.space, avatar).await.unwrap();
    let owner = c.owner_app().await;
    let phone = c.cross_signed_member("dave").await;
    let tablet = c.member("dave").await;
    phone.engine.apply(c.here(), Some("想一起读书")).await.unwrap();
    for device in [&phone, &tablet] {
        device.settle().await;
        let view = device.view(&c);
        assert_eq!((view.state, view.name.as_str()), (CommunityState::Applied, "读书会"));
        assert_eq!(view.avatar.as_deref(), Some(picture));
        assert!(device.shown_encrypted(&c));
    }
    owner.settle().await;
    let sent = owner.engine.approve(&c.space, &phone.id, &()).await.unwrap();
    assert_eq!(sent.stopped, None);
    for device in [&tablet, &phone] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Member));
        assert_eq!(device.rules(&c), c.encrypted_rules());
    }
}

#[tokio::test]
async fn a_refused_or_withdrawn_application_ends_on_every_device() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let (phone, tablet) = (c.cross_signed_member("dave").await, c.member("dave").await);
    for (withdrawn, end) in [(false, CommunityState::Rejected), (true, CommunityState::Left)] {
        phone.engine.apply(c.here(), None).await.unwrap();
        tablet.settle().await;
        assert_eq!(tablet.state(&c), Some(CommunityState::Applied));
        if withdrawn {
            phone.engine.leave(&c.space).await.unwrap();
        } else {
            owner.settle().await;
            owner.engine.reject(&c.space, &phone.id, None).await.unwrap();
        }
        for device in [&tablet, &phone] {
            device.settle().await;
            assert_eq!(device.state(&c), Some(end), "withdrawn: {withdrawn}");
        }
    }
}

/// The sync under way still has an application that the user withdrew on
/// this device in the meantime.
#[tokio::test]
async fn a_late_word_of_an_application_does_not_stay() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    dave.engine.leave(&c.space).await.unwrap();
    dave.engine.handle(&c.knocked()).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.state(&c), Some(CommunityState::Left));

    // The user applied again before it came: the older leave comes with the
    // approval of the new application, which the app accepts.
    let erin = c.member("erin").await;
    erin.engine.apply(c.here(), None).await.unwrap();
    erin.engine.leave(&c.space).await.unwrap();
    erin.engine.apply(c.here(), None).await.unwrap();
    erin.engine.handle(&c.knocked()).await.unwrap();
    c.invites(&erin.id).await;
    erin.settle().await;
    assert_eq!(erin.state(&c), Some(CommunityState::Member));

    // The app took it back itself: the community's server had turned it down.
    let c = Community::new("approval").await;
    let [(carol, _), _] = c.two_devices_of_a_remote_applicant().await;
    c.turn_down(&carol.id, Some(&carol));
    carol
        .gets_to(&carol.client.sync_once(Duration::ZERO).await.unwrap())
        .await;
    carol.gets_to(&[c.knocked()]).await;
    assert_eq!(carol.state(&c), Some(CommunityState::Rejected));
}

/// What the user took back or declined was still in the first sync of a new
/// phone, which the app got to later, or once more because the disk was full.
/// When it closes before it has stored that sync, the first one that it gets
/// then has nothing of what the account left itself. Only somebody who was a
/// member keeps the community once they have declined.
#[tokio::test]
async fn what_the_user_ended_during_the_first_sync_is_over() {
    for (invited, closes) in [(false, false), (false, true), (true, false), (true, true)] {
        let c = Community::new("approval").await;
        let mut dave = if invited {
            let before = c.insider("dave").await;
            before.engine.leave(&c.space).await.unwrap();
            before.new_phone(&c, before.backup().await).await
        } else {
            c.member("dave").await
        };
        match invited {
            true => c.invites(&dave.id).await,
            false => drop(dave.engine.apply(c.here(), None).await.unwrap()),
        }
        let items = dave.client.sync_once(Duration::ZERO).await.unwrap();
        if invited {
            dave.gets_to(&items).await;
            assert_eq!(dave.state(&c), Some(CommunityState::Invited));
        }
        dave.engine.leave(&c.space).await.unwrap();
        dave.gets_to(&items).await;
        assert_eq!(dave.state(&c), Some(CommunityState::Left));

        if closes {
            dave = dave.restart(&c).await;
            dave.engine.begin().await.unwrap();
            dave.settle().await;
            assert_eq!(dave.state(&c), Some(CommunityState::Left));
        }
        // What their tablet does later counts.
        let tablet = c.member("dave").await;
        tablet.engine.apply(c.here(), None).await.unwrap();
        dave.settle().await;
        assert_eq!(dave.state(&c), Some(CommunityState::Applied));
    }
}

/// The server of an applicant from elsewhere never hears that the
/// community turned the application down: it goes on telling new devices of
/// it. What the community's server said stays, until the user applies again.
#[tokio::test]
async fn a_new_phone_does_not_take_a_refused_application_for_a_new_one() {
    let c = Community::new("approval").await;
    let [(dave, knobs), _] = c.two_devices_of_a_remote_applicant().await;
    // It cannot be taken back at the applicant's own server.
    knobs.leaves_to_fail.store(1, Ordering::SeqCst);
    c.turn_down(&dave.id, Some(&dave));
    dave.settle().await;
    assert_eq!(dave.state(&c), Some(CommunityState::Rejected));
    let there = membership_in(&c.owner, &c.space, &dave.id).await;
    assert_eq!(there, Some(Membership::Knock));
    assert_eq!(dave.engine.handle(&c.knocked()).await.unwrap(), []);
    let phone = dave.new_phone(&c, dave.backup().await).await;
    phone.settle().await;
    for device in [&dave, &phone] {
        assert_eq!(device.state(&c), Some(CommunityState::Rejected));
    }
    dave.engine.apply(c.elsewhere(), None).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.state(&c), Some(CommunityState::Applied));

    // The community's own server knows better: this is a new application.
    let erin = c.member("erin").await;
    erin.engine.apply(c.here(), None).await.unwrap();
    c.closed(&erin.id, "refused", "$refused-erin", None);
    erin.settle().await;
    assert_eq!(erin.state(&c), Some(CommunityState::Rejected));
    let there = membership_in(&c.owner, &c.space, &erin.id).await;
    assert_eq!(there, Some(Membership::Knock), "nothing to take back");
    erin.engine.handle(&c.knocked()).await.unwrap();
    assert_eq!(erin.state(&c), Some(CommunityState::Applied));
}

/// The applicant's own server does not hear how an application to a
/// community on another one ended. The first device to be told takes it
/// back there, and every device shows what the community's server said.
#[tokio::test]
async fn an_application_turned_down_elsewhere_ends_at_the_applicants_server() {
    let c = Community::new("approval").await;
    let [(dave, _), (tablet, knobs)] = c.two_devices_of_a_remote_applicant().await;
    c.turn_down(&dave.id, Some(&dave));
    assert_eq!(dave.settle().await, [Update::Changed(c.space.clone())]);
    let there = membership_in(&c.owner, &c.space, &dave.id).await;
    assert_eq!(there, Some(Membership::Leave));
    // The other device is told after the application was taken back, which
    // was earlier by the clock of the applicant's server.
    tablet.settle().await;
    assert_eq!(tablet.state(&c), Some(CommunityState::Left));
    c.clock.advance(Duration::from_secs(60));
    c.turn_down(&dave.id, Some(&tablet));
    knobs.leaves_to_fail.store(1, Ordering::SeqCst);
    tablet.settle().await;
    let tried = knobs.leaves_to_fail.load(Ordering::SeqCst);
    assert_eq!(tried, 1, "it asks the server for nothing");
    assert_eq!(dave.settle().await, []);
    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    for device in [&dave, &tablet] {
        let view = device.view(&c);
        assert_eq!(view.state, CommunityState::Rejected);
        assert_eq!(view.reason.as_deref(), Some("名额满了"));
    }
    let phone = dave.new_phone(&c, Arc::new(MemoryArchive::new())).await;
    phone.settle().await;
    assert_eq!(phone.state(&c), None);

    // One that waits there now is a new one.
    phone.engine.apply(c.elsewhere(), None).await.unwrap();
    for device in [&dave, &tablet, &phone] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Applied));
    }
}

/// Both devices are told, and both take the application back: the second
/// one finds nothing to take back, which is as good.
#[tokio::test]
async fn devices_told_together_know_that_the_application_was_taken_back() {
    let c = Community::new("approval").await;
    let [(dave, _), (tablet, _)] = c.two_devices_of_a_remote_applicant().await;
    c.turn_down(&dave.id, None);
    for device in [&dave, &tablet, &dave] {
        device.settle().await;
    }
    for device in [&dave, &tablet] {
        let device = device.restart(&c).await;
        device.engine.begin().await.unwrap();
        assert_eq!(device.state(&c), Some(CommunityState::Rejected));
        device.engine.handle(&c.knocked()).await.unwrap();
        assert_eq!(device.state(&c), Some(CommunityState::Applied));
    }
}

/// What happens to the account after it was turned down counts, also when
/// this device hears only of the last of it.
#[tokio::test]
async fn what_happens_after_a_refusal_counts() {
    let c = Community::new("approval").await;
    let [(dave, _), (tablet, _)] = c.two_devices_of_a_remote_applicant().await;
    c.turn_down(&dave.id, None);
    for device in [&dave, &tablet, &dave] {
        device.settle().await;
    }
    c.invites(&dave.id).await;
    tablet.engine.join(c.elsewhere()).await.unwrap();
    for item in dave.client.sync_once(Duration::ZERO).await.unwrap() {
        if !matches!(item, SyncItem::Invited { .. }) {
            dave.engine.handle(&item).await.unwrap();
        }
    }
    assert_eq!(dave.state(&c), Some(CommunityState::Member));

    let [(erin, knobs), _] = c.two_devices_of("erin").await;
    knobs.leaves_to_fail.store(1, Ordering::SeqCst);
    c.turn_down(&erin.id, Some(&erin));
    erin.settle().await;
    c.clock.advance(Duration::from_secs(60));
    c.owner.ban(&c.space, &erin.id, Some("骚扰")).await.unwrap();
    erin.settle().await;
    let view = erin.view(&c);
    assert_eq!(view.state, CommunityState::Banned { by_operator: false });
    assert_eq!(view.reason.as_deref(), Some("骚扰"));
}

/// A notice may come late: the account's own server said since how a later
/// application ended, or the user declined an invitation.
#[tokio::test]
async fn a_late_notice_changes_nothing() {
    let c = Community::new("approval").await;
    let [(dave, _), _] = c.two_devices_of_a_remote_applicant().await;
    c.turn_down(&dave.id, Some(&dave));
    c.clock.advance(Duration::from_secs(60));
    c.owner.kick(&c.space, &dave.id, Some("第二次")).await.unwrap();
    let mut items = dave.client.sync_once(Duration::ZERO).await.unwrap();
    // As a server orders one sync.
    items.sort_by_key(|item| matches!(item, SyncItem::ToDevice(_)));
    for item in &items {
        dave.engine.handle(item).await.unwrap();
    }
    assert_eq!(dave.state(&c), Some(CommunityState::Rejected));
    assert_eq!(dave.view(&c).reason.as_deref(), Some("第二次"));

    let [(erin, _), _] = c.two_devices_of("erin").await;
    c.turn_down(&erin.id, Some(&erin));
    erin.settle().await;
    c.clock.advance(Duration::from_secs(60));
    c.invites(&erin.id).await;
    erin.settle().await;
    assert_eq!(erin.state(&c), Some(CommunityState::Invited));
    erin.engine.leave(&c.space).await.unwrap();
    c.turn_down(&erin.id, Some(&erin));
    erin.settle().await;
    assert_eq!(erin.state(&c), Some(CommunityState::Left));

    // On the community's own server the notice is never the first to say
    // so: the user withdrew.
    let frank = c.member("frank").await;
    frank.engine.apply(c.here(), None).await.unwrap();
    frank.engine.leave(&c.space).await.unwrap();
    c.closed(&frank.id, "refused", "$refused-frank", None);
    frank.settle().await;
    assert_eq!(frank.state(&c), Some(CommunityState::Left));
}

/// With somebody else of the applicant's server in the space, that server
/// hears of the end itself, before or after the notice comes. One that
/// waits there after that is a new one.
#[tokio::test]
async fn an_application_after_an_end_the_applicants_server_knows_of_is_a_new_one() {
    let banned = CommunityState::Banned { by_operator: false };
    for (outcome, state) in [("refused", CommunityState::Rejected), ("banned", banned)] {
        for told_first in [false, true] {
            let c = Community::new("approval").await;
            let [(dave, knobs), _] = c.two_devices_of_a_remote_applicant().await;
            if told_first {
                knobs.leaves_to_fail.store(1, Ordering::SeqCst);
                c.tell(&dave.id, Some(&dave), outcome);
                dave.settle().await;
            }
            let reason = Some("名额满了");
            match outcome {
                "banned" => c.owner.ban(&c.space, &dave.id, reason).await.unwrap(),
                _ => c.owner.kick(&c.space, &dave.id, reason).await.unwrap(),
            }
            dave.settle().await;
            if !told_first {
                c.tell(&dave.id, Some(&dave), outcome);
                dave.settle().await;
            }
            assert_eq!(dave.state(&c).as_ref(), Some(&state));
            dave.engine.handle(&c.knocked()).await.unwrap();
            assert_eq!(dave.state(&c), Some(CommunityState::Applied), "{outcome}, {told_first}");
        }
    }
}

/// The user applies again before the sync brings that the first
/// application was taken back. If they do on another device, the sync may
/// bring the new application alone.
#[tokio::test]
async fn an_application_right_after_a_refusal_stays() {
    for on_this_device in [true, false] {
        let c = Community::new("approval").await;
        let [(dave, _), _] = c.two_devices_of_a_remote_applicant().await;
        c.turn_down(&dave.id, Some(&dave));
        dave.gets_to(&dave.client.sync_once(Duration::ZERO).await.unwrap())
            .await;
        let dave = dave.restart(&c).await;
        dave.engine.begin().await.unwrap();
        assert_eq!(dave.state(&c), Some(CommunityState::Rejected));
        if on_this_device {
            dave.engine.apply(c.elsewhere(), None).await.unwrap();
            dave.settle().await;
        } else {
            dave.engine.handle(&c.knocked()).await.unwrap();
        }
        let view = dave.view(&c);
        assert_eq!(view.state, CommunityState::Applied);
        assert_eq!(view.since, on_this_device.then(|| c.clock.now()));
    }
}

/// The admin turned the user down, and let them in after all. The system
/// closed the app as it accepted the invitation. The user, whom it still
/// showed as an applicant, took the application back and applied again. All
/// this comes with one sync, in which their server does not say when they
/// applied.
#[tokio::test]
async fn an_application_after_a_join_that_nobody_heard_of_stays() {
    let c = Community::new("approval").await;
    let [(dave, _), _] = c.two_devices_of_a_remote_applicant().await;
    c.server.make_remote_applicant(&dave.id);
    c.owner.kick(&c.space, &dave.id, Some("名额满了")).await.unwrap();
    c.turn_down(&dave.id, None);
    c.invites(&dave.id).await;
    dave.client.join_via(&c.space, &[SERVER.to_owned()]).await.unwrap();
    dave.engine.leave(&c.space).await.unwrap();
    c.clock.advance(CLOCK_SKEW * 2);
    dave.engine.apply(c.elsewhere(), None).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.state(&c), Some(CommunityState::Applied));
    let there = membership_in(&c.owner, &c.space, &dave.id).await;
    assert_eq!(there, Some(Membership::Knock));
}

/// The user's tablet accepted the invitation before their phone heard of it.
/// That counts, also where the user had taken an application back on the phone
/// and applied again, and whoever is taken out right after that was a member.
#[tokio::test]
async fn an_invitation_accepted_on_the_tablet_counts_on_the_phone() {
    for removed in [false, true] {
        let c = Community::new("approval").await;
        let (phone, tablet) = (c.member("erin").await, c.member("erin").await);
        phone.engine.apply(c.here(), None).await.unwrap();
        if !removed {
            phone.engine.leave(&c.space).await.unwrap();
            phone.engine.apply(c.here(), None).await.unwrap();
        }
        c.invites(&phone.id).await;
        tablet.client.join(&c.space).await.unwrap();
        if removed {
            c.owner.kick(&c.space, &phone.id, Some("刷屏")).await.unwrap();
        }
        phone.settle().await;
        let state = match removed {
            true => CommunityState::Removed { by_operator: false },
            false => CommunityState::Member,
        };
        assert_eq!(phone.state(&c), Some(state));
    }
}

/// A new phone, on which the user applied once more, hears with its first sync
/// how the application before that ended: from the account's own server and
/// from the community's.
#[tokio::test]
async fn how_the_last_application_ended_says_nothing_about_this_one() {
    let c = Community::new("approval").await;
    let erin = c.member("erin").await;
    erin.engine.apply(c.here(), None).await.unwrap();
    let phone = c.member("erin").await;
    c.owner.kick(&c.space, &erin.id, Some("名额满了")).await.unwrap();
    let state = c.owner.room_state(&c.space).await.unwrap();
    let is_erin = |event: &&RoomEvent| event.state_key.as_deref() == Some(erin.id.as_str());
    let end = state.iter().find(is_erin).unwrap();
    c.closed(&erin.id, "refused", end.event_id.as_str(), Some("名额满了"));
    phone.engine.apply(c.here(), None).await.unwrap();
    for device in [&phone, &erin] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Applied));
        assert_eq!(device.view(&c).reason, None);
    }
}

/// Nothing to say about an application the user withdrew: no server said
/// so to the admin, who turned it down later.
#[tokio::test]
async fn a_refusal_long_after_the_withdrawal_changes_nothing() {
    let c = Community::new("approval").await;
    let [(dave, _), (tablet, _)] = c.two_devices_of_a_remote_applicant().await;
    dave.engine.leave(&c.space).await.unwrap();
    c.clock.advance(Duration::from_secs(10 * 60));
    c.turn_down(&dave.id, None);
    for device in [&dave, &tablet] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Left));
        assert_eq!(device.view(&c).reason, None);
    }
}

/// What the backup says of invitations and applications may be over. One
/// that stands comes with the first sync of the new phone.
#[tokio::test]
async fn a_backup_brings_back_only_what_still_stands() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    c.invites(&dave.id).await;
    dave.settle().await;
    let phone = dave.new_phone(&c, dave.backup().await).await;
    assert_eq!(phone.state(&c), None);
    assert_eq!(phone.records(&c).await, [""; 0]);
    phone.settle().await;
    assert_eq!(phone.state(&c), Some(CommunityState::Invited));

    // An applicant, and a former member who was invited again.
    let (erin, frank) = (c.member("erin").await, c.insider("frank").await);
    erin.engine.apply(c.here(), None).await.unwrap();
    // Here the app was only closed before a sync had the application.
    let restarted = erin.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(restarted.state(&c), Some(CommunityState::Applied));
    frank.engine.leave(&c.space).await.unwrap();
    frank.settle().await;
    c.invites(&frank.id).await;
    for (account, state) in [(&erin, CommunityState::Applied), (&frank, CommunityState::Invited)] {
        account.settle().await;
        let channels = account.view(&c).channels.len();
        for stands in [true, false] {
            let backup = account.backup().await;
            if !stands {
                account.engine.leave(&c.space).await.unwrap();
            }
            let phone = account.new_phone(&c, backup).await;
            assert_eq!(phone.state(&c), Some(CommunityState::Left), "{state:?}, {stands}");
            assert_eq!(phone.view(&c).channels.len(), channels);
            phone.settle().await;
            let now = if stands { &state } else { &CommunityState::Left };
            assert_eq!(phone.state(&c).as_ref(), Some(now), "{state:?}, {stands}");
            let restarted = phone.restart(&c).await;
            restarted.engine.begin().await.unwrap();
            assert_eq!(restarted.state(&c).as_ref(), Some(now), "{state:?}, {stands}");
        }
    }
}

/// The user withdraws an application on this device that was withdrawn on
/// another one, which no sync has told yet.
#[tokio::test]
async fn an_application_withdrawn_elsewhere_can_be_withdrawn_here() {
    let c = Community::new("approval").await;
    let (phone, tablet) = (c.member("erin").await, c.member("erin").await);
    phone.engine.apply(c.here(), None).await.unwrap();
    for device in [&phone, &tablet] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Applied));
    }
    phone.engine.leave(&c.space).await.unwrap();
    tablet.engine.leave(&c.space).await.unwrap();
    assert_eq!(tablet.state(&c), Some(CommunityState::Left));
    for device in [&phone, &tablet] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Left));
    }
    // No event of this device is still to come that a later withdrawal
    // would be mistaken for.
    tablet.engine.apply(c.here(), None).await.unwrap();
    for device in [&phone, &tablet] {
        device.settle().await;
        assert_eq!(device.state(&c), Some(CommunityState::Applied));
    }
    phone.engine.leave(&c.space).await.unwrap();
    tablet.settle().await;
    assert_eq!(tablet.state(&c), Some(CommunityState::Left));
}

/// Since the backup the account was banned, or the community dissolved and
/// its rooms deleted. The server does not show the space to a new phone,
/// whose first sync has the ban, but nothing of deleted rooms.
#[tokio::test]
async fn a_backup_makes_nobody_a_member_who_is_out_by_now() {
    for banned in [true, false] {
        let c = Community::new("approval").await;
        let dave = c.insider("dave").await;
        let backup = dave.backup().await;
        c.clock.advance(Duration::from_secs(60 * 60));
        let at = c.clock.now();
        if banned {
            c.owner.ban(&c.space, &dave.id, Some("发广告")).await.unwrap();
        } else {
            for room in c.rooms.values().chain([&c.space]) {
                c.server.delete_room(room).unwrap();
            }
        }
        let phone = dave.new_phone(&c, backup).await;
        let shows = |phone: &Member| {
            let view = phone.view(&c);
            assert_eq!((view.actions.len(), view.channels.len()), (0, 4), "banned: {banned}");
            (view.state, view.since, view.reason)
        };
        assert_eq!(shows(&phone), (CommunityState::Left, None, None));
        phone.settle().await;
        let by_operator = false;
        let expected = if banned {
            let state = CommunityState::Banned { by_operator };
            (state, Some(at), Some("发广告".to_owned()))
        } else {
            (CommunityState::Left, None, None)
        };
        assert_eq!(shows(&phone), expected);
        let restarted = phone.restart(&c).await;
        restarted.engine.begin().await.unwrap();
        restarted.settle().await;
        assert_eq!(shows(&restarted), expected);
    }

    // The old phone was only off, and waits for its sync to say how.
    let c = Community::new("approval").await;
    let dave = c.insider("dave").await;
    c.owner.ban(&c.space, &dave.id, Some("发广告")).await.unwrap();
    let restarted = dave.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(restarted.state(&c), Some(CommunityState::Member));
    restarted.settle().await;
    let view = restarted.view(&c);
    assert_eq!(view.state, CommunityState::Banned { by_operator: false });
    assert_eq!(view.reason.as_deref(), Some("发广告"));

    // A server that does not answer says nothing.
    let erin = c.insider("erin").await;
    let (phone, knobs) = c.flaky_member("erin").await;
    erin.back_up_into(&phone.archive).await;
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    phone.engine.begin().await.unwrap();
    assert_eq!(phone.state(&c), Some(CommunityState::Member));
}

/// An error that says nothing about the invitation leaves it as it is.
#[tokio::test]
async fn an_invitation_stays_while_the_server_cannot_be_reached() {
    let c = Community::new("approval").await;
    let (dave, knobs) = c.flaky_member("dave").await;
    c.invites(&dave.id).await;
    dave.settle().await;
    knobs.leaves_to_fail.store(1, Ordering::SeqCst);
    let error = dave.engine.leave(&c.space).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(dave.state(&c), Some(CommunityState::Invited));
    dave.engine.leave(&c.space).await.unwrap();
    assert_eq!(dave.state(&c), None);

    // Nor is a member out because the server refuses the leave, as it does
    // for the owner.
    let erin = c.insider("erin").await;
    c.owner.kick(&c.space, &erin.id, None).await.unwrap();
    let error = erin.engine.leave(&c.space).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Forbidden);
    assert_eq!(erin.state(&c), Some(CommunityState::Member));
}

/// A phone that starts with nothing: its first sync has the rooms in no set
/// order.
#[tokio::test]
async fn a_new_phone_knows_when_the_user_joined_the_channels() {
    let mut without_history = settings("approval");
    without_history.content["history_visible"] = json!(false);
    let c = Community::new("approval").await;
    c.show_settings(without_history).await;
    let dave = c.insider("dave").await;
    let joined_at = Some(c.clock.now());
    c.clock.advance(Duration::from_secs(60 * 60));
    for channels_first in [true, false] {
        let phone = c.member("dave").await;
        let mut items = phone.client.sync_once(Duration::ZERO).await.unwrap();
        let of_space = |item: &SyncItem| matches!(item, SyncItem::State(e) if e.room_id == c.space);
        items.sort_by_key(|item| of_space(item) == channels_first);
        for item in &items {
            phone.engine.handle(item).await.unwrap();
            // The user changed their name since, which is no other join.
            if let SyncItem::State(event) = item
                && !of_space(item)
            {
                let mut renamed = event.clone();
                renamed.origin_server_ts = c.clock.now();
                renamed.replaces = Some(ReplacedState {
                    event_id: event.event_id.clone(),
                    content: Some(event.content.clone()),
                });
                phone.engine.handle(&SyncItem::Timeline(renamed)).await.unwrap();
            }
        }
        assert_eq!(phone.rules(&c), c.encrypted_rules());
        for (key, kind) in [("general", "chat"), ("files", "files"), ("talk", "chat")] {
            let since = HistoryAccess::SinceJoined {
                joined_at,
                reason: SinceJoinedReason::HistoryOff,
            };
            let history = if kind == "chat" { since } else { HistoryAccess::Full };
            let access = phone.access(&c, key);
            assert_eq!(access, ChannelAccess::Joined { history }, "{key}, {channels_first}");
        }
    }
    drop(dave);
}

/// A room left before this device learns that it is a channel counts from
/// the next join.
#[tokio::test]
async fn the_time_of_an_earlier_join_does_not_count() {
    let mut without_history = settings("approval");
    without_history.content["history_visible"] = json!(false);
    let c = Community::new("approval").await;
    c.show_settings(without_history).await;
    let dave = c.insider("dave").await;
    let phone = c.member("dave").await;
    let of_channels = |item: &SyncItem| !matches!(item, SyncItem::State(e) if e.room_id == c.space);
    let general = c.room("general").clone();
    let first = phone.client.sync_once(Duration::ZERO).await.unwrap();
    for item in first.iter().filter(|item| of_channels(item)) {
        phone.engine.handle(item).await.unwrap();
    }
    c.clock.advance(Duration::from_secs(60));
    dave.client.leave(&general).await.unwrap();
    c.owner.invite(&general, &dave.id).await.unwrap();
    c.clock.advance(Duration::from_secs(60));
    dave.client.join(&general).await.unwrap();
    let joined_at = Some(c.clock.now());
    phone.settle().await;
    for item in first.iter().filter(|item| !of_channels(item)) {
        phone.engine.handle(item).await.unwrap();
    }
    let history = HistoryAccess::SinceJoined {
        joined_at,
        reason: SinceJoinedReason::HistoryOff,
    };
    assert_eq!(phone.access(&c, "general"), ChannelAccess::Joined { history });
}

/// Accepted on another device, and a server undid the join: that is worth
/// showing.
#[tokio::test]
async fn an_undone_join_on_another_device_says_why() {
    let c = Community::new("open").await;
    let dave = c.member("dave").await;
    c.invites(&dave.id).await;
    dave.settle().await;
    let full = undone(&c, &dave.id, &user("usir-service"), "members", 5000);
    dave.engine.handle(&full).await.unwrap();
    assert!(matches!(dave.state(&c), Some(CommunityState::JoinUndone { .. })));
    assert!(dave.records(&c).await.contains(&RECORD_PREFIX));
}

/// An invitation once accepted is no approval of a later application.
#[tokio::test]
async fn an_earlier_invitation_does_not_approve_a_later_application() {
    let c = Community::new("approval").await;
    let applied = Some(CommunityState::Applied);
    // Accepted and left on this device, which has not synced since.
    let dave = c.member("dave").await;
    c.invites(&dave.id).await;
    dave.settle().await;
    dave.engine.join(c.here()).await.unwrap();
    dave.engine.leave(&c.space).await.unwrap();
    dave.engine.apply(c.here(), None).await.unwrap();
    // Both on another device, and the same applied there again.
    let (erin, tablet) = (c.member("erin").await, c.member("erin").await);
    c.invites(&erin.id).await;
    erin.settle().await;
    tablet.engine.join(c.here()).await.unwrap();
    erin.settle().await;
    tablet.engine.leave(&c.space).await.unwrap();
    erin.settle().await;
    tablet.engine.apply(c.here(), None).await.unwrap();
    erin.settle().await;
    // A sync that has only the last of it.
    let frank = c.member("frank").await;
    c.invites(&frank.id).await;
    frank.settle().await;
    frank.client.leave(&c.space).await.unwrap();
    frank.client.knock(&c.space, &[], None).await.unwrap();
    frank.engine.handle(&c.knocked()).await.unwrap();

    for applicant in [dave, erin, frank] {
        assert_eq!(applicant.state(&c), applied, "{}", applicant.id);
        let restarted = applicant.restart(&c).await;
        restarted.engine.begin().await.unwrap();
        assert_eq!(restarted.state(&c), applied, "{}", applicant.id);
    }
}

/// A backup has the member in a channel that they have left since. No sync
/// tells a new phone of the rooms that the account is out of.
#[tokio::test]
async fn a_new_phone_finds_out_which_channels_the_member_is_in() {
    let c = Community::new("open").await;
    let bob = c.joined("bob").await;
    let backup = bob.backup().await;
    bob.client.leave(c.room("files")).await.unwrap();
    let phone = bob.new_phone(&c, backup).await;
    phone.settle().await;
    let expected = |key: &str| match key {
        "files" => ChannelAccess::NotJoined,
        _ => full(),
    };
    for _ in 0..2 {
        for (key, ..) in CHANNELS {
            assert_eq!(phone.access(&c, key), expected(key), "{key}");
        }
        phone.engine.tick().await.unwrap();
    }
    let restarted = phone.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(restarted.view(&c).channels, phone.view(&c).channels);
}

/// The backup can also come back to a phone that has the rooms. It finds out
/// once, with no sync, or with the next event of the space.
#[tokio::test]
async fn an_old_backup_does_not_say_which_channels_the_member_is_in() {
    let c = Community::new("open").await;
    let mut bob = c.joined("bob").await;
    let backups = [bob.backup().await, bob.backup().await];
    bob.client.leave(c.room("files")).await.unwrap();
    bob.settle().await;
    for (backup, by_event) in backups.into_iter().zip([false, true]) {
        bob.archive = backup;
        let knobs = Knobs::default();
        let phone = bob.restart_flaky(&c, &knobs).await;
        phone.engine.start().await.unwrap();
        let knows = |phone: &Member| phone.engine.lock().followed[&c.space].knows_channels;
        assert_eq!((knows(&phone), phone.access(&c, "files")), (false, full()));
        let updates = if by_event {
            // Not while it cannot read what it has of them.
            let unreadable = |room| *knobs.own_unreadable.lock().unwrap() = BTreeSet::from_iter(room);
            unreadable(Some(c.room("files").clone()));
            phone.engine.recall().await.unwrap();
            // It says nothing new itself.
            let state = c.service.room_state(&c.space).await.unwrap();
            let is_owner = |event: &RoomEvent| event.state_key.as_deref() == Some(user("owner").as_str());
            let event = SyncItem::State(state.into_iter().find(is_owner).unwrap());
            assert_eq!(phone.engine.handle(&event).await.unwrap(), []);
            assert_eq!((knows(&phone), phone.access(&c, "files")), (false, full()));
            unreadable(None);
            phone.engine.handle(&event).await.unwrap()
        } else {
            phone.engine.recall().await.unwrap()
        };
        assert!(changed(&updates, &c.space), "{by_event}");
        assert_eq!(
            (knows(&phone), phone.access(&c, "files")),
            (true, ChannelAccess::NotJoined)
        );
        assert_eq!(phone.access(&c, "talk"), full());

        // Nor does it ask again after a restart.
        let restarted = phone.restart(&c).await;
        restarted.engine.start().await.unwrap();
        assert!(knows(&restarted));
        assert_eq!(restarted.view(&c).channels, phone.view(&c).channels);
    }
}

/// Nor of those that they were in before they applied once more, and wait for
/// since.
#[tokio::test]
async fn a_new_phone_does_not_go_by_an_earlier_stay() {
    let c = Community::new("approval").await;
    let dave = c.insider("dave").await;
    let backup = dave.backup().await;
    c.clock.advance(Duration::from_secs(60));
    dave.engine.leave(&c.space).await.unwrap();
    dave.settle().await;
    dave.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    c.owner.invite(c.room("announcements"), &dave.id).await.unwrap();
    dave.settle().await;
    let waiting = dave.view(&c).channels;
    let is_in = |channel: &&view::ChannelView| matches!(channel.access, ChannelAccess::Joined { .. });
    assert_eq!(waiting.iter().filter(is_in).count(), 1, "{waiting:?}");

    let phone = dave.new_phone(&c, backup.clone()).await;
    phone.settle().await;
    assert_eq!(phone.view(&c).channels, waiting);
    // The invitations to the others are still to come, one before the next
    // phone.
    c.owner.invite(c.room("files"), &dave.id).await.unwrap();
    let next = dave.new_phone(&c, backup).await;
    for phone in [&next, &phone] {
        phone.settle().await;
        assert_eq!(phone.access(&c, "files"), full());
    }
    for key in ["general", "talk"] {
        c.owner.invite(c.room(key), &dave.id).await.unwrap();
        next.settle().await;
        assert_eq!(next.access(&c, key), full(), "{key}");
    }
}
