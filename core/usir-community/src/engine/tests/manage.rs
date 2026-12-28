// SPDX-License-Identifier: AGPL-3.0-only

//! What the owner and admins change ([`Engine::change`] and the removals
//! and bans), against a reconciler that the tests play: it says what became
//! of each change the way WP2's does.

use serde_json::Value;
use usir_types::error_codes::{
    USIR_COMMUNITY_INVALID_MUTE_TARGET, USIR_COMMUNITY_INVALID_STATE, USIR_COMMUNITY_LIMIT_EXCEEDED,
    USIR_COMMUNITY_UNSUPPORTED_CHANGE,
};
use usir_types::media::InCommunity;

use super::*;
use crate::events::{FileUploaders, RejectReason};

/// What the reconciler does with the change it finds.
enum Answer {
    Applies,
    /// Writes this content back and says why.
    Rejects(Value, RejectReason),
}

use Answer::{Applies, Rejects};

/// The number in an event ID of the fake server: it counts them.
fn number(id: &EventId) -> u64 {
    id.as_str().trim_start_matches("$fake").parse().unwrap()
}

impl Community {
    /// The desired-state events and the profile of the space as they are
    /// now, the oldest first.
    async fn desired(&self) -> Vec<RoomEvent> {
        let mut state = self.service.room_state(&self.space).await.unwrap();
        let profile = ["m.room.name", "m.room.topic", "m.room.avatar"];
        state.retain(|e| events::DESIRED.contains(&e.event_type.as_str()) || profile.contains(&e.event_type.as_str()));
        state.sort_by_key(|e| number(&e.event_id));
        state
    }

    /// The content of one of them.
    pub(super) async fn content(&self, event_type: &str, state_key: &str) -> Option<Value> {
        self.service.state(&self.space, event_type, state_key).await.unwrap()
    }

    /// The number of the newest of them: it grows with every change.
    async fn newest(&self) -> u64 {
        self.desired().await.last().map_or(0, |e| number(&e.event_id))
    }

    /// One pass of the reconciler over the newest desired-state event.
    async fn reconcile(&self, answer: Answer) {
        let desired = self.desired().await;
        let is_desired = |e: &&RoomEvent| events::DESIRED.contains(&e.event_type.as_str());
        let newest = desired.iter().rfind(is_desired).unwrap();
        let mut rejected = json!([]);
        if let Rejects(before, reason) = answer {
            let key = newest.state_key.clone().unwrap_or_default();
            let back = StateEvent::with_key(newest.event_type.as_str(), key, before);
            self.service.send_state(&self.space, back).await.unwrap();
            rejected = json!([{ "event_id": newest.event_id, "type": newest.event_type, "reason": reason }]);
        }
        self.report(&newest.event_id, rejected).await;
    }

    async fn report(&self, processed: &EventId, rejected: Value) {
        let channels: serde_json::Map<String, Value> = self.rooms.iter().map(|(k, r)| (k.clone(), json!(r))).collect();
        let status = json!({
            "v": 1, "processed_event_id": processed, "channels": channels, "rejected": rejected,
        });
        self.service
            .send_state(&self.space, StateEvent::new(events::STATUS, status))
            .await
            .unwrap();
    }

    /// `localpart` is in the community and an admin, on a device with its
    /// app.
    pub(super) async fn admin_app(&self, localpart: &str) -> Member {
        let admin = self.joined(localpart).await;
        self.service
            .send_state(
                &self.space,
                StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [admin.id] })),
            )
            .await
            .unwrap();
        self.service
            .send_state(
                &self.space,
                StateEvent::new(
                    "m.room.power_levels",
                    json!({
                        "users": {
                            user("usir-service").as_str(): 100, user("owner").as_str(): 90, admin.id.as_str(): 50,
                        },
                        "users_default": 0, "kick": 50, "ban": 50, "invite": 50,
                    }),
                ),
            )
            .await
            .unwrap();
        admin.settle().await;
        admin
    }

    /// `localpart` is in the community, on a device with its app.
    pub(super) async fn joined(&self, localpart: &str) -> Member {
        let member = self.member(localpart).await;
        self.server.force_join(&self.space, &member.id).unwrap();
        self.reconcile_join(&member.id);
        member.engine.adopt(self.here()).await.unwrap();
        member.settle().await;
        member
    }
}

/// `admin`'s app makes `change` while the reconciler answers; what comes
/// back at once is not waited for.
async fn make(c: &Community, admin: &Member, change: Change, answer: Answer) -> usir_types::Result<Effect> {
    let mut asked = Box::pin(admin.engine.change(&c.space, change));
    // It may let others go first, a few times in a row.
    for _ in 0..20 {
        if let Poll::Ready(result) = futures::poll!(asked.as_mut()) {
            return result;
        }
        tokio::task::yield_now().await;
    }
    c.reconcile(answer).await;
    admin.settle().await;
    asked.now_or_never().expect("the reconciler answered")
}

/// A change that takes effect.
pub(super) async fn applied(c: &Community, admin: &Member, change: Change) {
    let before = c.newest().await;
    let named = format!("{change:?}");
    assert_eq!(
        make(c, admin, change, Applies).await.unwrap(),
        Effect::Applied,
        "{named}"
    );
    assert!(c.newest().await > before, "{named} was written");
}

/// A change that is in effect already: nothing is written.
async fn unchanged(c: &Community, admin: &Member, change: Change) {
    let before = c.newest().await;
    let named = format!("{change:?}");
    let effect = admin.engine.change(&c.space, change).now_or_never();
    assert_eq!(effect.expect("at once").unwrap(), Effect::Applied, "{named}");
    assert_eq!(c.newest().await, before, "{named} was not written");
}

/// A change that the app does not write, with the code it fails with.
async fn refused(c: &Community, admin: &Member, change: Change) -> String {
    let before = c.newest().await;
    let named = format!("{change:?}");
    let error = admin.engine.change(&c.space, change).now_or_never();
    let error = error.expect("at once").expect_err(&named);
    assert_eq!(c.newest().await, before, "{named} was not written");
    error.code
}

/// The names of the channels as the view lists them.
fn channel_names(member: &Member, c: &Community) -> Vec<String> {
    member.view(c).channels.into_iter().map(|ch| ch.name).collect()
}

#[tokio::test]
async fn the_owner_changes_the_settings_and_keeps_what_the_app_does_not_know() {
    let c = Community::new("open").await;
    let mut before = c.content(events::SETTINGS, "").await.unwrap();
    before["from_the_future"] = json!({ "kept": true });
    c.show_settings(StateEvent::new(events::SETTINGS, before.clone())).await;
    let owner = c.owner_app().await;

    applied(&c, &owner, Change::Retention { days: 30 }).await;
    applied(&c, &owner, Change::HistoryVisible(false)).await;
    applied(&c, &owner, Change::FileUploaders(FileUploaders::Admins)).await;
    let mut expected = before;
    expected["retention_days"] = json!(30);
    expected["history_visible"] = json!(false);
    expected["file_uploaders"] = json!("admins");
    assert_eq!(c.content(events::SETTINGS, "").await, Some(expected.clone()));
    let hints = owner.view(&c).hints;
    assert!(hints.contains(&Hint::Retention { days: 30 }));
    assert!(hints.contains(&Hint::HistoryOffForNewMembers));

    applied(&c, &owner, Change::JoinMode(JoinMode::Approval)).await;
    expected["join_mode"] = json!("approval");
    assert_eq!(c.content(events::SETTINGS, "").await, Some(expected));
    assert_eq!(owner.view(&c).join_mode, Some(JoinMode::Approval));
}

#[tokio::test]
async fn nothing_is_written_for_what_is_so_already() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    for change in [
        Change::Name("读书会".into()),
        Change::Retention { days: 90 },
        Change::JoinMode(JoinMode::Open),
        Change::MuteAll(false),
        Change::Unlist,
        Change::JoinQuestion(None),
        Change::RenameChannel {
            key: "talk".into(),
            name: "闲聊".into(),
        },
        Change::MoveChannel {
            key: "general".into(),
            position: 0,
        },
    ] {
        unchanged(&c, &owner, change).await;
    }
}

#[tokio::test]
async fn the_profile_is_in_effect_once_a_sync_brings_it() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let mut asked = Box::pin(owner.engine.change(&c.space, Change::Name("  新的名字 ".into())));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    owner.settle().await;
    assert_eq!(asked.now_or_never().unwrap().unwrap(), Effect::Applied);
    assert_eq!(owner.view(&c).name, "新的名字");

    for (change, event_type, content) in [
        (
            Change::Description(Some("一起读书".into())),
            "m.room.topic",
            json!({ "topic": "一起读书" }),
        ),
        (
            Change::Avatar(Some(c.upload(&owner, InCommunity::Picture))),
            "m.room.avatar",
            json!({ "url": "mxc://hs1.usir.test/picture1" }),
        ),
    ] {
        applied(&c, &owner, change).await;
        assert_eq!(c.content(event_type, "").await, Some(content));
    }
    let view = owner.view(&c);
    assert_eq!(view.description.as_deref(), Some("一起读书"));
    assert_eq!(view.avatar.as_deref(), Some("mxc://hs1.usir.test/picture1"));

    applied(&c, &owner, Change::Description(None)).await;
    applied(&c, &owner, Change::Avatar(None)).await;
    let view = owner.view(&c);
    assert_eq!((view.description, view.avatar), (None, None));
}

#[tokio::test]
async fn channels_are_added_renamed_moved_and_removed() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    applied(&c, &owner, Change::AddChannel { name: "新书".into() }).await;
    assert_eq!(channel_names(&owner, &c), ["综合", "群公告", "群文件", "闲聊", "新书"]);
    let added = owner.view(&c).channels.pop().unwrap();
    assert_eq!((added.kind, added.order, added.room), (ChannelKind::Chat, 4, None));
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    assert!(added.key.len() <= 32 && added.key.chars().all(valid), "{}", added.key);

    applied(
        &c,
        &owner,
        Change::RenameChannel {
            key: "announcements".into(),
            name: "通知".into(),
        },
    )
    .await;
    // To the front, to the middle and past the end.
    for (key, position, names) in [
        (added.key.as_str(), 0, ["新书", "综合", "通知", "群文件", "闲聊"]),
        ("general", 2, ["新书", "通知", "综合", "群文件", "闲聊"]),
        ("announcements", 99, ["新书", "综合", "群文件", "闲聊", "通知"]),
    ] {
        let key = key.to_owned();
        applied(&c, &owner, Change::MoveChannel { key, position }).await;
        assert_eq!(channel_names(&owner, &c), names);
    }

    applied(&c, &owner, Change::RemoveChannel { key: added.key }).await;
    assert_eq!(channel_names(&owner, &c), ["综合", "群文件", "闲聊", "通知"]);
    for key in ["announcements", "files"] {
        let remove = Change::RemoveChannel { key: key.into() };
        assert_eq!(refused(&c, &owner, remove).await, USIR_COMMUNITY_UNSUPPORTED_CHANGE);
    }
    for change in [
        Change::RemoveChannel { key: "gone".into() },
        Change::MoveChannel {
            key: "gone".into(),
            position: 0,
        },
        Change::RenameChannel {
            key: "gone".into(),
            name: "x".into(),
        },
    ] {
        assert_eq!(refused(&c, &owner, change).await, codes::NOT_FOUND);
    }
}

#[tokio::test]
async fn an_entry_the_app_cannot_read_stays_in_the_channel_list() {
    let c = Community::new("approval").await;
    let mut list = c.content(events::CHANNELS, "").await.unwrap();
    let entry = json!({ "key": "stage", "name": "舞台", "kind": "voice", "order": 7 });
    list["channels"].as_array_mut().unwrap().push(entry.clone());
    list["channels"][0]["colour"] = json!("red");
    c.service
        .send_state(&c.space, StateEvent::new(events::CHANNELS, list))
        .await
        .unwrap();
    let owner = c.owner_app().await;
    let moved = Change::MoveChannel {
        key: "talk".into(),
        position: 0,
    };
    applied(&c, &owner, moved).await;
    applied(&c, &owner, Change::AddChannel { name: "新书".into() }).await;
    let list = c.content(events::CHANNELS, "").await.unwrap();
    let channels = list["channels"].as_array().unwrap();
    assert!(channels.contains(&entry));
    assert_eq!(channels[0]["colour"], "red");
    // After the one it cannot read as well.
    assert_eq!(channels.last().unwrap()["order"], 8);
}

#[tokio::test]
async fn admins_are_appointed_and_revoked() {
    let c = Community::new("open").await;
    let (dave, erin, gone) = (c.joined("dave").await, c.joined("erin").await, c.joined("gone").await);
    let owner = c.owner_app().await;
    for member in [&dave, &gone, &erin] {
        applied(&c, &owner, Change::MakeAdmin(member.id.clone())).await;
    }
    assert_eq!(
        c.content(events::ROLES, "").await,
        Some(json!({ "v": 1, "admins": [dave.id, gone.id, erin.id] }))
    );
    // Whoever left is off the list with the next change to it, also when
    // they are about to come back.
    gone.client.leave(&c.space).await.unwrap();
    owner.settle().await;
    owner.engine.invite(&c.space, &gone.id, &()).await.unwrap();
    owner.settle().await;
    applied(&c, &owner, Change::RevokeAdmin(dave.id.clone())).await;
    assert_eq!(
        c.content(events::ROLES, "").await,
        Some(json!({ "v": 1, "admins": [erin.id] }))
    );
    dave.settle().await;
    assert_eq!(dave.view(&c).role, Role::Member);

    // Only a member can become an admin.
    let stranger = Change::MakeAdmin(user("stranger"));
    assert_eq!(refused(&c, &owner, stranger).await, codes::NOT_FOUND);
    let invited = Change::MakeAdmin(gone.id.clone());
    assert_eq!(refused(&c, &owner, invited).await, codes::M_FORBIDDEN);
    // Nobody twice, and the service account not at all.
    let again = Change::MakeAdmin(erin.id.clone());
    assert_eq!(refused(&c, &owner, again).await, codes::M_FORBIDDEN);
    let service = Change::MakeAdmin(user("usir-service"));
    assert_eq!(refused(&c, &owner, service).await, codes::M_FORBIDDEN);

    // Somebody this device knows nothing about stays on the list.
    let roles = json!({ "v": 1, "admins": [user("unseen"), erin.id] });
    c.service
        .send_state(&c.space, StateEvent::new(events::ROLES, roles))
        .await
        .unwrap();
    owner.settle().await;
    applied(&c, &owner, Change::RevokeAdmin(erin.id.clone())).await;
    assert_eq!(
        c.content(events::ROLES, "").await,
        Some(json!({ "v": 1, "admins": [user("unseen")] }))
    );
}

#[tokio::test]
async fn a_former_owner_has_no_role_left() {
    let c = Community::new("open").await;
    let (dave, erin) = (c.joined("dave").await, c.joined("erin").await);
    let owner = c.owner_app().await;
    for admin in [&dave, &erin] {
        applied(&c, &owner, Change::MakeAdmin(admin.id.clone())).await;
    }

    applied(&c, &owner, Change::TransferTo(dave.id.clone())).await;
    let settings = c.content(events::SETTINGS, "").await.unwrap();
    assert_eq!(settings["owner"], dave.id.as_str());
    assert_eq!(owner.view(&c).role, Role::Member);
    dave.settle().await;
    assert_eq!(dave.view(&c).role, Role::Owner);

    // The reconciler takes the new owner off the list of admins, so they
    // are not one again once they hand the community on.
    let roles = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [erin.id] }));
    c.service.send_state(&c.space, roles).await.unwrap();
    dave.settle().await;
    applied(&c, &dave, Change::TransferTo(erin.id.clone())).await;
    assert_eq!(dave.view(&c).role, Role::Member);
}

#[tokio::test]
async fn the_community_goes_only_to_a_member_on_its_server() {
    let c = Community::new("open").await;
    let dave = c.joined("dave").await;
    let owner = c.owner_app().await;
    assert_eq!(
        refused(&c, &owner, Change::TransferTo(user("stranger"))).await,
        codes::NOT_FOUND
    );
    // The same community on another server than its member.
    let owner = Member::new(&c, c.owner.clone(), Arc::new(MemoryArchive::new()), user("owner"));
    owner.engine.adopt(c.elsewhere()).await.unwrap();
    assert_eq!(
        refused(&c, &owner, Change::TransferTo(dave.id.clone())).await,
        codes::M_FORBIDDEN,
        "the community stays on its server"
    );
    applied(&c, &owner, Change::MakeAdmin(dave.id)).await;
}

#[tokio::test]
async fn members_are_muted_for_a_while() {
    let c = Community::new("open").await;
    let dave = c.joined("dave").await;
    let admin = c.admin_app("erin").await;
    let until = c.clock.now().saturating_add(Duration::from_secs(600));
    let mute = |user: &UserId, until: Timestamp| Change::Mute {
        user: user.clone(),
        until,
    };
    applied(&c, &admin, mute(&dave.id, until)).await;
    assert_eq!(
        c.content(events::MUTE, "dave:hs1.usir.test").await,
        Some(json!({ "v": 1, "until_ts": until.as_millis() }))
    );
    dave.settle().await;
    assert!(dave.view(&c).hints.contains(&Hint::Muted { until }));

    applied(&c, &admin, Change::Unmute(dave.id.clone())).await;
    assert_eq!(c.content(events::MUTE, "dave:hs1.usir.test").await, Some(json!({})));
    unchanged(&c, &admin, Change::Unmute(dave.id.clone())).await;

    assert_eq!(
        refused(&c, &admin, mute(&dave.id, c.clock.now())).await,
        codes::INVALID_INPUT
    );
    assert_eq!(
        refused(&c, &admin, mute(&user("owner"), until)).await,
        codes::M_FORBIDDEN
    );

    let mut mute_all = json!({ "v": 1, "enabled": false, "from_the_future": 1 });
    c.service
        .send_state(&c.space, StateEvent::new(events::MUTE_ALL, mute_all.clone()))
        .await
        .unwrap();
    admin.settle().await;
    applied(&c, &admin, Change::MuteAll(true)).await;
    mute_all["enabled"] = json!(true);
    assert_eq!(c.content(events::MUTE_ALL, "").await, Some(mute_all));
    dave.settle().await;
    assert!(dave.view(&c).hints.contains(&Hint::MutedAll));
    applied(&c, &admin, Change::MuteAll(false)).await;
}

/// No event comes when a mute ends.
#[tokio::test]
async fn the_end_of_a_mute_shows_by_itself() {
    let c = Community::new("open").await;
    let (dave, fred) = (c.joined("dave").await, c.joined("fred").await);
    let admin = c.admin_app("erin").await;
    let [first, second] = [600, 900].map(|s| c.clock.now().saturating_add(Duration::from_secs(s)));
    for (user, until) in [(&dave.id, first), (&fred.id, second)] {
        let user = user.clone();
        applied(&c, &admin, Change::Mute { user, until }).await;
    }
    dave.settle().await;
    let muted = || {
        let members = dave.engine.members(&c.space).unwrap().into_iter();
        let members = members.filter_map(|member| member.muted_until);
        members.collect::<BTreeSet<_>>()
    };
    let ends_at = async |time, left: &[Timestamp]| {
        assert_eq!(dave.engine.next_deadline(), Some(time));
        c.clock.set(time);
        let updates = dave.engine.tick().await.unwrap();
        assert_eq!(updates, [Update::Changed(c.space.clone())]);
        assert_eq!(muted(), BTreeSet::from_iter(left.iter().copied()));
    };
    assert_eq!(muted(), BTreeSet::from([first, second]));
    ends_at(first, &[second]).await;
    assert!(!dave.view(&c).hints.contains(&Hint::Muted { until: first }));
    ends_at(second, &[]).await;
    assert_eq!(dave.engine.next_deadline(), None);
    assert_eq!(dave.engine.tick().await.unwrap(), []);
}

#[tokio::test]
async fn the_directory_and_the_join_question() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let list = |category: &str, tags: &[&str], lang: &str| Change::List {
        category: category.into(),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        lang: lang.into(),
    };
    applied(&c, &owner, list("games", &["桌游", " 周末 "], "zh-Hans")).await;
    unchanged(&c, &owner, list("games", &["桌游", "周末"], "zh-Hans")).await;
    let mut listing = json!({
        "v": 1, "listed": true, "category": "games", "tags": ["桌游", "周末"], "lang": "zh-Hans",
    });
    assert_eq!(c.content(events::LISTING, "").await, Some(listing.clone()));
    // Out of the directory, with what it said for the next time.
    applied(&c, &owner, Change::Unlist).await;
    listing["listed"] = json!(false);
    assert_eq!(c.content(events::LISTING, "").await, Some(listing.clone()));
    unchanged(&c, &owner, Change::Unlist).await;

    applied(&c, &owner, Change::JoinQuestion(Some("你是怎么知道这里的？".into()))).await;
    assert_eq!(
        c.content(events::JOIN_QUESTION, "").await,
        Some(json!({ "v": 1, "question": "你是怎么知道这里的？" }))
    );
    applied(&c, &owner, Change::JoinQuestion(None)).await;
    assert_eq!(c.content(events::JOIN_QUESTION, "").await, Some(json!({})));

    // For invited people only: out of the directory first, which the
    // server asks for.
    applied(&c, &owner, list("games", &["桌游"], "zh-Hans")).await;
    applied(&c, &owner, Change::JoinMode(JoinMode::Invite)).await;
    let desired = c.desired().await;
    let last: Vec<_> = desired.iter().rev().take(2).map(|e| e.event_type.as_str()).collect();
    assert_eq!(last, [events::SETTINGS, events::LISTING]);
    assert_eq!(c.content(events::LISTING, "").await.unwrap()["listed"], false);
    assert_eq!(
        refused(&c, &owner, list("games", &["桌游"], "zh-Hans")).await,
        codes::M_FORBIDDEN
    );
}

#[tokio::test]
async fn a_listed_community_that_asks_for_approval_stays_listed() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let list = Change::List {
        category: "games".into(),
        tags: vec!["桌游".into()],
        lang: "zh-Hans".into(),
    };
    applied(&c, &owner, list).await;
    applied(&c, &owner, Change::JoinMode(JoinMode::Approval)).await;
    assert_eq!(c.content(events::LISTING, "").await.unwrap()["listed"], true);
}

#[tokio::test]
async fn texts_and_lists_out_of_bounds_are_not_written() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let long = |n: usize| "长".repeat(n);
    let list = |category: &str, tags: Vec<String>, lang: &str| Change::List {
        category: category.into(),
        tags,
        lang: lang.into(),
    };
    let tag = || vec!["桌游".to_owned()];
    for change in [
        Change::Name("  ".into()),
        Change::Name(long(65)),
        Change::Description(Some(long(1001))),
        Change::AddChannel { name: long(65) },
        Change::RenameChannel {
            key: "talk".into(),
            name: String::new(),
        },
        Change::JoinQuestion(Some(long(501))),
        Change::JoinQuestion(Some(" ".into())),
        list("", tag(), "zh-Hans"),
        list("Games", tag(), "zh-Hans"),
        list("boardGames", tag(), "zh-Hans"),
        list("9games", tag(), "zh-Hans"),
        list(&"g".repeat(33), tag(), "zh-Hans"),
        list("games", Vec::new(), "zh-Hans"),
        list("games", vec!["同".into(), " 同 ".into()], "zh-Hans"),
        list("games", (0..6).map(|n| n.to_string()).collect(), "zh-Hans"),
        list("games", vec![long(33)], "zh-Hans"),
        list("games", tag(), ""),
        list("games", tag(), "z"),
        list("games", tag(), "chinese"),
        list("games", tag(), "zh-"),
        list("games", tag(), "zh-汉字"),
        list("games", tag(), &format!("zh{}", "-abcdefgh".repeat(4))),
    ] {
        assert_eq!(refused(&c, &owner, change).await, codes::INVALID_INPUT);
    }
    // The longest that fit.
    for change in [
        Change::Name(long(64)),
        Change::Description(Some(long(1000))),
        Change::JoinQuestion(Some(long(500))),
        list(
            &"g".repeat(32),
            (0..5).map(|n| format!("{n}{}", long(31))).collect(),
            &format!("zho{}", "-abcdefg".repeat(4)),
        ),
    ] {
        applied(&c, &owner, change).await;
    }
}

#[tokio::test]
async fn only_whom_the_roles_allow_makes_a_change() {
    let c = Community::new("approval").await;
    let dave = c.joined("dave").await;
    let admin = c.admin_app("erin").await;
    dave.settle().await;
    let until = c.clock.now().saturating_add(Duration::from_secs(600));
    let owners = [
        Change::Name("x".into()),
        Change::Description(None),
        Change::Avatar(None),
        Change::JoinMode(JoinMode::Invite),
        Change::Retention { days: 30 },
        Change::HistoryVisible(false),
        Change::FileUploaders(FileUploaders::Admins),
        Change::AddChannel { name: "x".into() },
        Change::RenameChannel {
            key: "talk".into(),
            name: "x".into(),
        },
        Change::MoveChannel {
            key: "talk".into(),
            position: 0,
        },
        Change::RemoveChannel { key: "talk".into() },
        Change::MakeAdmin(dave.id.clone()),
        Change::RevokeAdmin(admin.id.clone()),
        Change::TransferTo(dave.id.clone()),
        Change::List {
            category: "games".into(),
            tags: vec!["x".into()],
            lang: "zh".into(),
        },
        Change::Unlist,
        Change::JoinQuestion(Some("x".into())),
        Change::Dissolve,
    ];
    let admins = [
        Change::Mute {
            user: c.joined("frank").await.id,
            until,
        },
        Change::Unmute(user("frank")),
        Change::MuteAll(true),
    ];
    dave.settle().await;
    admin.settle().await;
    for change in &owners {
        assert_eq!(refused(&c, &admin, change.clone()).await, codes::M_FORBIDDEN);
    }
    for change in owners.iter().chain(&admins) {
        assert_eq!(refused(&c, &dave, change.clone()).await, codes::M_FORBIDDEN);
    }
    // Nor does anyone in a community this device does not follow.
    let stranger = c.member("stranger").await;
    let change = stranger.engine.change(&c.space, Change::MuteAll(true)).await;
    assert_eq!(change.unwrap_err().code, codes::NOT_FOUND);

    // They can know it before.
    let allowed = |app: &Member| app.engine.check_allowed(&c.space, Action::MuteAll);
    assert_eq!(allowed(&admin), Ok(()));
    assert_eq!(allowed(&dave).unwrap_err().code, codes::M_FORBIDDEN);
    assert_eq!(allowed(&stranger).unwrap_err().code, codes::NOT_FOUND);
}

#[tokio::test]
async fn an_encrypted_community_does_not_become_open() {
    // Whatever the server would say to it.
    for c in [
        Community::new("approval").await,
        Community::hiding_its_encryption().await,
    ] {
        let owner = c.owner_app().await;
        let open = Change::JoinMode(JoinMode::Open);
        assert_eq!(
            refused(&c, &owner, open.clone()).await,
            USIR_COMMUNITY_UNSUPPORTED_CHANGE
        );
        // Also once the server shows it as open.
        c.show_settings(settings("open")).await;
        owner.settle().await;
        assert_eq!(refused(&c, &owner, open).await, USIR_COMMUNITY_UNSUPPORTED_CHANGE);
    }
}

#[tokio::test]
async fn the_owner_who_asks_for_approval_writes_nothing_readable_from_then_on() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    assert_eq!(owner.rules(&c), OPEN);
    let mut asked = Box::pin(owner.engine.change(&c.space, Change::JoinMode(JoinMode::Approval)));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    // The server took the change and shows nothing of it: the device goes
    // by what it wrote, also after a restart.
    assert!(owner.shown_encrypted(&c));
    assert_eq!(owner.rules(&c), c.encrypted_rules());
    let restarted = owner.restart(&c).await;
    c.show_settings(settings("open")).await;
    restarted.engine.begin().await.unwrap();
    assert!(restarted.shown_encrypted(&c));
}

#[tokio::test]
async fn a_dissolved_community_offers_nothing_more() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    owner.engine.ban(&c.space, &user("stranger"), None).await.unwrap();
    owner.settle().await;
    assert_eq!(owner.engine.banned(&c.space).unwrap().len(), 1);
    let at = c.clock.now();
    // The reconciler reports nothing: it takes everyone out.
    let effect = owner.engine.change(&c.space, Change::Dissolve).now_or_never();
    assert_eq!(effect.expect("at once").unwrap(), Effect::Applied);
    assert_eq!(
        c.content(events::DISSOLVED, "").await,
        Some(json!({ "v": 1, "dissolved_ts": at.as_millis() }))
    );
    let view = owner.view(&c);
    assert_eq!(view.state, CommunityState::Dissolved { at: Some(at) });
    assert_eq!(view.actions, []);
    assert_eq!(owner.engine.banned(&c.space), Some(Vec::new()));
    assert!(owner.hears_at_once(&c).await, "before any sync");
    let restarted = owner.restart(&c).await;
    c.service.kick(&c.space, &owner.id, None).await.unwrap();
    restarted.engine.begin().await.unwrap();
    restarted.settle().await;
    assert_eq!(restarted.view(&c).state, CommunityState::Dissolved { at: Some(at) });
}

#[tokio::test]
async fn what_the_communitys_server_rejects_fails_with_its_code() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let before = c.content(events::SETTINGS, "").await.unwrap();
    for (reason, code) in [
        (RejectReason::LimitExceeded, USIR_COMMUNITY_LIMIT_EXCEEDED),
        (RejectReason::UnsupportedChange, USIR_COMMUNITY_UNSUPPORTED_CHANGE),
        (RejectReason::InvalidMuteTarget, USIR_COMMUNITY_INVALID_MUTE_TARGET),
        (RejectReason::InvalidFormat, USIR_COMMUNITY_INVALID_STATE),
        (RejectReason::InsufficientPower, USIR_COMMUNITY_INVALID_STATE),
        (RejectReason::Other, USIR_COMMUNITY_INVALID_STATE),
    ] {
        let change = Change::Retention { days: 1000 };
        let error = make(&c, &owner, change, Rejects(before.clone(), reason))
            .await
            .unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Forbidden, code),
            "{reason:?}"
        );
        // The view has what is in effect, and does not say it twice.
        let hints = owner.view(&c).hints;
        assert!(hints.contains(&Hint::Retention { days: 90 }));
        assert!(!hints.iter().any(|h| matches!(h, Hint::ChangeRejected { .. })));
    }

    // The status names the newest 20 only, and this change is older: it was
    // rejected if the service account wrote over it, not if the owner did
    // so on another device.
    let other =
        |n: usize| json!({ "event_id": format!("$other{n}"), "type": events::MUTE, "reason": "invalid_format" });
    for (by, rejected) in [(&c.service, true), (&c.owner, false)] {
        let mut asked = Box::pin(owner.engine.change(&c.space, Change::Retention { days: 1000 }));
        assert!(futures::poll!(asked.as_mut()).is_pending());
        let over = StateEvent::new(events::SETTINGS, before.clone());
        let over = by.send_state(&c.space, over).await.unwrap();
        c.report(&over, (0..20).map(other).collect()).await;
        owner.settle().await;
        match asked.now_or_never().unwrap() {
            Ok(effect) => assert_eq!((effect, rejected), (Effect::Applied, false)),
            Err(error) => assert_eq!((error.code.as_str(), rejected), (USIR_COMMUNITY_INVALID_STATE, true)),
        }
    }
}

#[tokio::test]
async fn a_change_rejected_after_the_wait_shows_in_the_view() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let before = c.content(events::SETTINGS, "").await.unwrap();
    let mut asked = Box::pin(owner.engine.change(&c.space, Change::Retention { days: 1000 }));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    owner.settle().await;
    c.clock.advance(CONFIRM_WITHIN - Duration::from_millis(1));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    c.clock.advance(Duration::from_millis(1));
    assert_eq!(asked.now_or_never().unwrap().unwrap(), Effect::Unconfirmed);

    c.reconcile(Rejects(before, RejectReason::LimitExceeded)).await;
    assert!(changed(&owner.settle().await, &c.space));
    let rejected = Hint::ChangeRejected {
        event_type: events::SETTINGS.into(),
        reason: RejectReason::LimitExceeded,
    };
    assert!(owner.view(&c).hints.contains(&rejected));
    assert!(owner.engine.communities()[0].hints.contains(&rejected));
    // Another kind of change leaves it, the next one of its kind ends it,
    // before any answer.
    applied(&c, &owner, Change::MuteAll(true)).await;
    assert!(owner.view(&c).hints.contains(&rejected));
    let mut asked = Box::pin(owner.engine.change(&c.space, Change::Retention { days: 30 }));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    assert!(!owner.view(&c).hints.contains(&rejected));
    assert!(owner.hears_at_once(&c).await);
    c.reconcile(Applies).await;
    owner.settle().await;
    assert_eq!(asked.now_or_never().unwrap().unwrap(), Effect::Applied);
    assert!(!owner.view(&c).hints.contains(&rejected));
}

#[tokio::test]
async fn a_change_builds_on_the_one_before_that_no_sync_brought_yet() {
    let c = Community::new("open").await;
    let (dave, erin) = (c.joined("dave").await, c.joined("erin").await);
    let (owner, knobs) = c.owner_app_flaky().await;
    // The gateway has the state as of its last sync.
    knobs.hold(&c, &[events::SETTINGS, events::ROLES]).await;
    let changes = [
        Change::Retention { days: 30 },
        Change::HistoryVisible(false),
        Change::MakeAdmin(dave.id.clone()),
        Change::MakeAdmin(erin.id.clone()),
    ];
    let mut waiting: Vec<_> = changes
        .map(|change| Box::pin(owner.engine.change(&c.space, change)))
        .into();
    for asked in &mut waiting {
        assert!(futures::poll!(asked.as_mut()).is_pending());
    }
    let settings = c.content(events::SETTINGS, "").await.unwrap();
    assert_eq!(settings["retention_days"], 30);
    assert_eq!(settings["history_visible"], false);
    let admins = json!({ "v": 1, "admins": [dave.id, erin.id] });
    assert_eq!(c.content(events::ROLES, "").await, Some(admins));

    knobs.release();
    c.reconcile(Applies).await;
    owner.settle().await;
    for asked in waiting {
        assert_eq!(asked.now_or_never().unwrap().unwrap(), Effect::Applied);
    }
}

#[tokio::test]
async fn the_same_change_again_is_not_written_and_has_the_same_outcome() {
    let c = Community::new("open").await;
    let dave = c.joined("dave").await;
    let owner = c.owner_app().await;
    let until = c.clock.now().saturating_add(Duration::from_secs(600));
    let before = c.content(events::SETTINGS, "").await.unwrap();
    for (change, event_type, state_key, before) in [
        (
            Change::MakeAdmin(dave.id.clone()),
            events::ROLES,
            "",
            json!({ "v": 1, "admins": [] }),
        ),
        (Change::Retention { days: 7 }, events::SETTINGS, "", before),
        (
            Change::MuteAll(true),
            events::MUTE_ALL,
            "",
            json!({ "v": 1, "enabled": false }),
        ),
        (
            Change::Mute {
                user: dave.id.clone(),
                until,
            },
            events::MUTE,
            "dave:hs1.usir.test",
            json!({}),
        ),
        (
            Change::JoinQuestion(Some("为什么？".into())),
            events::JOIN_QUESTION,
            "",
            json!({}),
        ),
    ] {
        let mut asked = Box::pin(owner.engine.change(&c.space, change.clone()));
        assert!(futures::poll!(asked.as_mut()).is_pending());
        let written = c.newest().await;
        let mut again = Box::pin(owner.engine.change(&c.space, change.clone()));
        assert!(futures::poll!(again.as_mut()).is_pending());
        assert_eq!(c.newest().await, written, "{change:?}");
        let desired = c.desired().await;
        let last = desired.last().unwrap();
        assert_eq!(last.event_type, event_type);
        assert_eq!(last.state_key.as_deref(), Some(state_key));
        c.reconcile(Rejects(before, RejectReason::LimitExceeded)).await;
        owner.settle().await;
        for asked in [asked, again] {
            let error = asked.now_or_never().expect("both").unwrap_err();
            assert_eq!(error.code, USIR_COMMUNITY_LIMIT_EXCEEDED, "{change:?}");
        }
    }
}

#[tokio::test]
async fn the_state_read_anew_settles_a_change_too() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let mut asked = Box::pin(owner.engine.change(&c.space, Change::MuteAll(true)));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    c.reconcile(Applies).await;
    owner.engine.load_from_server(&c.space).await.unwrap();
    assert_eq!(asked.now_or_never().unwrap().unwrap(), Effect::Applied);

    // Also one that nobody waits for any more.
    let before = c.content(events::SETTINGS, "").await.unwrap();
    let mut asked = Box::pin(owner.engine.change(&c.space, Change::Retention { days: 1000 }));
    assert!(futures::poll!(asked.as_mut()).is_pending());
    c.clock.advance(CONFIRM_WITHIN);
    assert_eq!(asked.now_or_never().unwrap().unwrap(), Effect::Unconfirmed);
    c.reconcile(Rejects(before, RejectReason::LimitExceeded)).await;
    owner.engine.load_from_server(&c.space).await.unwrap();
    let rejected = Hint::ChangeRejected {
        event_type: events::SETTINGS.into(),
        reason: RejectReason::LimitExceeded,
    };
    assert!(owner.view(&c).hints.contains(&rejected));
}

#[tokio::test]
async fn admins_remove_and_ban_members_only() {
    let c = Community::new("open").await;
    let (dave, frank, gone) = (c.joined("dave").await, c.joined("frank").await, c.joined("gone").await);
    let admin = c.admin_app("erin").await;
    // Somebody who left is on the list still: only the owner may change it.
    let roles = json!({ "v": 1, "admins": [gone.id, admin.id] });
    c.service
        .send_state(&c.space, StateEvent::new(events::ROLES, roles.clone()))
        .await
        .unwrap();
    gone.client.leave(&c.space).await.unwrap();
    admin.settle().await;
    admin.engine.remove(&c.space, &dave.id, Some(" 发广告 ")).await.unwrap();
    dave.settle().await;
    let view = dave.view(&c);
    assert_eq!(view.state, CommunityState::Removed { by_operator: false });
    assert_eq!(view.reason.as_deref(), Some("发广告"));
    admin.engine.ban(&c.space, &frank.id, Some("  ")).await.unwrap();
    frank.settle().await;
    assert_eq!(frank.view(&c).state, CommunityState::Banned { by_operator: false });
    assert_eq!(frank.view(&c).reason, None);
    admin.settle().await;

    for (target, code) in [
        (user("owner"), codes::M_FORBIDDEN),
        (admin.id.clone(), codes::M_FORBIDDEN),
        (user("usir-service"), codes::M_FORBIDDEN),
        (dave.id.clone(), codes::NOT_FOUND),
        (user("stranger"), codes::NOT_FOUND),
    ] {
        let refused = admin.engine.remove(&c.space, &target, None).await.unwrap_err();
        assert_eq!(refused.code, code, "{target}");
    }
    let too_long = "长".repeat(501);
    let owner = c.owner_app().await;
    let refused = owner
        .engine
        .remove(&c.space, &admin.id, Some(&too_long))
        .await
        .unwrap_err();
    assert_eq!(refused.code, codes::INVALID_INPUT);
    assert_eq!(
        membership_in(&c.owner, &c.space, &admin.id).await,
        Some(Membership::Join)
    );
    assert_eq!(c.content(events::ROLES, "").await, Some(roles), "still an admin");
    // The members' apps do not offer it, nor does the engine do it.
    let gil = c.joined("gil").await;
    for result in [
        gil.engine.remove(&c.space, &admin.id, None).await,
        gil.engine.ban(&c.space, &admin.id, None).await,
    ] {
        assert_eq!(result.unwrap_err().code, codes::M_FORBIDDEN);
    }

    // Nor do those of an admin who left.
    admin.settle().await;
    let actions = |member: &Member| -> Vec<_> {
        let members = member.engine.members(&c.space).unwrap();
        members.into_iter().flat_map(|m| m.actions).collect()
    };
    assert!(!actions(&admin).is_empty());
    admin.client.leave(&c.space).await.unwrap();
    admin.settle().await;
    assert_eq!(actions(&admin), []);
}

#[tokio::test]
async fn an_admin_whom_the_owner_takes_out_is_none_when_they_come_back() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    for ban in [false, true] {
        let admin = c.admin_app("erin").await;
        owner.settle().await;
        let id = &admin.id;
        if ban {
            owner.engine.ban(&c.space, id, None).await.unwrap();
        } else {
            owner.engine.remove(&c.space, id, None).await.unwrap();
        }
        assert_eq!(
            c.content(events::ROLES, "").await,
            Some(json!({ "v": 1, "admins": [] }))
        );
        let expected = if ban { Membership::Ban } else { Membership::Leave };
        assert_eq!(membership_in(&c.owner, &c.space, id).await, Some(expected));
        owner.settle().await;
        if !ban {
            c.server.force_join(&c.space, id).unwrap();
            admin.settle().await;
            assert_eq!(admin.view(&c).role, Role::Member);
        }
    }
}

#[tokio::test]
async fn an_invitation_is_taken_back() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await.id;
    owner.engine.invite(&c.space, &dave, &()).await.unwrap();
    owner.settle().await;
    owner.engine.remove(&c.space, &dave, None).await.unwrap();
    assert_eq!(membership_in(&c.owner, &c.space, &dave).await, Some(Membership::Leave));
}

/// Another server hears of an invitation taken back, not of a ban.
#[tokio::test]
async fn a_ban_ends_the_invitation_on_another_server() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    for (name, declines) in [("dave", false), ("erin", true)] {
        let invited = c.member(name).await;
        c.server.make_remote_applicant(&invited.id);
        c.owner.invite(&c.space, &invited.id).await.unwrap();
        for device in [&owner, &invited] {
            device.settle().await;
        }
        assert_eq!(invited.view(&c).state, CommunityState::Invited);
        if declines {
            // The owner's phone does not know yet.
            invited.engine.leave(&c.space).await.unwrap();
        }
        owner.engine.ban(&c.space, &invited.id, Some("骚扰")).await.unwrap();
        invited.settle().await;
        assert_eq!(invited.engine.view(&c.space), None);
        let there = membership_in(&c.owner, &c.space, &invited.id).await;
        assert_eq!(there, Some(Membership::Ban));
    }

    // Without the network nothing is done by halves.
    let frank = c.member("frank").await;
    c.owner.invite(&c.space, &frank.id).await.unwrap();
    owner.settle().await;
    knobs.kicks_to_fail.store(1, Ordering::SeqCst);
    let failed = owner.engine.ban(&c.space, &frank.id, None).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    let there = membership_in(&c.owner, &c.space, &frank.id).await;
    assert_eq!(there, Some(Membership::Invite));
}

#[tokio::test]
async fn applicants_and_strangers_can_be_banned_and_bans_lifted() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    let erin = c.joined("erin").await;
    owner.settle().await;
    let start = c.clock.now();
    for (id, reason) in [(&dave.id, Some("骚扰")), (&erin.id, None), (&user("stranger"), None)] {
        owner.engine.ban(&c.space, id, reason).await.unwrap();
        c.clock.advance(Duration::from_secs(1));
    }
    c.service.ban(&c.space, &user("operators"), None).await.unwrap();
    owner.settle().await;
    let banned = owner.engine.banned(&c.space).unwrap();
    let of = |account: &str| banned.iter().find(|b| b.user_id == user(account)).unwrap();
    let order: Vec<_> = banned.iter().map(|b| b.user_id.clone()).collect();
    assert_eq!(
        order,
        [user("operators"), user("stranger"), user("erin"), user("dave")],
        "the latest first"
    );
    assert_eq!(of("dave").reason.as_deref(), Some("骚扰"));
    assert_eq!(of("dave").since, Some(start));
    assert_eq!(of("dave").by, Some(user("owner")));
    assert_eq!(of("operators").by, None, "the server's operator");
    // Banned already.
    let again = owner.engine.ban(&c.space, &dave.id, None).await.unwrap_err();
    assert_eq!(again.code, codes::NOT_FOUND);

    owner.engine.unban(&c.space, &dave.id).await.unwrap();
    owner.settle().await;
    assert_eq!(owner.engine.banned(&c.space).unwrap().len(), 3);
    let again = owner.engine.unban(&c.space, &dave.id).await.unwrap_err();
    assert_eq!(again.code, codes::NOT_FOUND);

    // Not for somebody who is no admin any more, though the reconciler has
    // not taken their power yet.
    let frank = c.admin_app("frank").await;
    assert_eq!(frank.engine.banned(&c.space).unwrap().len(), 3);
    let nobody = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [] }));
    c.service.send_state(&c.space, nobody).await.unwrap();
    frank.settle().await;
    assert_eq!(frank.engine.banned(&c.space), Some(Vec::new()));
    let refused = frank.engine.unban(&c.space, &erin.id).await.unwrap_err();
    assert_eq!(refused.code, codes::M_FORBIDDEN);
    assert_eq!(membership_in(&c.owner, &c.space, &erin.id).await, Some(Membership::Ban));
}
