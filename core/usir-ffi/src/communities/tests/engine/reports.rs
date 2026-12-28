// SPDX-License-Identifier: AGPL-3.0-only

//! Reports to the owner and the admins, from the app of the member who
//! reports to theirs and back.

use usir_community::codes::IDENTITY_CHANGED;
use usir_types::error::codes::INVALID_INPUT;

use super::*;
use crate::api::reports::{
    ChannelMessage, ReportDelivery, ReportPerson, ReportReason, ReportRecipient, ReportTarget, SentReport,
    SentReportState,
};
use crate::communities::reports::{received, received_report, sent};

/// Lets the time pass until `done`: the apps do what is due once a second.
pub(super) async fn in_time<T>(world: &World, done: impl Future<Output = T>) -> T {
    let passes = async {
        loop {
            SystemClock.sleep(Duration::from_millis(5)).await;
            world.clock.advance(Duration::from_secs(1));
        }
    };
    tokio::select! {
        done = done => done,
        () = passes => unreachable!("time has no end"),
    }
}

/// An open community of Alice, with Bob and Carol in it.
pub(super) struct Club {
    pub(super) world: World,
    pub(super) id: String,
    community: CommunityRef,
    pub(super) alice: App,
    pub(super) bob: App,
    pub(super) carol: App,
}

impl Club {
    pub(super) async fn new() -> Self {
        let world = World::new();
        let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
        let carol = App::of(&world, "carol").await;
        let id = alice.creates("读书会", JoinMode::Open).await;
        for member in [&bob, &carol] {
            member.api.join_community(id.clone()).await.unwrap();
        }
        let community = named(&id).unwrap();
        Self {
            world,
            id,
            community,
            alice,
            bob,
            carol,
        }
    }

    /// Each of the three as `app` shows them in a report.
    pub(super) async fn people(&self, app: &App) -> [ReportPerson; 3] {
        let mut members = List::of(members(&app.phone.core, &self.community)).await;
        let all = members.until(|members| members.len() == 3).await;
        let person = |of: &App| {
            let sees_accounts = app.user == self.alice.user;
            let is_it = |member: &&MemberEntry| match &member.user_id {
                Some(user) => *user == of.user,
                // An ordinary member knows only two of them for sure.
                None if of.user == app.user => member.is_me,
                None if of.user == self.alice.user => member.role == CommunityRole::Owner,
                None => !member.is_me && member.role == CommunityRole::Member,
            };
            let member = all.iter().find(is_it).expect("all of them are in it");
            ReportPerson {
                handle: member.handle.clone(),
                user_id: sees_accounts.then(|| of.user.clone()),
                display_name: member.display_name.clone(),
                avatar: member.avatar.clone(),
                role: Some(member.role),
            }
        };
        [&self.alice, &self.bob, &self.carol].map(person)
    }

    /// Puts Bob and Carol into a channel, as the server does.
    pub(super) async fn lets_into(&self, key: &str) -> RoomId {
        let is_it = |channel: &&community::ChannelView| channel.key == key;
        let view = self.alice.is_in(&self.id).await;
        let channel = view.channels.iter().find(is_it).expect("there is one");
        let room = RoomId::new(channel.room_id.clone().unwrap());
        for member in [&self.bob, &self.carol] {
            let user = UserId::new(member.user.clone());
            self.world.matrix.force_join(&room, &user).unwrap();
            let is_in = |view: &CommunityView| {
                let channel = view.channels.iter().find(is_it);
                channel.is_some_and(|channel| matches!(channel.access, ChannelAccess::Joined { .. }))
            };
            member.sees(&self.id, is_in).await;
        }
        room
    }

    pub(super) async fn inbox(&self, app: &App) -> List<ReceivedReportListDiff> {
        List::of(received(&app.phone.core, &self.community)).await
    }

    fn outbox(&self, app: &App) -> Heard<Vec<SentReport>> {
        Heard::of(sent(&app.phone.core, &self.community))
    }
}

/// The acceptance criterion for the app of whoever reports and of whoever
/// gets it: a report arrives, and both of them see that it did.
#[tokio::test]
async fn a_report_goes_to_the_owner_and_shows_that_it_arrived() {
    let club = Club::new().await;
    let (hers, his) = (club.alice.opens(&club.id).await, club.bob.opens(&club.id).await);
    let [alice, me, carol] = club.people(&club.bob).await;
    let (mut inbox, mut outbox) = (club.inbox(&club.alice).await, club.outbox(&club.bob));
    assert_eq!((inbox.now(), outbox.next().await), (&[][..], Some(Vec::new())));

    let about = |person: &ReportPerson| ReportTarget::Member {
        handle: person.handle.clone(),
    };
    let to = his.report_recipients(about(&carol)).await.unwrap();
    assert_eq!(to, std::slice::from_ref(&alice));
    let comment = Some("  一直在骂人  ".to_owned());
    let report = his.report(about(&carol), ReportReason::Harassment, comment).await;
    let report = report.unwrap();
    let to_alice = |delivery| ReportRecipient {
        person: alice.clone(),
        delivery,
    };
    let expected = SentReport {
        report_id: report.report_id.clone(),
        reported: Some(carol.clone()),
        message: None,
        reason: ReportReason::Harassment,
        comment: Some("一直在骂人".to_owned()),
        sent_at_ms: club.world.clock.now().as_millis(),
        state: SentReportState::Pending,
        recipients: vec![to_alice(ReportDelivery::Sent)],
    };
    let arrived = SentReport {
        state: SentReportState::Arrived,
        recipients: vec![to_alice(ReportDelivery::Arrived)],
        ..expected.clone()
    };
    // It has gone out when the call returns, and the list has it. Her phone
    // can be so quick that it has confirmed it by then, too.
    assert!([&expected, &arrived].contains(&&report), "{report:?}");
    let mut shown = outbox.now().unwrap();
    assert!(
        [&expected, &arrived].map(std::slice::from_ref).contains(&&*shown),
        "{shown:?}"
    );

    let came = in_time(&club.world, inbox.until(|reports| !reports.is_empty())).await;
    let [got] = came else {
        panic!("there is only one report");
    };
    let [_, bob, carol] = club.people(&club.alice).await;
    let expected_there = ReceivedReport {
        report_id: got.report_id.clone(),
        reporter: bob,
        reported: Some(carol),
        message: None,
        unconfirmed: false,
        reason: ReportReason::Harassment,
        comment: expected.comment.clone(),
        sent_at_ms: expected.sent_at_ms,
        received_at_ms: got.received_at_ms,
        done: false,
    };
    assert_eq!(*got, expected_there);
    let id = got.report_id.clone();
    let has_arrived = |sent: &Vec<SentReport>| sent[0].state == SentReportState::Arrived;
    if !has_arrived(&shown) {
        shown = in_time(&club.world, outbox.until(has_arrived)).await;
    }
    assert_eq!(shown, [arrived]);
    // Nobody else hears of it.
    for other in [&club.bob, &club.carol] {
        assert_eq!(club.inbox(other).await.items, []);
    }

    for done in [true, false] {
        hers.set_report_done(id.clone(), done).await.unwrap();
        assert_eq!(inbox.now()[0].done, done);
    }
    for _ in 0..2 {
        his.dismiss_report(report.report_id.clone()).await.unwrap();
    }
    assert_eq!(outbox.until(|sent| sent.is_empty()).await, []);
    // What else happens in the community is no news for the list.
    his.set_nickname(Some("鲍勃".to_owned())).await.unwrap();
    assert!(outbox.0.try_recv().is_err());

    let nobody = || ReportTarget::Member {
        handle: "nobody".to_owned(),
    };
    let reason = ReportReason::Other;
    for (refused, code) in [
        (his.report_recipients(nobody()).await.map(drop), NOT_FOUND),
        (his.report(nobody(), reason, None).await.map(drop), NOT_FOUND),
        (his.report(about(&me), reason, None).await.map(drop), INVALID_INPUT),
        (hers.set_report_done("nothing".to_owned(), true).await, NOT_FOUND),
        (his.confirm_recipient("nobody".to_owned()).await, NOT_FOUND),
    ] {
        assert_eq!(refused.unwrap_err().code, code);
    }
    // Nothing came up about who she is.
    let unasked = his.confirm_identity(club.alice.user.clone()).await;
    assert_eq!(his.confirm_recipient(alice.handle).await, unasked);
    assert_eq!(unasked.unwrap_err().code, NOT_FOUND);
}

/// A message is reported with whoever sent it. Once another phone has taken
/// over, the reports are there to read, with the names of those in them.
#[tokio::test]
async fn reports_of_messages_stay_when_another_phone_takes_over() {
    let club = Club::new().await;
    let page = club.bob.opens(&club.id).await;
    for (member, name) in [(&club.bob, "小波"), (&club.carol, "小兰")] {
        let hers = member.opens(&club.id).await;
        hers.set_nickname(Some(name.to_owned())).await.unwrap();
    }
    let general = club.lets_into("general").await;
    let matrix = club.carol.phone.core.account.state().login.unwrap().device.matrix;
    let text = json!({ "msgtype": "m.text", "body": "加我赚钱" });
    let spam = matrix.send_message(&general, "m.room.message", text).await.unwrap();
    let spam = ChannelMessage {
        channel: "general".to_owned(),
        message_id: spam.into_string(),
    };

    let mut inbox = club.inbox(&club.alice).await;
    let target = ReportTarget::Message { message: spam.clone() };
    let report = page.report(target, ReportReason::Spam, None).await.unwrap();
    let [_, _, carol] = club.people(&club.bob).await;
    assert_eq!((&report.reported, &report.message), (&Some(carol), &Some(spam.clone())));
    let came = in_time(&club.world, inbox.until(|reports| !reports.is_empty())).await;
    let [got] = &came.to_vec()[..] else {
        panic!("there is only one report");
    };
    let [_, _, carol] = club.people(&club.alice).await;
    assert_eq!((&got.reported, &got.message), (&Some(carol), &Some(spam.clone())));
    assert!(!got.unconfirmed);

    for name in ["alice", "bob"] {
        let new = club.world.phone().await;
        new.log_in(&club.world, &format!("{name}@mail.test")).await;
        new.auth.complete_takeover().await.unwrap();
    }
    // Of the ordinary members it is not said who they are in the community.
    let of_somebody = |person: &ReportPerson, handle: &str, name: &str| ReportPerson {
        handle: handle.to_owned(),
        display_name: Some(name.to_owned()),
        role: None,
        ..person.clone()
    };
    let kept = in_time(
        &club.world,
        inbox.until(|reports| reports.first().is_some_and(|report| report.reporter.role.is_none())),
    );
    let [kept] = kept.await else {
        panic!("it is still there");
    };
    let handles = [&kept.reporter, kept.reported.as_ref().unwrap()].map(|person| person.handle.clone());
    assert_ne!(handles[0], handles[1]);
    let expected = ReceivedReport {
        reporter: of_somebody(&got.reporter, &handles[0], "小波"),
        reported: Some(of_somebody(got.reported.as_ref().unwrap(), &handles[1], "小兰")),
        ..got.clone()
    };
    assert_eq!(*kept, expected);
    let mut outbox = club.outbox(&club.bob);
    let sent = outbox
        .until(|sent| sent[0].reported.as_ref().unwrap().role.is_none())
        .await;
    assert_eq!(sent[0].report_id, report.report_id);
    assert_eq!(sent[0].recipients[0].person.role, Some(CommunityRole::Owner));
    assert_eq!(sent[0].message, Some(spam.clone()));

    let target = || ReportTarget::Message { message: spam.clone() };
    for refused in [
        page.report_recipients(target()).await.map(drop),
        page.report(target(), ReportReason::Spam, None).await.map(drop),
        page.dismiss_report(report.report_id).await,
        page.set_report_done("nothing".to_owned(), true).await,
        page.confirm_recipient("nobody".to_owned()).await,
    ] {
        assert_eq!(refused.unwrap_err(), UsirError::no_session());
    }
}

/// What keeps a report from somebody has a code that the app can name.
#[test]
fn a_report_held_back_says_why() {
    let error = UsirError::new(ErrorKind::Conflict, IDENTITY_CHANGED, "another identity");
    let held_back = usir_community::ReportDelivery::HeldBack(error.clone());
    assert_eq!(ReportDelivery::from(held_back), ReportDelivery::HeldBack { error });
    let waiting = usir_community::ReportDelivery::Waiting;
    assert_eq!(ReportDelivery::from(waiting), ReportDelivery::Waiting);
}

/// Whom a report accuses is what the phone of the owner found out, and not
/// what the report says.
#[test]
fn a_report_accuses_nobody_on_its_word_alone() {
    let user = |name: &str| UserId::new(format!("@{name}:hs1.usir.test"));
    let named = |user: &UserId| ReportPerson {
        handle: user.as_str().to_owned(),
        user_id: None,
        display_name: None,
        avatar: None,
        role: None,
    };
    let report = usir_community::events::Report {
        report_id: "report".to_owned(),
        community: elsewhere("!book"),
        message: None,
        user_id: Some(user("carol")),
        reason: usir_types::ReportReason::Hate,
        comment: None,
        sent: Timestamp::from_millis(1),
    };
    let mut got = usir_community::ReceivedReport {
        id: "id".to_owned(),
        reporter: user("bob"),
        report,
        reported: None,
        unconfirmed: true,
        received: Timestamp::from_millis(2),
        done: true,
    };
    let shown = received_report(got.clone(), &named);
    let expected = ReceivedReport {
        report_id: "id".to_owned(),
        reporter: named(&user("bob")),
        reported: None,
        message: None,
        unconfirmed: true,
        reason: ReportReason::Hate,
        comment: None,
        sent_at_ms: 1,
        received_at_ms: 2,
        done: true,
    };
    assert_eq!(shown, expected);
    got.reported = Some(user("eve"));
    assert_eq!(received_report(got, &named).reported, Some(named(&user("eve"))));
}
