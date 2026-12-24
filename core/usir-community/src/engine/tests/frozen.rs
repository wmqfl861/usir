// SPDX-License-Identifier: AGPL-3.0-only

//! The operator of the community's server closes it: it is frozen for some
//! days, in which they can take that back, and then dissolved
//! (`org.usir.community.frozen`).

use std::collections::BTreeSet;

use usir_types::ReportReason;

use super::*;
use crate::ReportTarget;
use crate::roles::Action;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl Community {
    /// The service account freezes the community until `dissolves`; `None`:
    /// the operator took it back.
    async fn freeze(&self, dissolves: Option<Timestamp>) {
        let frozen = match dissolves {
            Some(at) => json!({ "v": 1, "frozen": true, "dissolves_ts": at.as_millis() }),
            None => json!({ "v": 1, "frozen": false }),
        };
        let event = StateEvent::new(events::FROZEN, frozen);
        self.service.send_state(&self.space, event).await.unwrap();
    }

    /// The same, for a week from now. Gives when it is over.
    async fn freeze_for_a_week(&self) -> Timestamp {
        let dissolves = self.clock.now().saturating_add(7 * DAY);
        self.freeze(Some(dissolves)).await;
        dissolves
    }
}

/// What `member` may do, whatever the order.
fn may(member: &Member, c: &Community) -> BTreeSet<String> {
    let actions = member.view(c).actions.into_iter();
    actions.map(|action| format!("{action:?}")).collect()
}

fn named(actions: &[Action]) -> BTreeSet<String> {
    actions.iter().map(|action| format!("{action:?}")).collect()
}

#[tokio::test]
async fn a_community_that_is_being_closed_says_until_when_and_offers_little() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let admin = c.admin_app("bob").await;
    let member = c.joined("carol").await;
    let applicant = c.cross_signed_member("dave").await;
    applicant.engine.apply(c.here(), Some("想一起读书")).await.unwrap();
    c.owner.ban(&c.space, &user("mallory"), None).await.unwrap();
    c.write_status(&[(&member.id, c.clock.now(), &["talk"])]).await;
    let everybody = [&owner, &admin, &member];
    let shown = |one: &Member| {
        let engine = &one.engine;
        (
            one.view(&c),
            engine.members(&c.space),
            engine.applications(&c.space),
            engine.waiting(&c.space),
            engine.banned(&c.space),
        )
    };
    let mut before = Vec::new();
    for one in everybody {
        one.settle().await;
        let (view, _, applications, waiting, banned) = shown(one);
        let reviews = usize::from(one.id != member.id);
        assert_eq!(view.dissolves, None);
        assert_eq!(view.applications as usize, reviews);
        assert_eq!(applications.unwrap().len(), reviews);
        assert_eq!(waiting.unwrap().len(), reviews);
        assert_eq!(banned.unwrap().len(), reviews);
        before.push(shown(one));
    }

    let dissolves = c.freeze_for_a_week().await;
    for one in everybody {
        assert!(changed(&one.settle().await, &c.space));
        let (view, members, applications, waiting, banned) = shown(one);
        assert_eq!((view.state, view.dissolves), (CommunityState::Member, Some(dissolves)));
        assert_eq!(view.applications, 0);
        let waits = |hint: &Hint| matches!(hint, Hint::MembersWaiting { .. });
        assert!(!view.hints.iter().any(waits), "{:?}", view.hints);
        assert!(members.unwrap().iter().all(|other| other.actions.is_empty()));
        assert_eq!(
            (applications, waiting, banned),
            (Some(Vec::new()), Some(Vec::new()), Some(Vec::new()))
        );
    }
    assert_eq!(may(&owner, &c), named(&[Action::Dissolve, Action::Report]));
    for one in [&admin, &member] {
        assert_eq!(may(one, &c), named(&[Action::Leave, Action::Report]));
    }

    // The app knows it also when it starts without a network.
    let restarted = admin.restart(&c).await;
    restarted.engine.start().await.unwrap();
    assert_eq!(restarted.view(&c).dissolves, Some(dissolves));

    // Taken back, everything is as it was.
    c.freeze(None).await;
    for (one, before) in everybody.into_iter().zip(before) {
        assert!(changed(&one.settle().await, &c.space));
        assert_eq!(shown(one), before);
    }
}

/// The account came in on another phone, and the server does not answer this
/// one: it has what the sync brought.
#[tokio::test]
async fn a_phone_that_cannot_ask_knows_until_when_too() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let dissolves = c.freeze_for_a_week().await;
    c.server.force_join(&c.space, &bob.id).unwrap();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    bob.settle().await;
    let view = bob.view(&c);
    assert_eq!((view.state, view.dissolves), (CommunityState::Member, Some(dissolves)));
    assert_eq!(may(&bob, &c), named(&[Action::Leave, Action::Report]));
}

#[tokio::test]
async fn nobody_manages_a_community_that_is_being_closed() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let admin = c.admin_app("bob").await;
    let member = c.joined("carol").await;
    let applicant = c.cross_signed_member("dave").await;
    applicant.engine.apply(c.here(), None).await.unwrap();
    c.freeze_for_a_week().await;
    for one in [&owner, &admin, &member] {
        one.settle().await;
        let refused = [
            one.engine.approve(&c.space, &applicant.id, &()).await.err(),
            one.engine.reject(&c.space, &applicant.id, None).await.err(),
            one.engine.invite(&c.space, &user("erin"), &()).await.err(),
            one.engine.complete_invites(&c.space, &[], &()).await.err(),
            one.engine.change(&c.space, Change::MuteAll(true)).await.err(),
            one.engine.remove(&c.space, &member.id, None).await.err(),
            one.engine.ban(&c.space, &member.id, None).await.err(),
            one.engine.unban(&c.space, &member.id).await.err(),
            one.engine.set_nickname(&c.space, Some("书虫")).await.err(),
            one.engine.file_usage(&c.space).await.err(),
        ];
        for (at, error) in refused.into_iter().enumerate() {
            let error = error.unwrap_or_else(|| panic!("{} may do number {at}", one.id));
            assert_eq!(error.code, codes::M_FORBIDDEN, "number {at}");
        }
    }
    // Nothing of it got out.
    let still = membership_in(&c.owner, &c.space, &applicant.id).await;
    assert_eq!(still, Some(Membership::Knock));
    assert_eq!(membership_in(&c.owner, &c.space, &user("erin")).await, None);
    let mutes = c.service.state(&c.space, events::MUTE_ALL, "").await.unwrap();
    assert_eq!(mutes, None);
}

#[tokio::test]
async fn members_still_report_and_leave_and_the_owner_dissolves_at_once() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let member = c.cross_signed_member("carol").await;
    let spammer = c.cross_signed_member("dave").await;
    for one in [&member, &spammer] {
        c.lets_in(&owner, one).await;
    }
    let dissolves = c.freeze_for_a_week().await;
    for one in [&owner, &member, &spammer] {
        one.settle().await;
    }

    let target = ReportTarget::Member(spammer.id.clone());
    let recipients = member.engine.report_recipients(&c.space, &target).await;
    assert_eq!(recipients.unwrap(), std::slice::from_ref(&owner.id));
    member
        .engine
        .report(&c.space, &target, ReportReason::Spam, None)
        .await
        .unwrap();
    owner.settle().await;
    owner.engine.tick().await.unwrap();
    assert_eq!(owner.engine.received_reports(&c.space).len(), 1);

    spammer.engine.leave(&c.space).await.unwrap();
    let left = spammer.view(&c);
    assert_eq!((left.state, left.dissolves), (CommunityState::Left, None));
    // The owner cannot leave it, but need not wait for the operator.
    let stays = owner.engine.leave(&c.space).await.unwrap_err();
    assert_eq!(stays.code, codes::M_FORBIDDEN);
    let now = c.clock.now();
    assert!(now < dissolves);
    let effect = owner.engine.change(&c.space, Change::Dissolve).await.unwrap();
    assert_eq!(effect, Effect::Applied);
    let view = owner.view(&c);
    assert_eq!(view.state, CommunityState::Dissolved { at: Some(now) });
    assert_eq!((view.dissolves, view.actions), (None, Vec::new()));
}

#[tokio::test]
async fn invitations_stop_meanwhile_and_go_on_once_it_is_taken_back() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "关闭之前").await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // The network goes after two channels.
    knobs.offline_after(2);
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements", "files"]);
    carol.settle().await;
    c.write_status(&[(&carol.id, c.clock.now(), &["general", "talk"])])
        .await;
    let dissolves = c.freeze_for_a_week().await;
    knobs.online();
    owner.settle().await;

    // Nothing is due, and an admin cannot complete her either.
    let tries = knobs.history_tries();
    assert_eq!(owner.engine.next_deadline(), None);
    for _ in 0..3 {
        c.clock.advance(DAY);
        owner.engine.tick().await.unwrap();
    }
    assert_eq!(knobs.history_tries(), tries);
    assert!(c.clock.now() < dissolves);
    // She still reads the channels that she is in.
    assert_eq!(carol.access(&c, "announcements"), full());

    c.freeze(None).await;
    owner.settle().await;
    let due = owner.engine.next_deadline().expect("invitations to go on with");
    assert!(due <= c.clock.now());
    owner.engine.tick().await.unwrap();
    reads_every_channel(&c, &carol, &earlier).await;
}

#[tokio::test]
async fn a_batch_stops_where_it_is_when_the_community_is_closed() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "关闭之前").await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // The operator closes it while the invitations go out, and the phone
    // hears of it at once.
    c.freeze_for_a_week().await;
    let mut news = owner.client.sync_once(Duration::ZERO).await.unwrap();
    sort_by_room(&mut news, &owner.id);
    let engine = &owner.engine;
    let midway = Midway::new(|| {
        for item in &news {
            engine.handle(item).now_or_never().expect("at once").unwrap();
        }
    });
    let sent = engine.approve(&c.space, &carol.id, &midway).await.unwrap();
    assert_eq!(sent.invited, ["announcements"]);
    let (key, error) = sent.stopped.expect("stopped");
    assert_eq!((key.as_str(), error.code.as_str()), ("files", codes::M_FORBIDDEN));
    assert_eq!(knobs.history_tries(), 1, "nothing is sent any more");

    // The others go out once that is taken back.
    c.freeze(None).await;
    c.write_status(&[(&carol.id, c.clock.now(), &["files", "general", "talk"])])
        .await;
    owner.settle().await;
    let due = owner.engine.next_deadline().expect("invitations to go on with");
    c.clock.set(due.max(c.clock.now()));
    owner.engine.tick().await.unwrap();
    reads_every_channel(&c, &carol, &earlier).await;
}

#[tokio::test]
async fn somebody_invited_before_still_comes_in() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let erin = c.member("erin").await;
    owner.engine.invite(&c.space, &erin.id, &()).await.unwrap();
    let dissolves = c.freeze_for_a_week().await;
    erin.settle().await;
    // What came along with the invitation says nothing of it.
    assert_eq!(erin.view(&c).state, CommunityState::Invited);

    erin.engine.join(c.here()).await.unwrap();
    let view = erin.view(&c);
    assert_eq!((view.state, view.dissolves), (CommunityState::Member, Some(dissolves)));
    assert_eq!(may(&erin, &c), named(&[Action::Leave, Action::Report]));
    c.reconcile_join(&erin.id);
    erin.settle().await;
    for (key, ..) in CHANNELS {
        assert_eq!(erin.access(&c, key), full(), "{key}");
    }
}
