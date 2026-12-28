// SPDX-License-Identifier: AGPL-3.0-only

//! The people whose messages this device has keep the name and the picture
//! that they have in the community, also when they are out of it.

use super::*;

const PICTURE: &str = "mxc://usir.test/eve";

/// Eve is in with this name and a picture, as `bob` sees it.
async fn shown_as(c: &Community, eve: &Member, bob: &Member, name: &str) {
    let profile = RoomProfile {
        displayname: Some(name.to_owned()),
        avatar_url: Some(PICTURE.to_owned()),
    };
    eve.client.set_own_room_profile(&c.space, &profile).await.unwrap();
    bob.settle().await;
}

impl Member {
    /// This device has messages of `people` now.
    async fn has_messages_of(&self, c: &Community, people: &[&Member]) {
        let people = people.iter().map(|member| member.id.clone()).collect();
        self.engine.keep_people(&c.space, &people).await.unwrap();
    }
}

/// How `user` shows at a message: the name, the picture, and whether they are
/// in the community.
type Shown = (Option<String>, Option<String>, bool);

fn sender(shown: Option<view::Sender>) -> Shown {
    let shown = shown.unwrap();
    (shown.display_name, shown.avatar, shown.role.is_some())
}

fn seen_by(member: &Member, c: &Community, user: &Member) -> Shown {
    sender(member.engine.sender(&c.space, &user.id))
}

fn as_(name: &str, is_in: bool) -> Shown {
    (Some(name.to_owned()), Some(PICTURE.to_owned()), is_in)
}

/// However they left, and whether or not the app was running then.
#[tokio::test]
async fn people_keep_their_names_when_they_are_out() {
    for running in [true, false] {
        for by_themselves in [true, false] {
            let c = Community::new("open").await;
            let [eve, tom, bob] = [c.joined("eve").await, c.joined("tom").await, c.joined("bob").await];
            shown_as(&c, &eve, &bob, "夏娃").await;
            tom.engine.set_nickname(&c.space, Some("汤姆")).await.unwrap();
            bob.settle().await;
            bob.has_messages_of(&c, &[&eve]).await;
            for member in [&eve, &tom] {
                match by_themselves {
                    true => {
                        member.engine.leave(&c.space).await.unwrap();
                    }
                    false => c.owner.kick(&c.space, &member.id, None).await.unwrap(),
                }
            }
            if running {
                bob.settle().await;
                assert_eq!(seen_by(&bob, &c, &eve), as_("夏娃", false));
            }
            let bob = bob.restart(&c).await;
            bob.engine.begin().await.unwrap();
            bob.settle().await;
            assert_eq!(seen_by(&bob, &c, &eve), as_("夏娃", false), "{running} {by_themselves}");
            // Nobody has a message of Tom's, so the archive does not know him.
            let bob = bob.restart(&c).await;
            bob.engine.begin().await.unwrap();
            assert_eq!(seen_by(&bob, &c, &eve), as_("夏娃", false));
            assert_eq!(seen_by(&bob, &c, &tom), (None, None, false));
        }
    }
}

/// The archive has everybody's newest name as soon as this device hears it,
/// and from the start on.
#[tokio::test]
async fn the_names_kept_are_the_newest() {
    let c = Community::new("open").await;
    let [eve, bob] = [c.joined("eve").await, c.joined("bob").await];
    bob.has_messages_of(&c, &[&eve, &bob]).await;
    for name in ["夏娃", "小夏"] {
        shown_as(&c, &eve, &bob, name).await;
        let phone = bob.restart(&c).await;
        phone.engine.start().await.unwrap();
        assert_eq!(seen_by(&phone, &c, &eve), as_(name, false));
    }
    // One that was taken while the app was off.
    shown_as(&c, &eve, &bob.restart(&c).await, "夏夏").await;
    let bob = bob.restart(&c).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(seen_by(&bob, &c, &eve), as_("夏夏", true));

    // Out and in again, as somebody else.
    eve.engine.leave(&c.space).await.unwrap();
    bob.settle().await;
    assert_eq!(seen_by(&bob, &c, &eve), as_("夏夏", false));
    eve.engine.join(c.here()).await.unwrap();
    shown_as(&c, &eve, &bob, "伊娃").await;
    assert_eq!(seen_by(&bob, &c, &eve), as_("伊娃", true));
    let phone = bob.restart(&c).await;
    phone.engine.start().await.unwrap();
    assert_eq!(seen_by(&phone, &c, &eve), as_("伊娃", false));
}

/// Messages may come before the member event of who wrote them, and right
/// after a start, when only some of the members are known.
#[tokio::test]
async fn people_get_their_names_as_soon_as_they_are_known() {
    let c = Community::new("open").await;
    let [eve, bob] = [c.joined("eve").await, c.joined("bob").await];
    shown_as(&c, &eve, &bob, "夏娃").await;
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    bob.has_messages_of(&c, &[&eve]).await;
    assert_eq!(seen_by(&bob, &c, &eve), (None, None, false));
    bob.engine.recall().await.unwrap();
    let phone = bob.restart(&c).await;
    phone.engine.start().await.unwrap();
    assert_eq!(seen_by(&phone, &c, &eve), as_("夏娃", false));

    // Tom joins, writes and goes, all in one sync.
    let tom = c.member("tom").await;
    c.server.set_global_name(&tom.id, Some("汤姆")).unwrap();
    bob.has_messages_of(&c, &[&tom]).await;
    c.server.force_join(&c.space, &tom.id).unwrap();
    tom.client.leave(&c.space).await.unwrap();
    bob.settle().await;
    for phone in [&bob, &bob.restart(&c).await] {
        phone.engine.start().await.unwrap();
        assert_eq!(seen_by(phone, &c, &tom), (Some("汤姆".to_owned()), None, false));
    }
}

/// On a new phone one sync brings both.
#[tokio::test]
async fn messages_may_come_before_their_community() {
    let c = Community::new("open").await;
    let [eve, bob] = [c.joined("eve").await, c.joined("bob").await];
    shown_as(&c, &eve, &bob, "夏娃").await;
    let phone = c.member("bob").await;
    phone.has_messages_of(&c, &[&eve]).await;
    phone.settle().await;
    let phone = phone.restart(&c).await;
    // It has only what the archive has.
    phone.engine.start().await.unwrap();
    assert_eq!(seen_by(&phone, &c, &eve), as_("夏娃", false));
}

/// Whoever stores a message right after has it written down who wrote it.
#[tokio::test]
async fn people_are_kept_when_the_call_says_so() {
    let c = Community::new("open").await;
    let [eve, tom, bob] = [c.joined("eve").await, c.joined("tom").await, c.joined("bob").await];
    shown_as(&c, &eve, &bob, "夏娃").await;
    let people = BTreeSet::from([eve.id.clone()]);
    bob.archive.fail_next_commit();
    bob.engine.keep_people(&c.space, &people).await.unwrap_err();
    let kept = |member: &Member| {
        let archive = member.archive.clone();
        async move { archive.records(ARCHIVE_MODULE, "person/").await.unwrap() }
    };
    assert_eq!(kept(&bob).await, []);
    bob.engine.keep_people(&c.space, &people).await.unwrap();
    let written = kept(&bob).await;
    assert_eq!(written.len(), 1);

    // Nothing is written again that is there.
    bob.archive.fail_next_commit();
    bob.engine.keep_people(&c.space, &people).await.unwrap();
    bob.engine.keep_people(&c.space, &BTreeSet::new()).await.unwrap();
    // Nor for a community that the engine does not know yet.
    let elsewhere = RoomId::new("!elsewhere");
    bob.engine.keep_people(&elsewhere, &people).await.unwrap();
    // The archive has refused nothing so far.
    let people = BTreeSet::from([tom.id.clone()]);
    bob.engine.keep_people(&c.space, &people).await.unwrap_err();
    assert_eq!(kept(&bob).await, written);
}

/// A new name that the archive did not take gets there with the next call.
#[tokio::test]
async fn a_name_that_was_not_written_is_written_later() {
    let c = Community::new("open").await;
    let [eve, bob] = [c.joined("eve").await, c.joined("bob").await];
    bob.has_messages_of(&c, &[&eve]).await;
    let profile = RoomProfile {
        displayname: Some("夏娃".to_owned()),
        avatar_url: None,
    };
    eve.client.set_own_room_profile(&c.space, &profile).await.unwrap();
    let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
    bob.archive.fail_next_commit();
    for item in &items {
        bob.engine.handle(item).await.unwrap_err();
    }
    let kept = async || {
        let phone = bob.restart(&c).await;
        phone.engine.start().await.unwrap();
        seen_by(&phone, &c, &eve).0
    };
    assert_eq!(kept().await, None);
    bob.engine.tick().await.unwrap();
    assert_eq!(kept().await.as_deref(), Some("夏娃"));
}

/// A backup has the messages, so it has who wrote them. So does a phone that
/// is logged out.
#[tokio::test]
async fn names_are_there_on_a_new_phone_and_without_a_login() {
    let c = Community::new("open").await;
    let [eve, tom, bob] = [c.joined("eve").await, c.joined("tom").await, c.joined("bob").await];
    shown_as(&c, &eve, &bob, "夏娃").await;
    bob.has_messages_of(&c, &[&eve, &tom]).await;
    eve.engine.leave(&c.space).await.unwrap();
    bob.settle().await;

    let kept = KeptCommunities::read(&*bob.archive, bob.id.clone()).await.unwrap();
    assert_eq!(sender(kept.sender(&c.space, &eve.id)), as_("夏娃", false));
    let owner = c.owner.session().unwrap().user_id;
    let people = [&eve.id, &tom.id, &bob.id, &owner];
    let handles = people.map(|user| kept.sender(&c.space, user).unwrap().handle);
    assert_eq!(BTreeSet::from(handles).len(), people.len());
    let nobody = kept.sender(&c.space, &user("nobody")).unwrap();
    assert_eq!((nobody.display_name, nobody.role), (None, None));
    let one = KeptCommunity::read(&*bob.archive, &c.space).await.unwrap().unwrap();
    for user in people.into_iter().chain([&user("nobody")]) {
        let name = one.name_of(&*bob.archive, user).await.unwrap();
        assert_eq!(name, kept.sender(&c.space, user).unwrap().display_name);
    }

    let knobs = Knobs::default();
    knobs.offline_after(0);
    let phone = bob.new_flaky_phone(&c, bob.backup().await, &knobs).await;
    assert_eq!(seen_by(&phone, &c, &eve), as_("夏娃", false));
}

/// The owner finds somebody banned by their name, also when the app has
/// started anew since, and on the next phone. Nobody else has that list.
#[tokio::test]
async fn the_banned_keep_their_names() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let [eve, bob] = [c.joined("eve").await, c.joined("bob").await];
    shown_as(&c, &eve, &owner, "夏娃").await;
    owner.engine.ban(&c.space, &eve.id, None).await.unwrap();
    // Another client leaves it to the server that he is no admin any more.
    let tom = c.admin_app("tom").await;
    shown_as(&c, &tom, &owner, "汤姆").await;
    c.clock.advance(Duration::from_secs(1));
    c.owner.ban(&c.space, &tom.id, None).await.unwrap();
    // Nobody here knows the name of an account that never was in it.
    let stranger = c.member("stranger").await;
    c.clock.advance(Duration::from_secs(1));
    owner.engine.ban(&c.space, &stranger.id, None).await.unwrap();
    for phone in [&owner, &bob] {
        phone.settle().await;
    }
    let banned = |phone: &Member| {
        let banned = phone.engine.banned(&c.space).unwrap();
        banned
            .into_iter()
            .map(|account| account.display_name)
            .collect::<Vec<_>>()
    };
    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    let next = owner.new_phone(&c, owner.backup().await).await;
    next.settle().await;
    for phone in [&owner, &restarted, &next] {
        assert_eq!(
            banned(phone),
            [None, Some("汤姆"), Some("夏娃")].map(|name| name.map(str::to_owned))
        );
    }
    // The server does not tell the name of somebody banned to a new phone.
    let bare = owner.new_phone(&c, Arc::new(MemoryArchive::new())).await;
    bare.settle().await;
    assert_eq!(banned(&bare), [None, None, None]);
    for (phone, names) in [(&owner, 2), (&bob, 0), (&bare, 0)] {
        let kept = phone.archive.records(ARCHIVE_MODULE, "person/").await.unwrap();
        assert_eq!(kept.len(), names, "{kept:?}");
    }
}

/// Also when the archive could not be written just as the ban came.
#[tokio::test]
async fn the_name_of_somebody_banned_is_written_later() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let eve = c.joined("eve").await;
    shown_as(&c, &eve, &owner, "夏娃").await;
    c.owner.ban(&c.space, &eve.id, None).await.unwrap();
    let items = owner.client.sync_once(Duration::ZERO).await.unwrap();
    // The app does so with everything that could not be stored.
    for item in &items {
        owner.archive.fail_next_commit();
        owner.engine.handle(item).await.unwrap_err();
        owner.engine.handle(item).await.unwrap();
    }
    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    for phone in [&owner, &restarted] {
        let banned = phone.engine.banned(&c.space).unwrap();
        let names: Vec<_> = banned.iter().map(|account| account.display_name.as_deref()).collect();
        assert_eq!(names, [Some("夏娃")]);
    }
}

/// Another client can give itself any name.
#[tokio::test]
async fn the_archive_keeps_no_endless_names() {
    let c = Community::new("open").await;
    let [eve, bob] = [c.joined("eve").await, c.joined("bob").await];
    let long = "字".repeat(300);
    let SyncItem::Timeline(mut event) = membership_event(&c, &eve.id, &eve.id, "join") else {
        unreachable!();
    };
    event.content["displayname"] = json!(long);
    event.content["avatar_url"] = json!(format!("mxc://usir.test/{}", "a".repeat(600)));
    bob.engine.handle(&SyncItem::Timeline(event)).await.unwrap();
    bob.has_messages_of(&c, &[&eve]).await;
    assert_eq!(seen_by(&bob, &c, &eve).0, Some(long));
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    assert_eq!(seen_by(&bob, &c, &eve), (Some("字".repeat(256)), None, false));
}

/// Nothing stays of a community that the engine does not follow any more.
#[tokio::test]
async fn people_go_with_the_community() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    let people = BTreeSet::from([c.owner.session().unwrap().user_id]);
    dave.engine.keep_people(&c.space, &people).await.unwrap();
    assert_eq!(dave.archive.records(ARCHIVE_MODULE, "person/").await.unwrap().len(), 1);
    dave.engine.leave(&c.space).await.unwrap();
    assert_eq!(dave.engine.view(&c.space), None);
    assert_eq!(dave.archive.records(ARCHIVE_MODULE, "").await.unwrap(), []);
}
