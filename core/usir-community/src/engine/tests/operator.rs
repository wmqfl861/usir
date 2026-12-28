// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator of the community's server does to who is in it has a
//! line in one of the channels, and nothing else that happens to them.

use usir_types::archive::MemberChange;
use usir_types::matrix::ReplacedState;

use super::recipients::much_goes_on;
use super::*;

/// Those of `updates` that are for a line.
fn lines(updates: Vec<Update>) -> Vec<ByOperator> {
    let lines = updates.into_iter().filter_map(|update| match update {
        Update::ByOperator(done) => Some(done),
        _ => None,
    });
    lines.collect()
}

impl Community {
    /// The one that says what happened to `who` just now.
    fn line(&self, channel: &str, who: &Member, change: MemberChange) -> ByOperator {
        ByOperator {
            channel: self.room(channel).clone(),
            service: user("usir-service"),
            user: who.id.clone(),
            change,
            at: self.clock.now(),
        }
    }

    /// The service account changes the membership of `member`, which was
    /// `before`, as a sync brings it.
    fn by_service(&self, member: &UserId, before: Option<&str>, content: Value) -> SyncItem {
        let replaced = |before| ReplacedState {
            event_id: EventId::new("$before"),
            content: Some(json!({ "membership": before })),
        };
        SyncItem::Timeline(RoomEvent {
            room_id: self.space.clone(),
            event_id: EventId::new("$after"),
            sender: user("usir-service"),
            event_type: "m.room.member".into(),
            state_key: Some(member.as_str().to_owned()),
            origin_server_ts: self.clock.now(),
            content,
            encryption: EventEncryption::Plain,
            replaces: before.map(replaced),
            sent_as: None,
        })
    }
}

/// Everybody hears of it but the one it is about, whose app shows where they
/// are with the community.
#[tokio::test]
async fn what_the_operator_does_to_the_members_has_a_line() {
    let c = Community::new("approval").await;
    let (owner, bob, carol) = (c.owner_app().await, c.insider("bob").await, c.insider("carol").await);
    let mallory = c.member("mallory").await;
    for member in [&owner, &bob, &carol] {
        member.settle().await;
    }
    // From here on this account gets the keys.
    c.service.invite(&c.space, &mallory.id).await.unwrap();
    for member in [&owner, &bob, &carol] {
        let line = c.line("general", &mallory, MemberChange::Invited);
        assert_eq!(lines(member.settle().await), [line]);
    }
    mallory.client.join(&c.space).await.unwrap();
    assert_eq!(lines(bob.settle().await), []);

    c.service.kick(&c.space, &mallory.id, None).await.unwrap();
    c.service.ban(&c.space, &carol.id, None).await.unwrap();
    let removed = c.line("general", &mallory, MemberChange::Removed);
    let banned = c.line("general", &carol, MemberChange::Banned);
    for member in [&owner, &bob] {
        assert_eq!(lines(member.settle().await), [removed.clone(), banned.clone()]);
    }
    assert_eq!(lines(carol.settle().await), [removed]);
    assert_eq!(carol.view(&c).state, CommunityState::Banned { by_operator: true });
}

/// Neither what the members and those who run the community do, nor what
/// changes nothing about who is in it.
#[tokio::test]
async fn nothing_else_has_a_line() {
    let c = Community::new("approval").await;
    let (owner, bob, carol) = (c.owner_app().await, c.insider("bob").await, c.insider("carol").await);
    let dave = c.approved(&owner, "dave").await;
    bob.settle().await;
    dave.engine.leave(&c.space).await.unwrap();
    c.owner.kick(&c.space, &carol.id, None).await.unwrap();
    c.owner.ban(&c.space, &dave.id, None).await.unwrap();
    // The operator lifts the ban, and turns down an application.
    c.service.unban(&c.space, &dave.id, None).await.unwrap();
    c.service.ban(&c.space, &dave.id, None).await.unwrap();
    c.service.unban(&c.space, &dave.id, None).await.unwrap();
    dave.engine.apply(c.here(), None).await.unwrap();
    c.service.kick(&c.space, &dave.id, None).await.unwrap();
    for member in [&owner, &bob] {
        assert_eq!(lines(member.settle().await), []);
    }
}

/// The service account names what it follows from, or why it undid a join.
#[tokio::test]
async fn only_what_follows_from_nothing_is_the_operators() {
    let c = Community::new("approval").await;
    let (bob, carol) = (c.insider("bob").await, c.insider("carol").await);
    let cause = |error: Option<&str>| {
        let mut cause = json!({ "v": 1, "event_id": "$cause" });
        if let Some(error) = error {
            cause["error"] = json!({ "errcode": error });
        }
        cause
    };
    let full = cause(Some("USIR_COMMUNITY_LIMIT_EXCEEDED"));
    let blocked = cause(Some("USIR_GOVERNANCE_SERVER_BLOCKED"));
    let (invite, leave, ban) = ("invite", "leave", "ban");
    let removed = Some(MemberChange::Removed);
    for (before, membership, cause, change) in [
        (Some("join"), leave, None, removed),
        (Some("invite"), leave, None, removed),
        (Some("join"), ban, None, Some(MemberChange::Banned)),
        (Some("invite"), ban, None, Some(MemberChange::Banned)),
        (Some("leave"), invite, None, Some(MemberChange::Invited)),
        // An application that the operator lets in.
        (Some("knock"), invite, None, Some(MemberChange::Invited)),
        (None, invite, None, Some(MemberChange::Invited)),
        // Whoever was not in does not go.
        (Some("knock"), leave, None, None),
        (Some("knock"), ban, None, None),
        (Some("leave"), ban, None, None),
        (Some("ban"), leave, None, None),
        (Some("invite"), invite, None, None),
        // What an admin did, or a limit.
        (Some("join"), leave, Some(cause(None)), None),
        (Some("join"), ban, Some(cause(None)), None),
        (Some("leave"), invite, Some(cause(None)), None),
        (Some("join"), leave, Some(full), None),
        // The operator blocks their server.
        (Some("join"), leave, Some(blocked), removed),
    ] {
        let mut content = json!({ "membership": membership });
        if let Some(cause) = &cause {
            content[events::CAUSE_FIELD] = cause.clone();
        }
        let event = c.by_service(&carol.id, before, content);
        let updates = bob.engine.handle(&event).await.unwrap();
        let line = change.map(|change| c.line("general", &carol, change));
        assert_eq!(
            lines(updates),
            Vec::from_iter(line),
            "{before:?} {membership} {cause:?}"
        );
    }
    // How a community begins.
    let founds = c.by_service(&user("owner"), Some("leave"), json!({ "membership": "invite" }));
    assert_eq!(lines(bob.engine.handle(&founds).await.unwrap()), []);
    let gone = c.by_service(&user("owner"), Some("join"), json!({ "membership": "leave" }));
    assert_eq!(lines(bob.engine.handle(&gone).await.unwrap()).len(), 1);
    // Something else about somebody.
    let mut other = c.by_service(&carol.id, Some("join"), json!({ "membership": "leave" }));
    if let SyncItem::Timeline(event) = &mut other {
        event.event_type = "org.example.member".into();
    }
    assert_eq!(lines(bob.engine.handle(&other).await.unwrap()), []);
    // The account itself, which nobody else takes out.
    let itself = c.by_service(&user("usir-service"), Some("join"), json!({ "membership": "leave" }));
    assert_eq!(lines(bob.engine.handle(&itself).await.unwrap()), []);
}

/// A server need not say what was before. Then this device goes by what it
/// has seen.
#[tokio::test]
async fn whoever_is_known_to_be_in_can_be_taken_out() {
    let c = Community::new("approval").await;
    let (bob, carol, dave) = (
        c.insider("bob").await,
        c.insider("carol").await,
        c.insider("dave").await,
    );
    bob.settle().await;
    let removed = c.by_service(&carol.id, None, json!({ "membership": "leave" }));
    let line = c.line("general", &carol, MemberChange::Removed);
    // It is the same line however often this comes.
    for _ in 0..2 {
        let updates = bob.engine.handle(&removed).await.unwrap();
        assert_eq!(lines(updates), std::slice::from_ref(&line));
    }
    let unknown = c.by_service(&user("nobody"), None, json!({ "membership": "leave" }));
    assert_eq!(lines(bob.engine.handle(&unknown).await.unwrap()), []);
    // Nobody goes when a ban ends.
    for (membership, change) in [("ban", Some(MemberChange::Banned)), ("leave", None)] {
        c.clock.advance(Duration::from_secs(1));
        let event = c.by_service(&dave.id, None, json!({ "membership": membership }));
        let line = change.map(|change| c.line("general", &dave, change));
        let updates = bob.engine.handle(&event).await.unwrap();
        assert_eq!(lines(updates), Vec::from_iter(line), "{membership}");
    }
}

/// The first chat that the account is in, or else the announcements.
#[tokio::test]
async fn the_line_goes_where_everybody_looks() {
    let c = Community::new("approval").await;
    let (bob, carol) = (c.insider("bob").await, c.insider("carol").await);
    bob.settle().await;
    let removed = c.by_service(&carol.id, Some("join"), json!({ "membership": "leave" }));
    for (channel, left) in [
        ("general", "general"),
        ("talk", "talk"),
        ("announcements", "announcements"),
    ] {
        let updates = bob.engine.handle(&removed).await.unwrap();
        assert_eq!(lines(updates), [c.line(channel, &carol, MemberChange::Removed)]);
        c.service.ban(c.room(left), &bob.id, None).await.unwrap();
        bob.settle().await;
    }
    // Files are no place for that.
    assert_eq!(lines(bob.engine.handle(&removed).await.unwrap()), []);
}

/// The app was closed before the line was written: the device brings the event
/// again, although it has the member as they are after it.
#[tokio::test]
async fn the_line_comes_again_after_a_restart() {
    let c = Community::new("approval").await;
    let (bob, carol) = (c.insider("bob").await, c.insider("carol").await);
    bob.settle().await;
    c.service.kick(&c.space, &carol.id, None).await.unwrap();
    let removed = c.line("general", &carol, MemberChange::Removed);
    for item in bob.client.sync_once(Duration::ZERO).await.unwrap() {
        bob.engine.handle(&item).await.unwrap();
    }
    let bob = bob.restart(&c).await;
    bob.engine.begin().await.unwrap();
    while bob.engine.recall().await.is_some() {}
    assert_eq!(lines(bob.settle().await), [removed]);
}

/// No sync says that they came. The device asks for all members before a
/// message.
#[tokio::test]
async fn the_whole_list_brings_the_line_as_well() {
    let c = Community::new("approval").await;
    let (bob, mallory) = (c.insider("bob").await, c.member("mallory").await);
    bob.settle().await;
    c.server.hide_member(&c.space, &mallory.id).unwrap();
    c.service.invite(&c.space, &mallory.id).await.unwrap();
    much_goes_on(&c, &c.space).await;
    assert_eq!(lines(bob.settle().await), []);
    send_text(&bob, c.room("general"), "今晚八点").await;
    let invited = c.line("general", &mallory, MemberChange::Invited);
    assert_eq!(lines(bob.settle().await), [invited]);
    // The next list has nothing new.
    much_goes_on(&c, &c.space).await;
    bob.settle().await;
    send_text(&bob, c.room("general"), "今晚八点").await;
    assert_eq!(lines(bob.settle().await), []);
}

/// The line needs a name for as long as it is there.
#[tokio::test]
async fn whoever_is_in_a_line_keeps_the_name() {
    let c = Community::new("approval").await;
    let (bob, carol, dave) = (
        c.insider("bob").await,
        c.insider("carol").await,
        c.insider("dave").await,
    );
    for (member, name) in [(&carol, "卡罗"), (&dave, "戴夫")] {
        member.engine.set_nickname(&c.space, Some(name)).await.unwrap();
    }
    bob.settle().await;
    c.service.kick(&c.space, &carol.id, None).await.unwrap();
    c.owner.kick(&c.space, &dave.id, None).await.unwrap();
    bob.settle().await;
    let kept = KeptCommunities::read(&*bob.archive, bob.id.clone()).await.unwrap();
    let name = |member: &Member| kept.sender(&c.space, &member.id).and_then(|sender| sender.display_name);
    assert_eq!(name(&carol).as_deref(), Some("卡罗"));
    assert_eq!(name(&dave), None);
}
