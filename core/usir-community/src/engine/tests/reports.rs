// SPDX-License-Identifier: AGPL-3.0-only

//! Reports of members and messages: they reach the owner and every admin,
//! again and again until one of them confirms, and nobody whom the phone is
//! not sure of; and what comes in counts only from a member's own phone.

use std::pin::pin;

use usir_types::archive::{ConversationKind, ConversationRecord, Doubt, Marks, MessageRecord, Unreadable};
use usir_types::crypto::{RecoveryPassphrase, RecoverySecret};
use usir_types::{ConversationId, MessageId, ReportReason};

use super::members::{listed, unanswered};
use super::*;
use crate::codes::{
    IDENTITY_CHANGED, IDENTITY_NO_RECORD, IDENTITY_NOT_SET_UP, IDENTITY_UNPROVEN, IDENTITY_UPDATING, IDENTITY_WARNING,
    REPORT_NO_RECIPIENT, TOO_MANY_REPORTS,
};
use crate::events::{REPORT, REPORT_ACK, Report, ReportedMessage};

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A community with the phones of the owner, of Ann, who is an admin, of
/// Bob, who reports, and of Eve, whom he reports for a message.
struct World {
    c: Community,
    owner: Member,
    ann: Member,
    bob: Member,
    eve: Member,
    /// Of Bob's phone.
    knobs: Knobs,
    /// Eve's message in the general channel.
    spam: EventId,
}

impl World {
    /// `mode`: `open` or `approval`.
    async fn new(mode: &str) -> Self {
        let c = Community::new(mode).await;
        let owner = c.owner_app().await;
        let ann = c.cross_signed_member("ann").await;
        let eve = c.cross_signed_member("eve").await;
        let client = c.server.logged_in_client("bob").await;
        let (bob, knobs) = c.flaky_admin(client, "bob").await;
        for member in [&ann, &eve, &bob] {
            c.lets_in(&owner, member).await;
        }
        let spam = send_text(&eve, c.room("general"), "加我赚钱").await;
        let world = Self {
            c,
            owner,
            ann,
            bob,
            eve,
            knobs,
            spam,
        };
        world.admins(&[&world.ann.id]).await;
        world
    }

    /// From now on these are the admins, and every phone knows.
    async fn admins(&self, admins: &[&UserId]) {
        let roles = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": admins }));
        self.c.service.send_state(&self.c.space, roles).await.unwrap();
        self.settle().await;
    }

    async fn settle(&self) {
        for member in [&self.owner, &self.ann, &self.bob, &self.eve] {
            member.settle().await;
        }
    }

    /// Eve's message.
    fn spam(&self) -> ReportTarget {
        self.message(&self.spam)
    }

    /// A message in the general channel.
    fn message(&self, event_id: &EventId) -> ReportTarget {
        ReportTarget::Message(ReportedMessage {
            channel_key: "general".to_owned(),
            event_id: event_id.clone(),
        })
    }

    /// Bob reports Eve's message.
    async fn report(&self) -> SentReport {
        self.reports(&self.spam()).await
    }

    async fn reports(&self, target: &ReportTarget) -> SentReport {
        let report = self.bob.engine.report(&self.c.space, target, ReportReason::Spam, None);
        report.await.unwrap()
    }

    /// The error with which Bob's report of `target` fails.
    async fn refused(&self, target: &ReportTarget) -> UsirError {
        let report = self.bob.engine.report(&self.c.space, target, ReportReason::Spam, None);
        report.await.unwrap_err()
    }

    /// The only report on Bob's list.
    fn sent(&self) -> SentReport {
        let [sent] = <[_; 1]>::try_from(self.bob.engine.sent_reports(&self.c.space)).unwrap();
        sent
    }

    /// The accounts that Bob's phone sent reports to since the last call.
    fn went_to(&self) -> Vec<UserId> {
        let sent = std::mem::take(&mut *self.knobs.to_device.lock().unwrap());
        let mut to: Vec<UserId> = sent
            .into_iter()
            .map(|(event_type, to)| {
                assert_eq!(event_type, REPORT);
                to
            })
            .collect();
        to.sort();
        to
    }

    /// The phone of `member` syncs and does what is due.
    async fn opens(&self, member: &Member) -> Vec<Update> {
        let mut updates = member.settle().await;
        updates.extend(member.engine.tick().await.unwrap());
        updates
    }

    /// What came in for `member`.
    fn inbox(&self, member: &Member) -> Vec<ReceivedReport> {
        member.engine.received_reports(&self.c.space)
    }

    /// Nobody is reachable for Bob's phone.
    fn offline(&self) {
        let accounts = [&self.owner.id, &self.ann.id].map(|user| (user.clone(), UsirError::network("no network")));
        self.knobs.unreachable.lock().unwrap().extend(accounts);
    }

    fn online(&self) {
        self.knobs.unreachable.lock().unwrap().clear();
    }

    /// The keys of the records of reports that `member`'s phone keeps.
    async fn records(&self, member: &Member) -> usize {
        member.archive.records(ARCHIVE_MODULE, "report/").await.unwrap().len()
    }

    /// `member` sends `content` to every phone of `to`, as an app of any
    /// make can.
    async fn sends(&self, member: &Member, to: &UserId, event_type: &str, content: Value) {
        let master_key = self.c.server.shown_identity(to).unwrap();
        let devices = member.client.devices(to).await.unwrap();
        let targets: Vec<DeviceTarget> = devices.iter().map(target_of).collect();
        let sent = member.client.send_to_device(event_type, &targets, &master_key, content);
        assert_eq!(sent.await.unwrap().failed, []);
    }

    /// A report by an app of any make.
    fn content(&self, id: u32, target: Value) -> Value {
        json!({
            "v": 1, "report_id": format!("0190aaaa-0000-7000-8000-{id:012}"),
            "community": { "server_name": SERVER, "space_id": self.c.space },
            "channel_key": "general", "target": target, "reason": "spam",
            "sent_ts": self.c.clock.now().as_millis(),
        })
    }

    /// Whether the phone of `member` got a confirmation since the last call.
    async fn confirmed(&self, member: &Member) -> bool {
        let items = member.client.sync_once(Duration::ZERO).await.unwrap();
        let is_ack = |item: &SyncItem| matches!(item, SyncItem::ToDevice(e) if e.event_type == REPORT_ACK);
        items.iter().any(is_ack)
    }
}

impl Community {
    /// `member` comes to be in the community and in its channels.
    pub(super) async fn lets_in(&self, owner: &Member, member: &Member) {
        if self.encrypted {
            member.engine.apply(self.here(), None).await.unwrap();
            owner.settle().await;
            let sent = owner.engine.approve(&self.space, &member.id, &()).await.unwrap();
            assert_eq!(sent.stopped, None);
        } else {
            member.engine.join(self.here()).await.unwrap();
            self.reconcile_join(&member.id);
        }
        member.settle().await;
        owner.settle().await;
    }
}

fn target_of(device: &DeviceInfo) -> DeviceTarget {
    DeviceTarget {
        user_id: device.user_id.clone(),
        device_id: device.device_id.clone(),
    }
}

/// How far a report is with each of those whom it is for.
fn deliveries(sent: &SentReport) -> Vec<(&str, &ReportDelivery)> {
    let to = sent.recipients.iter();
    to.map(|(user, delivery)| (user.localpart().unwrap(), delivery))
        .collect()
}

fn new_reports(updates: &[Update]) -> usize {
    updates
        .iter()
        .filter(|update| matches!(update, Update::Reports(_)))
        .count()
}

/// The acceptance criterion: the owner and every admin get it, and nobody
/// else; once one of them has confirmed it, it goes out no more.
#[tokio::test]
async fn a_report_reaches_the_owner_and_every_admin() {
    for mode in ["approval", "open"] {
        let w = World::new(mode).await;
        let (space, target) = (&w.c.space, w.spam());
        let to = w.bob.engine.report_recipients(space, &target).await.unwrap();
        assert_eq!(to, [user("owner"), user("ann")]);
        assert_eq!(w.went_to(), []);

        let comment = Some("  让大家转账  ");
        let sent = w.bob.engine.report(space, &target, ReportReason::Scam, comment);
        let sent = sent.await.unwrap();
        let ReportTarget::Message(message) = target else {
            unreachable!()
        };
        let report = Report {
            report_id: sent.report.report_id.clone(),
            community: w.c.here(),
            message: Some(message),
            user_id: Some(user("eve")),
            reason: ReportReason::Scam,
            comment: Some("让大家转账".to_owned()),
            sent: w.c.clock.now(),
        };
        assert_eq!(sent.report, report);
        assert_eq!(sent.state, SentReportState::Pending);
        let out = &ReportDelivery::Sent;
        assert_eq!(deliveries(&sent), [("owner", out), ("ann", out)]);
        assert_eq!(w.sent(), sent);
        assert_eq!(w.went_to(), [user("ann"), user("owner")]);

        for admin in [&w.owner, &w.ann] {
            // It shows once the phone knows whom it is from.
            admin.settle().await;
            assert_eq!(w.inbox(admin), []);
            assert_eq!(new_reports(&admin.engine.tick().await.unwrap()), 1);
            let got = ReceivedReport {
                id: format!("{}/{}", w.bob.id, report.report_id),
                reporter: w.bob.id.clone(),
                report: report.clone(),
                reported: Some(user("eve")),
                unconfirmed: false,
                received: w.c.clock.now(),
                done: false,
            };
            assert_eq!(w.inbox(admin), [got]);
        }
        w.opens(&w.eve).await;
        assert_eq!(w.inbox(&w.eve), []);

        assert_eq!(new_reports(&w.bob.settle().await), 2);
        let has = &ReportDelivery::Arrived;
        assert_eq!(deliveries(&w.sent()), [("owner", has), ("ann", has)]);
        assert_eq!(w.sent().state, SentReportState::Arrived);
        for _ in 0..8 {
            w.c.clock.advance(DAY);
            w.opens(&w.bob).await;
        }
        assert_eq!(w.went_to(), []);
        assert_eq!(w.sent().state, SentReportState::Arrived);
    }
}

/// Neither whoever is reported, not even the owner, nor the reporter.
#[tokio::test]
async fn whoever_is_reported_does_not_get_the_report() {
    let w = World::new("approval").await;
    let to = async |reporter: &Member, reported: &str| {
        let target = ReportTarget::Member(user(reported));
        let to = reporter.engine.report_recipients(&w.c.space, &target);
        to.await.unwrap()
    };
    assert_eq!(to(&w.bob, "eve").await, [user("owner"), user("ann")]);
    assert_eq!(to(&w.bob, "ann").await, [user("owner")]);
    assert_eq!(to(&w.bob, "owner").await, [user("ann")]);
    assert_eq!(to(&w.ann, "eve").await, [user("owner")]);
    assert_eq!(to(&w.owner, "eve").await, [user("ann")]);

    // There is nobody to report the only one to who would get it.
    w.admins(&[]).await;
    assert_eq!(to(&w.bob, "owner").await, []);
    let error = w.refused(&ReportTarget::Member(user("owner"))).await;
    assert_eq!(
        (error.kind, error.code.as_str()),
        (ErrorKind::Conflict, REPORT_NO_RECIPIENT)
    );
    assert_eq!(w.bob.engine.sent_reports(&w.c.space), []);
    assert_eq!(w.records(&w.bob).await, 0);
}

#[tokio::test]
async fn a_member_reports_others_and_what_is_there() {
    let w = World::new("approval").await;
    let invalid = |e: UsirError| assert_eq!(e.kind, ErrorKind::InvalidInput, "{e}");
    let mine = send_text(&w.bob, w.c.room("general"), "你好").await;
    invalid(w.refused(&w.message(&mine)).await);
    invalid(w.refused(&ReportTarget::Member(user("bob"))).await);
    let (space, spam) = (&w.c.space, w.spam());
    let report = |comment| w.bob.engine.report(space, &spam, ReportReason::Other, Some(comment));
    let long = "长".repeat(events::MAX_COMMENT);
    let longer = format!("{long}长");
    invalid(report(&longer).await.unwrap_err());

    let missing = |e: UsirError| assert_eq!(e.kind, ErrorKind::NotFound, "{e}");
    missing(w.refused(&w.message(&EventId::new("$nothing"))).await);
    for channel in ["talk", "nowhere"] {
        let elsewhere = ReportedMessage {
            channel_key: channel.to_owned(),
            event_id: w.spam.clone(),
        };
        missing(w.refused(&ReportTarget::Message(elsewhere)).await);
    }
    let topic = w.c.service.send_state(w.c.room("general"), topic("闲聊")).await;
    missing(w.refused(&w.message(&topic.unwrap())).await);
    assert_eq!(w.bob.engine.sent_reports(space), []);
    assert_eq!(w.went_to(), []);

    let sent = report(&long).await.unwrap();
    assert_eq!(sent.report.comment.as_ref(), Some(&long));
    assert_eq!(w.went_to(), [user("ann"), user("owner")]);
    assert_eq!(report(" \n").await.unwrap().report.comment, None);
    w.went_to();
    w.bob.engine.leave(space).await.unwrap();
    assert_eq!(w.refused(&spam).await.kind, ErrorKind::Forbidden);
    assert_eq!(w.went_to(), []);
}

/// The roles say who is an admin, and the members who of them is in.
#[tokio::test]
async fn admins_who_are_out_neither_get_nor_have_reports() {
    let w = World::new("open").await;
    let to = async || w.bob.engine.report_recipients(&w.c.space, &w.spam()).await.unwrap();
    // They may name the owner as well.
    w.admins(&[&w.ann.id, &w.owner.id, &user("usir-service")]).await;
    assert_eq!(to().await, [user("owner"), user("ann")]);
    // Bob's phone has not read yet whether Carl is in.
    w.admins(&[&w.ann.id, &user("carl")]).await;
    assert_eq!(to().await, [user("owner"), user("ann"), user("carl")]);
    w.admins(&[&w.ann.id]).await;
    w.report().await;
    w.opens(&w.ann).await;
    assert_eq!(w.inbox(&w.ann).len(), 1);

    w.ann.engine.leave(&w.c.space).await.unwrap();
    w.settle().await;
    assert_eq!(to().await, [user("owner")]);
    assert_eq!(w.inbox(&w.ann), []);
    // The app closes before it has let go of them.
    let ann = w.ann.restart(&w.c).await;
    ann.engine.begin().await.unwrap();
    assert_eq!(w.records(&ann).await, 1);
    ann.engine.tick().await.unwrap();
    assert_eq!(w.records(&ann).await, 0);
    let eve = json!({ "user_id": user("eve") });
    w.sends(&w.bob, &w.ann.id, REPORT, w.content(1, eve)).await;
    ann.settle().await;
    assert_eq!(w.records(&ann).await, 0);
}

/// The phone may have a message that the server has not any more, and goes by
/// what it noted about it. One from an old backup says nothing: anybody who had
/// the old key could have written that.
#[tokio::test]
async fn a_message_that_the_phone_kept_says_who_sent_it() {
    let w = World::new("approval").await;
    let conversation = ConversationId::of_channel(w.c.room("general"));
    let channel = ConversationRecord {
        id: conversation.clone(),
        kind: ConversationKind::Channel,
        room_id: Some(w.c.room("general").clone()),
        last_activity: w.c.clock.now(),
        data: Value::Null,
    };
    let kept = |event: &str, marks: Marks| {
        let mut message = MessageRecord {
            conversation: conversation.clone(),
            id: MessageId::new(format!("the ID of {event}")),
            sender: user("eve"),
            timestamp: w.c.clock.now(),
            event_id: Some(EventId::new(event)),
            content: json!({ "msgtype": "m.text", "body": "加我" }),
        };
        assert!(message.set_marks(&marks));
        message
    };
    let doubted = Marks {
        doubt: Some(Doubt::HandedOver),
        ..Marks::default()
    };
    let sealed = Marks {
        unreadable: Some(Unreadable::KeyMissing),
        ..Marks::default()
    };
    let mut old = kept("$old", Marks::default());
    assert!(old.mark_from_old_backup());
    let messages = [
        kept("$sure", Marks::default()),
        kept("$doubted", doubted),
        kept("$sealed", sealed),
        old,
    ];
    let messages = messages.map(Mutation::PutMessage);
    let records = [Mutation::PutConversation(channel)].into_iter().chain(messages);
    w.bob.archive.commit(records.collect()).await.unwrap();

    for (event, sender) in [("$sure", Some(user("eve"))), ("$doubted", None)] {
        let sent = w.reports(&w.message(&EventId::new(event))).await;
        assert_eq!(sent.report.user_id, sender, "{event}");
    }
    for event in ["$sealed", "$old"] {
        let error = w.refused(&w.message(&EventId::new(event))).await;
        assert_eq!(error.kind, ErrorKind::NotFound, "{event}");
    }
}

/// A message from before the community was encrypted looks like one that the
/// server made up.
#[tokio::test]
async fn a_message_from_before_the_encryption_accuses_nobody() {
    let w = World::new("open").await;
    w.c.service.send_state(&w.c.space, settings("approval")).await.unwrap();
    w.settle().await;
    let sent = w.report().await;
    assert_eq!(sent.report.user_id, None);
    assert_eq!(sent.recipients.len(), 2);
}

/// The archive has a report before anybody else does, on either side.
#[tokio::test]
async fn nothing_goes_out_that_the_archive_does_not_have() {
    let w = World::new("open").await;
    w.bob.archive.fail_next_commit();
    assert_eq!(w.refused(&w.spam()).await.kind, ErrorKind::Internal);
    assert_eq!(w.went_to(), []);
    assert_eq!(w.bob.engine.sent_reports(&w.c.space), []);

    w.report().await;
    w.owner.settle().await;
    w.owner.archive.fail_next_commit();
    assert_eq!(new_reports(&w.owner.engine.tick().await.unwrap()), 1);
    assert!(!w.confirmed(&w.bob).await);
    w.c.clock.advance(RETRY_AFTER);
    w.owner.engine.tick().await.unwrap();
    assert_eq!(w.inbox(&w.owner).len(), 1);
    assert!(w.confirmed(&w.bob).await);
}

/// What the archive did not take gets there with the next call that gives
/// updates: that the owner has the report, and that they have dealt with it.
#[tokio::test]
async fn what_the_archive_did_not_take_is_written_later() {
    let w = World::new("open").await;
    w.report().await;
    w.opens(&w.owner).await;
    let items = w.bob.client.sync_once(Duration::ZERO).await.unwrap();
    let is_ack = |item: &&SyncItem| matches!(item, SyncItem::ToDevice(e) if e.event_type == REPORT_ACK);
    let ack = items.iter().find(is_ack).unwrap();
    w.bob.archive.fail_next_commit();
    w.bob.engine.handle(ack).await.unwrap_err();
    // The app does so with everything that could not be stored.
    assert_eq!(new_reports(&w.bob.engine.handle(ack).await.unwrap()), 1);
    let bob = w.bob.restart(&w.c).await;
    bob.engine.begin().await.unwrap();
    let sent = bob.engine.sent_reports(&w.c.space);
    assert_eq!(sent[0].state, SentReportState::Arrived);

    let id = w.inbox(&w.owner)[0].id.clone();
    w.owner.archive.fail_next_commit();
    let done = w.owner.engine.set_report_done(&w.c.space, &id, true);
    done.await.unwrap_err();
    assert_eq!(w.owner.engine.next_deadline(), Some(w.c.clock.now()));
    assert_eq!(new_reports(&w.owner.engine.tick().await.unwrap()), 1);
    let owner = w.owner.restart(&w.c).await;
    owner.engine.begin().await.unwrap();
    assert!(w.inbox(&owner)[0].done);

    // Nothing is left to write about a community that the user deletes.
    bob.engine.leave(&w.c.space).await.unwrap();
    bob.archive.fail_next_commit();
    let dismissed = bob.engine.dismiss_report(&w.c.space, &sent[0].report.report_id);
    dismissed.await.unwrap_err();
    assert_eq!(bob.engine.next_deadline(), Some(w.c.clock.now()));
    let goes = bob.engine.forget_community(&w.c.space).await.unwrap();
    goes.with(Vec::new()).await.unwrap();
    assert_eq!(bob.engine.next_deadline(), None);
}

/// When the archive does not take what became of one report, the page still
/// hears of the others: here one in another community goes out at last as
/// the week of the first ends.
#[tokio::test]
async fn a_full_archive_hides_nothing_of_the_other_reports() {
    let w = World::new("open").await;
    let other = Community::on(w.c.server.clone(), w.c.clock.clone(), "open").await;
    for member in [&w.eve, &w.bob] {
        member.engine.join(other.here()).await.unwrap();
        other.reconcile_join(&member.id);
    }
    w.settle().await;
    let (engine, eve) = (&w.bob.engine, ReportTarget::Member(w.eve.id.clone()));
    w.report().await;
    w.c.clock.advance(DAY);
    w.offline();
    let second = engine.report(&other.space, &eve, ReportReason::Spam, None);
    assert_eq!(
        deliveries(&second.await.unwrap()),
        [("owner", &ReportDelivery::Waiting)]
    );
    w.online();
    w.c.clock.advance(DAY * 6);
    w.bob.archive.fail_next_commit();
    assert_eq!(engine.tick().await.unwrap_err().kind, ErrorKind::Internal);
    assert_eq!(w.sent().state, SentReportState::Unanswered);
    let news = engine.tick().await.unwrap();
    for space in [&w.c.space, &other.space] {
        assert!(news.contains(&Update::Reports(space.clone())), "{news:?}");
    }
}

// -- again and again ----------------------------------------------------------

/// While nobody confirms it, all of them get the report after an hour, after
/// six and then every day, for a week.
#[tokio::test]
async fn a_report_goes_out_again_until_a_week_is_over() {
    let w = World::new("open").await;
    let (start, engine) = (w.c.clock.now(), &w.bob.engine);
    w.report().await;
    assert_eq!(w.went_to().len(), 2);
    for hours in [1, 6, 24, 48, 72, 96, 120, 144] {
        let due = start + HOUR * hours;
        assert_eq!(engine.next_deadline(), Some(due), "{hours}");
        w.c.clock.set(due - Duration::from_millis(1));
        assert_eq!(engine.tick().await.unwrap(), []);
        assert_eq!(w.went_to(), [], "{hours}");
        w.c.clock.set(due);
        engine.tick().await.unwrap();
        assert_eq!(w.went_to(), [user("ann"), user("owner")], "{hours}");
        assert_eq!(w.sent().state, SentReportState::Pending);
    }
    let over = start + DAY * 7;
    assert_eq!(engine.next_deadline(), Some(over));
    w.c.clock.set(over);
    assert_eq!(new_reports(&engine.tick().await.unwrap()), 1);
    assert_eq!(w.went_to(), []);
    assert_eq!(w.sent().state, SentReportState::Unanswered);

    // Ann opens the app after all: it is one report, however many came.
    w.opens(&w.ann).await;
    assert_eq!(w.inbox(&w.ann).len(), 1);
    w.bob.settle().await;
    assert_eq!(w.sent().state, SentReportState::Arrived);

    let gone = start + DAY * 30;
    assert_eq!(engine.next_deadline(), Some(gone));
    w.c.clock.set(gone);
    assert_eq!(new_reports(&engine.tick().await.unwrap()), 1);
    assert_eq!(engine.sent_reports(&w.c.space), []);
    assert_eq!(w.records(&w.bob).await, 0);
    assert_eq!(engine.next_deadline(), None);
}

/// A week is over also for a report that never went out.
#[tokio::test]
async fn a_report_that_never_went_out_ends_as_well() {
    let w = World::new("open").await;
    let start = w.c.clock.now();
    w.offline();
    w.report().await;
    w.c.clock.advance(DAY * 7);
    w.online();
    assert_eq!(new_reports(&w.bob.engine.tick().await.unwrap()), 1);
    assert_eq!(w.sent().state, SentReportState::Unanswered);
    assert_eq!(w.went_to(), []);
    assert_eq!(w.bob.engine.next_deadline(), Some(start + DAY * 30));
}

#[tokio::test]
async fn what_a_phone_missed_goes_out_once() {
    let w = World::new("open").await;
    let start = w.c.clock.now();
    w.report().await;
    w.went_to();
    w.c.clock.advance(DAY * 3 + HOUR);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to().len(), 2);
    assert_eq!(w.bob.engine.next_deadline(), Some(start + DAY * 4));
}

impl World {
    /// `member` stores their identity on the server. Gives what opens it.
    async fn saves_identity(&self, member: &Member) -> RecoverySecret {
        let passphrase = RecoveryPassphrase::new("correct horse battery staple".to_owned());
        let secret = RecoverySecret::Passphrase(passphrase.unwrap());
        self.client_of(member).await.enable_recovery(&secret).await.unwrap();
        secret
    }

    /// `member` loses the phone, after they saved their identity.
    async fn loses_phone(&self, member: &Member) -> RecoverySecret {
        let secret = self.saves_identity(member).await;
        self.client_of(member).await.log_out().await.unwrap();
        secret
    }

    async fn client_of(&self, member: &Member) -> FakeMatrixClient {
        let client = self.c.server.client();
        client.restore_session(member.client.session().unwrap()).await.unwrap();
        client
    }

    /// Their new phone, with their identity and what the old one had saved.
    async fn new_phone(&self, member: &Member, secret: &RecoverySecret) -> Member {
        let client = self.c.server.logged_in_client(member.id.localpart().unwrap()).await;
        client.recover(secret).await.unwrap();
        let phone = Member::new(&self.c, client, member.archive.clone(), member.id.clone());
        phone.engine.begin().await.unwrap();
        phone.settle().await;
        phone
    }
}

/// The acceptance criterion: an admin who changes phones before they
/// confirmed the report gets it on the new one with the next round.
#[tokio::test]
async fn an_admin_who_changed_phones_gets_the_report_with_the_next_round() {
    let w = World::new("approval").await;
    w.report().await;
    assert_eq!(w.went_to().len(), 2);
    let secret = w.loses_phone(&w.ann).await;
    let ann = w.new_phone(&w.ann, &secret).await;
    w.opens(&ann).await;
    assert_eq!(w.inbox(&ann), []);

    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    w.opens(&ann).await;
    assert_eq!(w.inbox(&ann).len(), 1);
    w.bob.settle().await;
    let has = &ReportDelivery::Arrived;
    assert_eq!(deliveries(&w.sent()), [("owner", &ReportDelivery::Sent), ("ann", has)]);
}

/// Somebody without a phone gets it soon after they have one, and nobody is
/// asked whether they are sure of them.
#[tokio::test]
async fn an_admin_between_two_phones_gets_the_report_soon() {
    let w = World::new("approval").await;
    let secret = w.loses_phone(&w.ann).await;
    let (out, waits) = (&ReportDelivery::Sent, &ReportDelivery::Waiting);
    assert_eq!(deliveries(&w.report().await), [("owner", out), ("ann", waits)]);
    let ann = w.new_phone(&w.ann, &secret).await;
    w.c.clock.advance(RETRY_AFTER);
    w.opens(&w.bob).await;
    assert_eq!(deliveries(&w.sent()), [("owner", out), ("ann", out)]);
    w.opens(&ann).await;
    assert_eq!(w.inbox(&ann).len(), 1);
}

/// One confirmation ends the rounds. Whoever could not be reached still gets
/// the report, as soon as they can be.
#[tokio::test]
async fn everybody_gets_the_report_once_whoever_has_confirmed_it() {
    let w = World::new("approval").await;
    let start = w.c.clock.now();
    w.offline();
    w.knobs.unreachable.lock().unwrap().remove(&w.owner.id);
    let waits = &ReportDelivery::Waiting;
    assert_eq!(
        deliveries(&w.report().await),
        [("owner", &ReportDelivery::Sent), ("ann", waits)]
    );
    w.opens(&w.owner).await;
    w.bob.settle().await;
    let has = &ReportDelivery::Arrived;
    assert_eq!(w.sent().state, SentReportState::Arrived);
    assert_eq!(w.went_to(), [user("owner")]);

    for minutes in [1, 2, 4, 8, 16, 32, 60, 60] {
        let next = w.c.clock.now() + Duration::from_secs(60 * minutes);
        for now in [next - Duration::from_millis(1), next] {
            w.bob.engine.tick().await.unwrap();
            assert_eq!(w.bob.engine.next_deadline(), Some(next));
            w.c.clock.set(now);
        }
        w.bob.engine.tick().await.unwrap();
        assert_eq!(deliveries(&w.sent()), [("owner", has), ("ann", waits)]);
    }
    w.online();
    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("ann")]);
    assert_eq!(deliveries(&w.sent()), [("owner", has), ("ann", &ReportDelivery::Sent)]);
    assert_eq!(w.bob.engine.next_deadline(), Some(start + DAY * 7));
}

/// Without a network the report is there all the same, also after a restart.
#[tokio::test]
async fn a_report_goes_out_when_the_network_is_back() {
    let w = World::new("approval").await;
    w.offline();
    let sent = w.report().await;
    let waits = &ReportDelivery::Waiting;
    assert_eq!(deliveries(&sent), [("owner", waits), ("ann", waits)]);
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.engine.sent_reports(&w.c.space), [sent]);
    assert!(bob.engine.next_deadline().unwrap() <= w.c.clock.now());

    w.online();
    assert_eq!(new_reports(&bob.engine.tick().await.unwrap()), 1);
    assert_eq!(w.went_to().len(), 2);
    let sent = bob.engine.sent_reports(&w.c.space);
    assert_eq!(
        deliveries(&sent[0]),
        [("owner", &ReportDelivery::Sent), ("ann", &ReportDelivery::Sent)]
    );
    // Nothing is left to do until the next round.
    assert_eq!(bob.engine.next_deadline(), Some(w.c.clock.now() + HOUR));
    assert_eq!(new_reports(&bob.engine.tick().await.unwrap()), 0);
}

/// A report is for those who run the community when it goes out. Who was an
/// admin and got it can still confirm it; who did not is off the list.
#[tokio::test]
async fn a_report_is_for_those_who_run_the_community_then() {
    let w = World::new("open").await;
    let start = w.c.clock.now();
    let carl = w.c.cross_signed_member("carl").await;
    w.c.lets_in(&w.owner, &carl).await;
    w.offline();
    w.knobs.unreachable.lock().unwrap().remove(&w.owner.id);
    w.report().await;
    w.online();
    let out = &ReportDelivery::Sent;
    assert_eq!(
        deliveries(&w.sent()),
        [("owner", out), ("ann", &ReportDelivery::Waiting)]
    );

    w.admins(&[&carl.id]).await;
    assert_eq!(deliveries(&w.sent()), [("owner", out)]);
    w.went_to();
    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("carl"), user("owner")]);
    assert_eq!(deliveries(&w.sent()), [("owner", out), ("carl", out)]);
    assert_eq!(w.bob.engine.next_deadline(), Some(start + HOUR * 6));

    w.admins(&[]).await;
    w.c.clock.advance(HOUR * 5);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("owner")]);
    assert_eq!(deliveries(&w.sent()), [("owner", out), ("carl", out)]);
}

/// A phone that changed since the last look does not get it, and one that
/// does is enough.
#[tokio::test]
async fn one_phone_of_an_admin_is_enough() {
    let w = World::new("open").await;
    let secret = w.saves_identity(&w.ann).await;
    let tablet = w.new_phone(&w.ann, &secret).await;
    let [phone, tablet] = [&w.ann, &tablet].map(|member| w.phone_of(member).device_id);
    let unreachable = |device| w.knobs.unreachable_devices.lock().unwrap().insert(device);
    let (out, waits) = (&ReportDelivery::Sent, &ReportDelivery::Waiting);
    unreachable(phone);
    assert_eq!(deliveries(&w.report().await), [("owner", out), ("ann", out)]);
    unreachable(tablet);
    assert_eq!(deliveries(&w.report().await), [("owner", out), ("ann", waits)]);
}

/// The engine may be called again while it is sending.
#[tokio::test]
async fn two_calls_at_once_send_and_confirm_a_report_once() {
    let w = World::new("open").await;
    w.offline();
    w.report().await;
    w.online();
    w.c.clock.advance(RETRY_AFTER);
    let engine = &w.bob.engine;
    let (one, other) = futures::join!(engine.tick(), engine.tick());
    assert_eq!(new_reports(&one.unwrap()) + new_reports(&other.unwrap()), 1);
    assert_eq!(w.went_to().len(), 2);

    let knobs = Knobs::default();
    let owner = w.owner.restart_flaky(&w.c, &knobs).await;
    owner.engine.begin().await.unwrap();
    owner.settle().await;
    let (one, other) = futures::join!(owner.engine.tick(), owner.engine.tick());
    assert_eq!(new_reports(&one.unwrap()) + new_reports(&other.unwrap()), 1);
    let confirmed = std::mem::take(&mut *knobs.to_device.lock().unwrap());
    assert_eq!(confirmed, [(REPORT_ACK.to_owned(), w.bob.id.clone())]);
}

/// A confirmation of an earlier copy comes in while the next one goes out.
#[tokio::test]
async fn a_confirmation_counts_while_the_next_copy_goes_out() {
    let w = World::new("open").await;
    w.report().await;
    w.opens(&w.ann).await;
    w.c.clock.advance(HOUR);
    let (ticked, _) = futures::join!(w.bob.engine.tick(), w.bob.settle());
    ticked.unwrap();
    assert_eq!(w.went_to().len(), 4);
    let (out, has) = (&ReportDelivery::Sent, &ReportDelivery::Arrived);
    assert_eq!(deliveries(&w.sent()), [("owner", out), ("ann", has)]);
}

/// The login ends while the reports go out: what went out before is noted.
#[tokio::test]
async fn the_end_of_the_login_takes_nothing_back() {
    let w = World::new("open").await;
    let start = w.c.clock.now();
    w.report().await;
    w.c.clock.advance(HOUR);
    let over = UsirError::new(ErrorKind::Unauthorized, "M_UNKNOWN_TOKEN", "the login is over");
    let unreachable = [(w.ann.id.clone(), over)];
    w.knobs.unreachable.lock().unwrap().extend(unreachable);
    assert!(w.bob.engine.tick().await.unwrap_err().is_login_over());
    let bob = w.bob.restart(&w.c).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.engine.next_deadline(), Some(start + HOUR * 6));
}

/// Whoever reports and leaves is still heard, for the week in which their
/// phone sees to it.
#[tokio::test]
async fn a_report_goes_on_after_its_reporter_left() {
    let w = World::new("approval").await;
    w.offline();
    w.report().await;
    w.bob.engine.leave(&w.c.space).await.unwrap();
    w.bob.settle().await;
    w.online();
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    w.opens(&bob).await;
    assert_eq!(w.went_to().len(), 2);
    w.opens(&w.owner).await;
    assert_eq!(w.inbox(&w.owner).len(), 1);
    bob.settle().await;
    let sent = bob.engine.sent_reports(&w.c.space);
    assert_eq!(sent[0].state, SentReportState::Arrived);
}

#[tokio::test]
async fn twenty_reports_a_day_go_out() {
    let w = World::new("open").await;
    let (space, minute) = (&w.c.space, Duration::from_secs(60));
    for _ in 0..REPORTS_PER_DAY {
        w.c.clock.advance(minute);
        w.report().await;
    }
    let wait = async |wait: Duration| {
        let error = w.refused(&w.spam()).await;
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::RateLimited, TOO_MANY_REPORTS)
        );
        assert_eq!(error.retry_after_ms, Some(wait.as_millis() as u64));
    };
    wait(DAY - minute * 19).await;
    let other = Community::on(w.c.server.clone(), w.c.clock.clone(), "open").await;
    w.bob.engine.join(other.here()).await.unwrap();
    w.bob.settle().await;
    let target = ReportTarget::Member(user("eve"));
    let elsewhere = w.bob.engine.report(&other.space, &target, ReportReason::Hate, None);
    let elsewhere = elsewhere.await.unwrap();
    assert_eq!(w.bob.engine.sent_reports(&other.space), [elsewhere]);
    // Those that the user took off the list count as well.
    let sent = w.bob.engine.sent_reports(space);
    assert_eq!(sent.len(), REPORTS_PER_DAY);
    assert!(sent.is_sorted_by(|a, b| a.report.sent > b.report.sent));
    for sent in &sent {
        w.bob
            .engine
            .dismiss_report(space, &sent.report.report_id)
            .await
            .unwrap();
    }
    assert_eq!(w.bob.engine.sent_reports(space), []);
    let last = Duration::from_millis(1);
    w.c.clock.advance(DAY - minute * 19 - last);
    wait(last).await;
    w.c.clock.advance(last);
    w.report().await;
    wait(minute).await;
}

#[tokio::test]
async fn a_report_taken_off_the_list_goes_out_no_more() {
    let w = World::new("open").await;
    let (space, start) = (&w.c.space, w.c.clock.now());
    let sent = w.report().await.report.report_id;
    w.went_to();
    w.offline();
    let waits = w.report().await.report.report_id;
    w.online();
    for id in [&sent, &waits, "0190aaaa-0000-7000-8000-000000000001"] {
        w.bob.engine.dismiss_report(space, id).await.unwrap();
    }
    assert_eq!(w.bob.engine.sent_reports(space), []);
    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), []);

    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.engine.sent_reports(space), []);
    // It counts towards the limit until the day is over.
    assert_eq!(bob.engine.next_deadline(), Some(start + DAY));
    w.c.clock.advance(DAY);
    bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), []);
    assert_eq!(w.records(&bob).await, 0);
    assert_eq!(bob.engine.next_deadline(), None);
}

// -- who they are -------------------------------------------------------------

/// An admin whom Bob chats with uses other keys now: the report does not go
/// to them until he says that they are theirs, and the others get it.
#[tokio::test]
async fn an_admin_with_other_keys_gets_the_report_once_the_user_is_sure() {
    let w = World::new("approval").await;
    super::identity::chats_with(&w.bob, &w.ann.id).await;
    let new_phone = w.c.server.replace_identity(&w.ann.id).unwrap();
    let sent = w.report().await;
    let held_back = |sent: &SentReport| match deliveries(sent)[..] {
        [
            ("owner", ReportDelivery::Sent),
            ("ann", ReportDelivery::HeldBack(error)),
        ] => error.code.clone(),
        ref other => panic!("{other:?}"),
    };
    assert_eq!(held_back(&sent), IDENTITY_CHANGED);
    assert_eq!(w.went_to(), [user("owner")]);
    // Asking again would not change that before the next round.
    let round = w.c.clock.now() + HOUR;
    assert_eq!(w.bob.engine.next_deadline(), Some(round));
    w.c.clock.set(round);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(held_back(&w.sent()), IDENTITY_CHANGED);
    assert_eq!(w.went_to(), [user("owner")]);

    w.bob.engine.confirm_identity(&w.ann.id).await.unwrap();
    assert_eq!(w.bob.engine.next_deadline(), Some(round));
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("ann")]);
    let out = &ReportDelivery::Sent;
    assert_eq!(deliveries(&w.sent()), [("owner", out), ("ann", out)]);
    let items = new_phone.sync_once(Duration::ZERO).await.unwrap();
    let is_report = |item: &SyncItem| matches!(item, SyncItem::ToDevice(e) if e.event_type == REPORT);
    assert_eq!(items.iter().filter(|item| is_report(item)).count(), 1);
}

/// After a restart the phone asks again: whom it held the report back from
/// it only knows as long as the app runs.
#[tokio::test]
async fn a_report_held_back_can_be_confirmed_after_a_restart() {
    let w = World::new("approval").await;
    super::identity::chats_with(&w.bob, &w.ann.id).await;
    w.c.server.replace_identity(&w.ann.id).unwrap();
    w.report().await;
    w.went_to();
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    let error = bob.engine.confirm_identity(&w.ann.id).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotFound);
    bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), []);
    bob.engine.confirm_identity(&w.ann.id).await.unwrap();
    bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("ann")]);
}

/// The server puts itself in the place of an admin who got the report: it
/// does not go to those keys with the next round, whatever else registered
/// them since.
#[tokio::test]
async fn the_next_round_does_not_go_to_other_keys() {
    let w = World::new("open").await;
    w.report().await;
    assert_eq!(w.went_to().len(), 2);
    w.c.server.replace_identity(&w.ann.id).unwrap();
    let new_key = w.c.server.shown_identity(&w.ann.id).unwrap();
    w.bob.contacts.say(&w.ann.id, Registered::Key(new_key));
    for later in [HOUR, HOUR * 5] {
        w.c.clock.advance(later);
        w.bob.engine.tick().await.unwrap();
        assert_eq!(w.went_to(), [user("owner")]);
        let ReportDelivery::HeldBack(error) = &w.sent().recipients[1].1 else {
            panic!("it is held back from Ann");
        };
        assert_eq!(error.code, IDENTITY_CHANGED);
    }
    // The same goes for the next report.
    let sent = w.report().await;
    assert!(matches!(deliveries(&sent)[1], ("ann", ReportDelivery::HeldBack(_))));
    assert_eq!(w.went_to(), [user("owner")]);

    // The phone that had it can still say so.
    w.opens(&w.ann).await;
    w.bob.settle().await;
    let first = w.bob.engine.sent_reports(&w.c.space).pop().unwrap();
    assert_eq!(first.state, SentReportState::Pending, "its keys are not Ann's any more");
    // Both go out to her new one once Bob is sure of it.
    w.bob.engine.confirm_identity(&w.ann.id).await.unwrap();
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("ann"), user("ann")]);
}

/// Without an identity nobody can tell an admin's phone from one that the
/// server made up.
#[tokio::test]
async fn an_admin_without_an_identity_gets_the_report_once_they_have_one() {
    let w = World::new("open").await;
    let carl = w.c.member("carl").await;
    w.c.lets_in(&w.owner, &carl).await;
    w.admins(&[&carl.id]).await;
    let sent = w.report().await;
    let ("carl", ReportDelivery::HeldBack(error)) = deliveries(&sent)[1] else {
        panic!("{:?}", sent.recipients);
    };
    assert_eq!(error.code, IDENTITY_NOT_SET_UP);
    w.opens(&w.owner).await;
    w.bob.settle().await;
    assert_eq!(w.sent().state, SentReportState::Arrived);

    let phone = w.c.server.client();
    phone.restore_session(carl.client.session().unwrap()).await.unwrap();
    phone.bootstrap_cross_signing().await.unwrap();
    assert_eq!(w.bob.engine.next_deadline(), Some(w.c.clock.now() + HOUR));
    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(deliveries(&w.sent())[1], ("carl", &ReportDelivery::Sent));
}

/// Every doubt about who somebody is holds the report back from them and
/// shows. Only an identity that is just being renewed is looked at again
/// soon.
#[tokio::test]
async fn every_doubt_holds_the_report_back() {
    let w = World::new("open").await;
    let kim = w.c.key_identity(1).await;
    w.c.lets_in(&w.owner, &kim).await;
    w.admins(&[&w.ann.id, &kim.id]).await;
    // Ann's chat with Bob has lost who she is; Kim's server does not show
    // her declaration.
    w.bob.contacts.say(&w.ann.id, Registered::Lost);
    let declared = w.c.identities.declaration(&kim.id);
    w.c.identities.set_declaration(&kim.id, None);
    let doubts = |sent: &SentReport| -> Vec<(UserId, String)> {
        let to = sent.recipients.iter();
        to.filter_map(|(user, delivery)| match delivery {
            ReportDelivery::HeldBack(error) => Some((user.clone(), error.code.clone())),
            _ => None,
        })
        .collect()
    };
    let held_back = |kims: &str| {
        let mut all = vec![
            (w.ann.id.clone(), IDENTITY_NO_RECORD.to_owned()),
            (kim.id.clone(), kims.to_owned()),
        ];
        all.sort();
        all
    };
    let start = w.c.clock.now();
    assert_eq!(doubts(&w.report().await), held_back(IDENTITY_UNPROVEN));
    assert_eq!(w.bob.engine.next_deadline(), Some(start + HOUR));

    // Another master key than she declared: she may be renewing it.
    w.c.identities.set_declaration(&kim.id, declared);
    w.c.server.replace_identity(&kim.id).unwrap();
    w.c.clock.set(start + HOUR);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(doubts(&w.sent()), held_back(IDENTITY_UPDATING));
    let soon = start + HOUR + RETRY_AFTER;
    assert_eq!(w.bob.engine.next_deadline(), Some(soon));
    w.c.clock.set(soon);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(doubts(&w.sent()), held_back(IDENTITY_WARNING));
    assert_eq!(w.bob.engine.next_deadline(), Some(start + HOUR * 6));
    let to_owner = vec![w.owner.id.clone(); 2];
    assert_eq!(w.went_to(), to_owner);
}

/// Kim got the report before her server stopped showing who she is: her
/// confirmation still counts, and she gets it no more.
#[tokio::test]
async fn a_confirmation_ends_a_doubt() {
    let w = World::new("open").await;
    let kim = w.c.key_identity(1).await;
    w.c.lets_in(&w.owner, &kim).await;
    w.admins(&[&kim.id]).await;
    w.report().await;
    assert_eq!(w.went_to().len(), 2);
    let declared = w.c.identities.declaration(&kim.id);
    w.c.identities.set_declaration(&kim.id, None);
    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    assert!(matches!(w.sent().recipients[1].1, ReportDelivery::HeldBack(_)));
    assert_eq!(w.went_to(), [user("owner")]);

    w.opens(&kim).await;
    w.bob.settle().await;
    assert_eq!(w.sent().recipients[1], (kim.id.clone(), ReportDelivery::Arrived));
    w.c.identities.set_declaration(&kim.id, declared);
    w.c.clock.advance(DAY);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), []);
}

/// The user says that these are Ann's keys while the phone still looks into
/// who she is: it looks again at once.
#[tokio::test]
async fn a_doubt_confirmed_during_the_check_does_not_last() {
    let w = World::new("open").await;
    w.report().await;
    w.c.server.replace_identity(&w.ann.id).unwrap();
    w.c.clock.advance(HOUR);
    w.bob.engine.tick().await.unwrap();
    assert!(matches!(deliveries(&w.sent())[1], ("ann", ReportDelivery::HeldBack(_))));
    w.c.clock.advance(HOUR * 5);
    w.bob.contacts.stuck.store(true, Ordering::SeqCst);
    let confirms = async {
        w.bob.engine.confirm_identity(&w.ann.id).await.unwrap();
        w.bob.contacts.stuck.store(false, Ordering::SeqCst);
    };
    let (ticked, ()) = futures::join!(w.bob.engine.tick(), confirms);
    ticked.unwrap();
    assert!(w.bob.engine.next_deadline().unwrap() <= w.c.clock.now());
    w.bob.engine.tick().await.unwrap();
    assert_eq!(deliveries(&w.sent())[1], ("ann", &ReportDelivery::Sent));
}

/// A confirmation counts from a phone of somebody who got the report.
#[tokio::test]
async fn only_those_who_got_the_report_confirm_it() {
    let w = World::new("approval").await;
    w.offline();
    let id = w.report().await.report.report_id;
    w.online();
    let ack = events::report_ack_content(&id);
    let still_waits = async || {
        assert_eq!(new_reports(&w.bob.settle().await), 0);
        assert_eq!(w.sent().state, SentReportState::Pending);
    };
    let [anns, bobs] = [&w.ann, &w.bob].map(|member| w.phone_of(member));
    for goes_out in [true, false] {
        // Eve knows the number from one of the admins.
        w.sends(&w.eve, &w.bob.id, REPORT_ACK, ack.clone()).await;
        still_waits().await;
        // The server makes up a phone of Ann's.
        w.c.server
            .forge_to_device(&anns, &bobs, REPORT_ACK, ack.clone())
            .unwrap();
        still_waits().await;
        if goes_out {
            w.c.clock.advance(RETRY_AFTER);
            w.bob.engine.tick().await.unwrap();
            assert_eq!(w.went_to().len(), 2);
        }
    }
    // Or a whole identity.
    let impostor = w.c.server.replace_identity(&w.ann.id).unwrap();
    let bob = w.c.server.shown_identity(&w.bob.id).unwrap();
    impostor
        .send_to_device(REPORT_ACK, &[bobs], &bob, ack.clone())
        .await
        .unwrap();
    still_waits().await;
    // The owner confirms another report.
    let other = events::report_ack_content("0190aaaa-0000-7000-8000-000000000001");
    w.sends(&w.owner, &w.bob.id, REPORT_ACK, other).await;
    still_waits().await;

    w.sends(&w.owner, &w.bob.id, REPORT_ACK, ack.clone()).await;
    assert_eq!(w.bob.settle().await, [Update::Reports(w.c.space.clone())]);
    assert_eq!(w.sent().state, SentReportState::Arrived);
    // Once more says nothing new.
    w.sends(&w.owner, &w.bob.id, REPORT_ACK, ack).await;
    assert_eq!(w.bob.settle().await, []);
    let bob = w.bob.restart(&w.c).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.engine.sent_reports(&w.c.space), [w.sent()]);
}

// -- what comes in ------------------------------------------------------------

/// A report that comes to the owner's phone, and whether that confirms it.
struct Came {
    list: Vec<ReceivedReport>,
    confirmed: bool,
}

impl World {
    fn phone_of(&self, member: &Member) -> DeviceTarget {
        let session = member.client.session().unwrap();
        DeviceTarget {
            user_id: session.user_id,
            device_id: session.device_id,
        }
    }

    /// `from` sends a report of `target` by an app of any make to the owner,
    /// whose phone looks at it.
    async fn comes(&self, from: &Member, id: u32, target: Value) -> Came {
        self.sends(from, &self.owner.id, REPORT, self.content(id, target)).await;
        self.opens(&self.owner).await;
        Came {
            list: self.inbox(&self.owner),
            confirmed: self.confirmed(from).await,
        }
    }

    async fn is_dropped(&self, from: &Member, target: Value) {
        let people = async || {
            let records = self.owner.archive.records(ARCHIVE_MODULE, "person/");
            records.await.unwrap()
        };
        let before = (self.inbox(&self.owner), people().await);
        let came = self.comes(from, 99, target).await;
        assert!(!came.confirmed);
        assert_eq!(self.records(&self.owner).await, before.0.len());
        assert_eq!((came.list, people().await), before);
    }
}

/// The owner's phone looks for the message itself.
#[tokio::test]
async fn the_sender_of_a_reported_message_is_who_sent_it() {
    let w = World::new("approval").await;
    w.bob.settle().await;
    w.is_dropped(&w.bob, json!({ "event_id": w.spam, "user_id": user("ann") }))
        .await;

    let came = w.comes(&w.bob, 1, json!({ "event_id": w.spam })).await;
    assert!(came.confirmed);
    let [got] = &came.list[..] else {
        panic!("{:?}", came.list);
    };
    assert_eq!((got.reported.as_ref(), got.unconfirmed), (Some(&user("eve")), false));
    assert_eq!(got.report.user_id, None);
}

/// A message that neither the phone nor the server has: the report comes in
/// as the word of whoever reports.
#[tokio::test]
async fn a_message_that_is_gone_is_the_reporters_word() {
    let w = World::new("approval").await;
    let came = w
        .comes(&w.bob, 1, json!({ "event_id": "$gone", "user_id": user("eve") }))
        .await;
    assert!(came.confirmed);
    assert_eq!(
        (came.list[0].reported.as_ref(), came.list[0].unconfirmed),
        (Some(&user("eve")), true)
    );

    let came = w.comes(&w.bob, 2, json!({ "event_id": "$gone too" })).await;
    let named: Vec<_> = came
        .list
        .iter()
        .map(|got| (got.reported.as_ref(), got.unconfirmed))
        .collect();
    assert!(named.contains(&(None, true)), "{named:?}");

    // Nor does it have a channel of that name.
    let mut content = w.content(3, json!({ "event_id": w.spam, "user_id": user("eve") }));
    content["channel_key"] = json!("removed");
    w.sends(&w.bob, &w.owner.id, REPORT, content).await;
    w.opens(&w.owner).await;
    let list = w.inbox(&w.owner);
    assert_eq!((list.len(), list.iter().filter(|got| got.unconfirmed).count()), (3, 3));

    // The owner cannot read it, whatever it says.
    w.c.server.withhold_room_keys(w.c.room("general"), &w.owner.id).unwrap();
    let unreadable = send_text(&w.eve, w.c.room("general"), "加我").await;
    let came = w
        .comes(&w.bob, 4, json!({ "event_id": unreadable, "user_id": user("eve") }))
        .await;
    assert_eq!(came.list.iter().filter(|got| got.unconfirmed).count(), 4);
}

/// The server puts a message into Eve's mouth: a report of it accuses
/// nobody, on either side.
#[tokio::test]
async fn a_message_that_nobody_vouches_for_accuses_nobody() {
    let w = World::new("approval").await;
    let eves = w.phone_of(&w.eve);
    let text = json!({ "msgtype": "m.text", "body": "加我" });
    let forged =
        w.c.server
            .forge_message(w.c.room("general"), &eves, "m.room.message", text);
    let forged = forged.unwrap();
    let sent = w.reports(&w.message(&forged)).await;
    assert_eq!(sent.report.user_id, None);
    assert_eq!(sent.recipients.len(), 2);
    w.opens(&w.owner).await;
    // Another app may name her.
    let came = w
        .comes(&w.bob, 1, json!({ "event_id": forged, "user_id": user("eve") }))
        .await;
    let named: Vec<_> = came
        .list
        .iter()
        .map(|got| (got.reported.as_ref(), got.unconfirmed))
        .collect();
    assert_eq!(named, [(None, false), (None, false)]);
}

/// Members report, and those who left until a week later.
#[tokio::test]
async fn only_members_report() {
    let w = World::new("approval").await;
    let eve = json!({ "user_id": user("eve") });
    let carl = w.c.cross_signed_member("carl").await;
    for stranger in [&carl, &w.owner] {
        let content = w.content(1, eve.clone());
        w.sends(stranger, &w.owner.id, REPORT, content).await;
        w.owner.settle().await;
        assert_eq!(w.records(&w.owner).await, 0);
    }
    w.is_dropped(&carl, eve.clone()).await;
    carl.engine.apply(w.c.here(), None).await.unwrap();
    w.is_dropped(&carl, eve.clone()).await;
    w.owner.engine.reject(&w.c.space, &carl.id, None).await.unwrap();
    w.is_dropped(&carl, eve.clone()).await;
    w.owner.engine.invite(&w.c.space, &carl.id, &()).await.unwrap();
    w.is_dropped(&carl, eve.clone()).await;
    carl.settle().await;
    carl.engine.leave(&w.c.space).await.unwrap();
    w.is_dropped(&carl, eve.clone()).await;
    // Nor does the account of the server that runs the community.
    w.c.service.bootstrap_cross_signing().await.unwrap();
    let service = Member::new(
        &w.c,
        w.c.service.clone(),
        Arc::new(MemoryArchive::new()),
        user("usir-service"),
    );
    w.is_dropped(&service, eve.clone()).await;

    w.bob.engine.leave(&w.c.space).await.unwrap();
    w.owner.engine.ban(&w.c.space, &w.eve.id, None).await.unwrap();
    w.c.clock.advance(DAY * 7 - RETRY_AFTER);
    let ann = json!({ "user_id": user("ann") });
    assert_eq!(w.comes(&w.eve, 1, ann.clone()).await.list.len(), 1);
    // What counts is when it came in, not when the phone can check it.
    w.owner.contacts.broken.store(true, Ordering::SeqCst);
    assert_eq!(w.comes(&w.bob, 1, eve.clone()).await.list.len(), 1);
    w.owner.contacts.broken.store(false, Ordering::SeqCst);
    w.c.clock.advance(RETRY_AFTER);
    w.owner.engine.tick().await.unwrap();
    assert_eq!(w.inbox(&w.owner).len(), 2);
    assert!(w.confirmed(&w.bob).await);
    w.is_dropped(&w.bob, eve).await;
    w.is_dropped(&w.eve, ann).await;
}

/// A phone that does not have all members yet asks for the one who reports,
/// and nothing waits for long when no answer comes.
#[tokio::test]
async fn a_member_whom_the_phone_does_not_have_yet_reports() {
    let w = World::new("open").await;
    let carl = w.c.cross_signed_member("carl").await;
    let knobs = Knobs::default();
    let owner = w.owner.restart_flaky(&w.c, &knobs).await;
    unanswered(&knobs, true);
    with_time(&w.c.clock, owner.engine.begin()).await.unwrap();
    assert_eq!(listed(&owner, &w.c), 2, "those who run the community");

    // How long the owner's phone takes for a report of each, and how many it
    // keeps then.
    let arrive = async |id: u32| {
        for reporter in [&w.bob, &carl] {
            let report = w.content(id, json!({ "user_id": user("eve") }));
            w.sends(reporter, &owner.id, REPORT, report).await;
        }
        let before = w.c.clock.now();
        with_time(&w.c.clock, owner.settle()).await;
        let took = w.c.clock.now().saturating_duration_since(before);
        (took, w.records(&owner).await)
    };
    let none = Duration::ZERO;
    knobs.member_unanswered.store(true, Ordering::SeqCst);
    assert_eq!(arrive(1).await, (MEMBERS_WITHIN * 2, 2));
    knobs.member_unanswered.store(false, Ordering::SeqCst);
    knobs.unreadable.lock().unwrap().insert("m.room.member");
    assert_eq!(arrive(2).await, (none, 4));

    // The tick checks what it has. Carl is not a member, and an invitation
    // does not make him one: those from then on are not even kept.
    knobs.unreadable.lock().unwrap().clear();
    w.c.owner.invite(&w.c.space, &carl.id).await.unwrap();
    owner.engine.tick().await.unwrap();
    let reporters = || w.inbox(&owner).into_iter().map(|report| report.reporter);
    assert_eq!(reporters().collect::<Vec<_>>(), [w.bob.id.clone(), w.bob.id.clone()]);
    assert_eq!(w.records(&owner).await, 2);
    assert_eq!(arrive(3).await, (none, 3));
    assert!(w.confirmed(&w.bob).await);
    assert!(!w.confirmed(&carl).await);
}

/// The device that brings a report is one of the reporter's own.
#[tokio::test]
async fn a_report_from_somebody_elses_phone_is_dropped() {
    let w = World::new("approval").await;
    let eve = json!({ "user_id": user("eve") });
    let [bobs, owners] = [&w.bob, &w.owner].map(|member| w.phone_of(member));
    w.c.server
        .forge_to_device(&bobs, &owners, REPORT, w.content(1, eve.clone()))
        .unwrap();
    w.owner.settle().await;
    assert_eq!(w.records(&w.owner).await, 1);
    assert_eq!(new_reports(&w.owner.engine.tick().await.unwrap()), 0);
    assert_eq!(w.records(&w.owner).await, 0);
    // One that the server lets log in as Bob, which his identity did not
    // sign.
    let unsigned = Member::new(
        &w.c,
        w.c.server.logged_in_client("bob").await,
        Arc::new(MemoryArchive::new()),
        user("bob"),
    );
    w.is_dropped(&unsigned, eve.clone()).await;

    // An identity that the server put in the place of Bob's.
    super::identity::chats_with(&w.owner, &w.bob.id).await;
    let impostor = w.c.server.replace_identity(&w.bob.id).unwrap();
    let owner = w.c.server.shown_identity(&w.owner.id).unwrap();
    let content = w.content(2, eve);
    let sent = impostor
        .send_to_device(REPORT, &[owners], &owner, content)
        .await
        .unwrap();
    assert_eq!(sent.failed, []);
    w.opens(&w.owner).await;
    assert_eq!(w.inbox(&w.owner), []);
    assert_eq!(w.records(&w.owner).await, 0);
    // Nobody asks the owner whether they are sure of a reporter.
    let error = w.owner.engine.confirm_identity(&w.bob.id).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotFound);
}

/// Who runs the community has the reports, for as long as they do.
#[tokio::test]
async fn the_reports_are_for_whoever_runs_the_community() {
    let w = World::new("approval").await;
    let about = |who: &str| json!({ "user_id": user(who) });
    // One of our apps would not send either of these.
    for (to, who) in [(&w.eve, "ann"), (&w.ann, "ann")] {
        w.sends(&w.bob, &to.id, REPORT, w.content(1, about(who))).await;
        to.settle().await;
        assert_eq!(w.records(to).await, 0);
        w.opens(to).await;
        assert_eq!(w.inbox(to), []);
    }
    // Nor is this the community.
    let mut elsewhere = w.content(1, about("eve"));
    elsewhere["community"]["server_name"] = json!("hs2.usir.test");
    w.sends(&w.bob, &w.ann.id, REPORT, elsewhere).await;
    w.opens(&w.ann).await;
    assert_eq!(w.records(&w.ann).await, 0);
    w.report().await;
    w.opens(&w.ann).await;
    assert_eq!(w.inbox(&w.ann).len(), 1);

    let roles = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [] }));
    w.c.service.send_state(&w.c.space, roles).await.unwrap();
    w.ann.settle().await;
    assert_eq!(w.inbox(&w.ann), []);
    assert!(w.ann.engine.next_deadline().unwrap() <= w.c.clock.now());
    assert_eq!(new_reports(&w.ann.engine.tick().await.unwrap()), 1);
    assert_eq!(w.records(&w.ann).await, 0);
    w.admins(&[&w.ann.id]).await;
    assert_eq!(w.inbox(&w.ann), []);
}

/// By the time Ann's phone knows who reports, she is no admin any more.
#[tokio::test]
async fn who_loses_the_role_during_the_check_does_not_confirm() {
    let w = World::new("open").await;
    w.report().await;
    w.ann.settle().await;
    w.ann.contacts.stuck.store(true, Ordering::SeqCst);
    let loses_role = async {
        w.admins(&[]).await;
        w.ann.contacts.stuck.store(false, Ordering::SeqCst);
    };
    let (ticked, ()) = futures::join!(w.ann.engine.tick(), loses_role);
    assert_eq!(new_reports(&ticked.unwrap()), 0);
    assert_eq!(w.records(&w.ann).await, 0);
    assert!(!w.confirmed(&w.bob).await);
}

/// Another copy, because the first confirmation did not come through, is
/// confirmed again and is no other report.
#[tokio::test]
async fn every_copy_is_confirmed_and_counts_once() {
    let w = World::new("open").await;
    let eve = json!({ "user_id": user("eve") });
    let content = w.content(1, eve);
    w.sends(&w.bob, &w.owner.id, REPORT, content.clone()).await;
    assert_eq!(new_reports(&w.opens(&w.owner).await), 1);
    assert!(w.confirmed(&w.bob).await);
    let [got] = <[_; 1]>::try_from(w.inbox(&w.owner)).unwrap();
    w.owner.engine.set_report_done(&w.c.space, &got.id, true).await.unwrap();

    w.c.clock.advance(HOUR);
    w.sends(&w.bob, &w.owner.id, REPORT, content).await;
    assert_eq!(new_reports(&w.opens(&w.owner).await), 0);
    assert!(w.confirmed(&w.bob).await);
    assert_eq!(w.inbox(&w.owner), [ReceivedReport { done: true, ..got }]);
}

/// Twenty a day of one reporter: the others are only confirmed. More than
/// that at once is not even looked at.
#[tokio::test]
async fn nobody_fills_the_owners_list() {
    let w = World::new("open").await;
    let eve = json!({ "user_id": user("eve") });
    for id in 1..=22 {
        let came = w.comes(&w.bob, id, eve.clone()).await;
        assert_eq!(came.list.len(), REPORTS_PER_DAY.min(id as usize));
        assert!(came.confirmed);
        assert_eq!(w.records(&w.owner).await, came.list.len());
    }
    // Others are heard.
    assert_eq!(
        w.comes(&w.eve, 1, json!({ "user_id": user("bob") })).await.list.len(),
        21
    );
    w.c.clock.advance(DAY);
    let came = w.comes(&w.bob, 23, eve.clone()).await;
    assert_eq!(came.list.len(), 22);
    let latest = &came.list[0].report.report_id;
    assert!(latest.ends_with("23"), "{latest}");

    for id in 100..130 {
        w.sends(&w.bob, &w.owner.id, REPORT, w.content(id, eve.clone())).await;
    }
    w.owner.settle().await;
    assert_eq!(w.records(&w.owner).await, 22 + REPORTS_PER_DAY);
}

/// What the phone cannot check now it keeps, for a week at most.
#[tokio::test]
async fn a_report_waits_until_the_phone_can_check_it() {
    let w = World::new("open").await;
    w.report().await;
    w.owner.contacts.broken.store(true, Ordering::SeqCst);
    w.opens(&w.owner).await;
    let owner = w.owner.restart(&w.c).await;
    owner.engine.begin().await.unwrap();
    for minutes in [1, 2, 4] {
        owner.engine.tick().await.unwrap();
        assert_eq!(w.inbox(&owner), []);
        assert_eq!(w.records(&owner).await, 1);
        let next = w.c.clock.now() + Duration::from_secs(60 * minutes);
        assert_eq!(owner.engine.next_deadline(), Some(next));
        w.c.clock.set(next);
    }
    owner.engine.tick().await.unwrap();
    w.owner.contacts.broken.store(false, Ordering::SeqCst);
    owner.engine.tick().await.unwrap();
    assert_eq!(w.inbox(&owner), []);
    // Another copy need not wait for the next try.
    let copy = events::report_content(&w.sent().report);
    w.sends(&w.bob, &w.owner.id, REPORT, copy).await;
    w.opens(&owner).await;
    assert_eq!(w.inbox(&owner).len(), 1);
    w.bob.settle().await;
    assert_eq!(w.sent().state, SentReportState::Arrived);

    w.ann.contacts.broken.store(true, Ordering::SeqCst);
    w.opens(&w.ann).await;
    w.c.clock.advance(DAY * 7);
    assert_eq!(w.records(&w.ann).await, 1);
    w.ann.engine.tick().await.unwrap();
    assert_eq!(w.records(&w.ann).await, 0);
}

/// Who runs the community may have changed while the phone was off: a report
/// goes out once the phone has read it again.
#[tokio::test]
async fn a_report_waits_until_the_phone_has_read_the_community() {
    let w = World::new("open").await;
    let carl = w.c.cross_signed_member("carl").await;
    w.c.lets_in(&w.owner, &carl).await;
    w.settle().await;
    w.offline();
    let sent = w.report().await.report.sent;
    w.online();
    w.c.clock.advance(RETRY_AFTER);
    // Carl takes over from Ann.
    let roles = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [carl.id] }));
    w.c.service.send_state(&w.c.space, roles).await.unwrap();
    w.knobs.state_unreadable.store(true, Ordering::SeqCst);
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    let spam = w.spam();
    let another = bob.engine.report(&w.c.space, &spam, ReportReason::Scam, None);
    let waits = &ReportDelivery::Waiting;
    assert_eq!(deliveries(&another.await.unwrap()), [("owner", waits), ("ann", waits)]);
    for _ in 0..3 {
        let next = w.c.clock.now() + RETRY_AFTER;
        assert_eq!(bob.engine.next_deadline(), Some(next));
        bob.engine.tick().await.unwrap();
        w.c.clock.set(next);
        bob.engine.tick().await.unwrap();
        assert_eq!(w.went_to(), []);
    }
    w.knobs.state_unreadable.store(false, Ordering::SeqCst);
    w.c.clock.advance(RETRY_AFTER);
    bob.engine.tick().await.unwrap();
    // The first was for the owner and Ann, and is for Carl after an hour.
    assert_eq!(w.went_to(), [user("carl"), user("owner"), user("owner")]);
    w.c.clock.set(sent + HOUR);
    bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("carl"), user("owner")]);
}

/// A report goes to those who run the community now, and not to those who did
/// at the last sync of a phone that was off since.
#[tokio::test]
async fn a_report_right_after_the_start_goes_to_the_admins_of_today() {
    let w = World::new("open").await;
    let carl = w.c.cross_signed_member("carl").await;
    w.c.lets_in(&w.owner, &carl).await;
    w.settle().await;
    let roles = StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [carl.id] }));
    w.c.service.send_state(&w.c.space, roles).await.unwrap();
    let (asked, spam) = (std::slice::from_ref(&w.c.space), w.spam());
    // Up to now.
    w.knobs.states_read();

    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(w.knobs.states_read(), []);
    let sent = bob.engine.report(&w.c.space, &spam, ReportReason::Scam, None);
    let delivered = &ReportDelivery::Sent;
    assert_eq!(
        deliveries(&sent.await.unwrap()),
        [("owner", delivered), ("carl", delivered)]
    );
    assert_eq!(w.knobs.states_read(), asked);
    // The page has not heard of that yet, nor the archive.
    let news = bob.engine.tick().await.unwrap();
    assert_eq!(news, [Update::Changed(w.c.space.clone())]);
    let sent = bob.engine.report(&w.c.space, &spam, ReportReason::Scam, None);
    sent.await.unwrap();
    assert_eq!(w.knobs.states_read(), [], "it knows by now");
    let twice = [user("carl"), user("carl"), user("owner"), user("owner")];
    assert_eq!(w.went_to(), twice);

    // Nobody waits for long. It goes out once the server has answered.
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.start().await.unwrap();
    bob.engine.recall().await.unwrap();
    w.knobs.states_unanswered.store(true, Ordering::SeqCst);
    let sent = bob.engine.report(&w.c.space, &spam, ReportReason::Scam, None);
    let mut sent = pin!(sent);
    for _ in 0..5 {
        assert!(futures::poll!(sent.as_mut()).is_pending());
        w.c.clock.advance(Duration::from_secs(1));
    }
    let waits = &ReportDelivery::Waiting;
    assert_eq!(deliveries(&sent.await.unwrap()), [("owner", waits), ("ann", waits)]);
    w.knobs.states_unanswered.store(false, Ordering::SeqCst);
    assert_eq!(w.went_to(), []);
    bob.engine.tick().await.unwrap();
    // The other two are not due again.
    assert_eq!(w.went_to(), [user("carl"), user("owner")]);
}

/// A server that takes too long to say who runs the community is asked once
/// more in a minute.
#[tokio::test]
async fn a_report_goes_out_when_a_slow_server_has_answered() {
    let w = World::new("open").await;
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.engine.next_deadline(), None);
    unanswered(&w.knobs, true);
    let spam = w.spam();
    let sent = bob.engine.report(&w.c.space, &spam, ReportReason::Scam, None);
    let sent = with_time(&w.c.clock, sent).await.unwrap();
    let waits = &ReportDelivery::Waiting;
    assert_eq!(deliveries(&sent), [("owner", waits), ("ann", waits)]);
    unanswered(&w.knobs, false);
    let again = w.c.clock.now() + RETRY_AFTER;
    assert_eq!(bob.engine.next_deadline(), Some(again));
    w.c.clock.set(again);
    assert_eq!(w.went_to(), []);
    bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("ann"), user("owner")]);
}

/// Bob, whose report is still to reach somebody, leaves and comes back, and
/// a sync says so before the server gives the whole community: his phone
/// asks once more who runs it by now.
#[tokio::test]
async fn a_report_goes_on_after_its_reporter_came_back() {
    let w = World::new("open").await;
    w.offline();
    w.report().await;
    w.bob.engine.leave(&w.c.space).await.unwrap();
    w.bob.settle().await;
    w.online();
    unanswered(&w.knobs, true);
    let joins = async { w.bob.engine.join(w.c.here()).await.unwrap() };
    let syncs = async { w.bob.client.sync_once(Duration::ZERO).await.unwrap() };
    let (_, items) = with_time(&w.c.clock, async { futures::join!(joins, syncs) }).await;
    unanswered(&w.knobs, false);
    for item in &items {
        w.bob.engine.handle(item).await.unwrap();
    }
    let due = w.bob.engine.next_deadline().unwrap();
    assert!(due <= w.c.clock.now() + RETRY_AFTER, "{due:?}");
    w.c.clock.set(due);
    w.bob.engine.tick().await.unwrap();
    assert_eq!(w.went_to(), [user("ann"), user("owner")]);
}

/// The same when a sync has brought the community before the server said what
/// it is now: that sync may be from before the account came back.
#[tokio::test]
async fn a_report_right_after_joining_goes_to_the_admins_of_today() {
    let w = World::new("open").await;
    let client = w.c.server.logged_in_client("fay").await;
    let (fay, knobs) = w.c.flaky_admin(client, "fay").await;
    unanswered(&knobs, true);
    let joins = async { fay.engine.join(w.c.here()).await.unwrap() };
    let syncs = async { fay.client.sync_once(Duration::ZERO).await.unwrap() };
    with_time(&w.c.clock, async { futures::join!(joins, syncs) }).await;
    unanswered(&knobs, false);
    assert_eq!(knobs.states_read().len(), 1);

    let eve = ReportTarget::Member(w.eve.id.clone());
    let sent = fay.engine.report(&w.c.space, &eve, ReportReason::Spam, None);
    let delivered = &ReportDelivery::Sent;
    assert_eq!(
        deliveries(&sent.await.unwrap()),
        [("owner", delivered), ("ann", delivered)]
    );
    assert_eq!(knobs.states_read(), std::slice::from_ref(&w.c.space));
}

/// A report that has arrived has nothing left to ask the server for.
#[tokio::test]
async fn a_start_after_a_report_has_arrived_asks_nobody() {
    let w = World::new("open").await;
    w.report().await;
    w.opens(&w.owner).await;
    w.opens(&w.ann).await;
    w.bob.settle().await;
    let sent = w.bob.engine.sent_reports(&w.c.space);
    assert_eq!(sent[0].state, SentReportState::Arrived);
    w.knobs.states_read();
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(w.knobs.states_read(), []);
}

/// If it cannot read the community at all, the report ends like any other.
#[tokio::test]
async fn a_report_from_a_community_that_is_gone_ends_after_a_week() {
    let w = World::new("open").await;
    w.offline();
    let ends = w.report().await.report.sent + 7 * DAY;
    w.online();
    w.c.server.delete_room(&w.c.space).unwrap();
    let bob = w.bob.restart_flaky(&w.c, &w.knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.engine.next_deadline(), Some(ends));
    w.c.clock.set(ends);
    assert_eq!(new_reports(&bob.engine.tick().await.unwrap()), 1);
    let sent = bob.engine.sent_reports(&w.c.space);
    assert_eq!(sent[0].state, SentReportState::Unanswered);
    assert_eq!(w.went_to(), []);
}

/// Nobody runs a community that is over: a report that nobody has confirmed
/// by then goes out no more, and ends like any other.
#[tokio::test]
async fn a_report_goes_nowhere_once_the_community_is_dissolved() {
    let w = World::new("open").await;
    let ends = w.report().await.report.sent + 7 * DAY;
    assert_eq!(w.went_to(), [user("ann"), user("owner")]);
    let dissolved = json!({ "v": 1, "dissolved_ts": w.c.clock.now() });
    let dissolved = StateEvent::new(events::DISSOLVED, dissolved);
    w.c.service.send_state(&w.c.space, dissolved).await.unwrap();
    while w.c.clock.now() < ends {
        w.opens(&w.bob).await;
        w.c.clock.advance(HOUR * 6);
    }
    w.opens(&w.bob).await;
    assert_eq!(w.went_to(), []);
    assert_eq!(w.sent().state, SentReportState::Unanswered);
}

/// A phone that starts without a network, and whose own store has failed too,
/// cannot read the community yet: it keeps what it has and what comes in.
#[tokio::test]
async fn reports_outlast_a_start_without_a_network() {
    let w = World::new("open").await;
    w.report().await;
    w.opens(&w.owner).await;
    let knobs = Knobs::default();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    knobs.unreadable.lock().unwrap().insert("m.room.topic");
    let owner = w.owner.restart_flaky(&w.c, &knobs).await;
    owner.engine.begin().await.unwrap();
    w.report().await;
    // It cannot tell yet that Carl is no member.
    let carl = w.c.cross_signed_member("carl").await;
    let carls = w.content(1, json!({ "user_id": user("eve") }));
    w.sends(&carl, &w.owner.id, REPORT, carls).await;
    w.opens(&owner).await;
    for _ in 0..3 {
        assert_eq!(w.records(&owner).await, 3);
        assert_eq!(w.inbox(&owner).len(), 1);
        w.c.clock.advance(RETRY_AFTER);
        assert_eq!(new_reports(&owner.engine.tick().await.unwrap()), 0);
        let next = w.c.clock.now() + RETRY_AFTER;
        assert_eq!(owner.engine.next_deadline(), Some(next));
    }

    knobs.state_unreadable.store(false, Ordering::SeqCst);
    knobs.unreadable.lock().unwrap().clear();
    w.c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(w.inbox(&owner).len(), 2);
    assert_eq!(w.records(&owner).await, 2);
    assert!(!w.confirmed(&carl).await);
}

/// What this version of the app cannot read of a community, another one can:
/// the reports stay for that one.
#[tokio::test]
async fn the_reports_of_a_community_that_cannot_be_read_stay() {
    let w = World::new("open").await;
    w.offline();
    w.report().await;
    w.sends(
        &w.eve,
        &w.owner.id,
        REPORT,
        w.content(1, json!({ "user_id": user("bob") })),
    )
    .await;
    w.owner.settle().await;
    for member in [&w.bob, &w.owner] {
        let unreadable = Mutation::SetRecord {
            module: ARCHIVE_MODULE.to_owned(),
            key: format!("space/{}", w.c.space),
            value: Some(b"{}".to_vec()),
        };
        member.archive.commit(vec![unreadable]).await.unwrap();
        let phone = member.restart(&w.c).await;
        phone.engine.begin().await.unwrap();
        assert_eq!(phone.engine.next_deadline(), None);
        phone.engine.tick().await.unwrap();
        assert_eq!(w.records(&phone).await, 1);
    }
}

/// As long as the server does not answer, nobody knows whether a message is
/// there.
#[tokio::test]
async fn a_message_that_cannot_be_looked_up_now_is_not_gone() {
    let w = World::new("approval").await;
    let offline = |knobs: &Knobs, is| knobs.messages_unreadable.store(is, Ordering::SeqCst);
    offline(&w.knobs, true);
    assert_eq!(w.refused(&w.spam()).await.kind, ErrorKind::Network);
    offline(&w.knobs, false);

    let knobs = Knobs::default();
    let owner = w.owner.restart_flaky(&w.c, &knobs).await;
    owner.engine.begin().await.unwrap();
    offline(&knobs, true);
    w.report().await;
    w.opens(&owner).await;
    assert_eq!((w.inbox(&owner), w.records(&owner).await), (vec![], 1));
    offline(&knobs, false);
    w.c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    let [got] = <[_; 1]>::try_from(w.inbox(&owner)).unwrap();
    assert!(!got.unconfirmed);
}

/// However many accounts write, the phone keeps what one can look through:
/// so many that wait, and so many in the list.
#[tokio::test]
async fn the_phone_keeps_so_many_reports() {
    for (waiting, listed, room) in [(199, 0, true), (200, 0, false), (0, 999, true), (0, 1000, false)] {
        let w = World::new("open").await;
        w.owner.contacts.broken.store(true, Ordering::SeqCst);
        w.report().await;
        w.owner.settle().await;
        let [(key, record)] =
            <[_; 1]>::try_from(w.owner.archive.records(ARCHIVE_MODULE, "report/").await.unwrap()).unwrap();
        let mut record: Value = serde_json::from_slice(&record).unwrap();
        let set = |key, value: Option<&Value>| Mutation::SetRecord {
            module: ARCHIVE_MODULE.to_owned(),
            key,
            value: value.map(|value| serde_json::to_vec(value).unwrap()),
        };
        let mut all = vec![set(key.clone(), None)];
        for i in 0..waiting + listed {
            let reporter = user(&format!("m{i}"));
            record["reporter"] = json!(reporter);
            if i >= waiting {
                record["taken"] = json!({ "reported": user("eve") });
            }
            all.push(set(key.replace(w.bob.id.as_str(), reporter.as_str()), Some(&record)));
        }
        w.owner.archive.commit(all).await.unwrap();
        let owner = w.owner.restart(&w.c).await;
        owner.engine.begin().await.unwrap();
        w.report().await;
        owner.settle().await;
        let kept = w.records(&owner).await - waiting - listed;
        assert_eq!(kept, usize::from(room), "{waiting} wait, {listed} are listed");
    }
}

/// The confirmation goes out later when it cannot now; the report shows.
#[tokio::test]
async fn a_report_shows_before_its_confirmation_is_out() {
    let w = World::new("open").await;
    let knobs = Knobs::default();
    let owner = w.owner.restart_flaky(&w.c, &knobs).await;
    owner.engine.begin().await.unwrap();
    let offline = (w.bob.id.clone(), UsirError::network("no network"));
    knobs.unreachable.lock().unwrap().extend([offline]);
    w.report().await;
    assert_eq!(new_reports(&w.opens(&owner).await), 1);
    assert_eq!(w.inbox(&owner).len(), 1);
    assert!(!w.confirmed(&w.bob).await);
    let over = UsirError::new(ErrorKind::Unauthorized, "M_UNKNOWN_TOKEN", "the login is over");
    knobs.unreachable.lock().unwrap().insert(w.bob.id.clone(), over);
    w.c.clock.advance(RETRY_AFTER);
    assert!(owner.engine.tick().await.unwrap_err().is_login_over());
    knobs.unreachable.lock().unwrap().clear();
    w.c.clock.advance(RETRY_AFTER * 2);
    assert_eq!(new_reports(&owner.engine.tick().await.unwrap()), 0);
    assert!(w.confirmed(&w.bob).await);
    assert_eq!(owner.engine.next_deadline(), None);
}

/// A report that the user has dealt with stays for a month.
#[tokio::test]
async fn a_report_dealt_with_goes_after_a_month() {
    let w = World::new("open").await;
    let space = &w.c.space;
    w.report().await;
    w.opens(&w.owner).await;
    let owner = &w.owner.engine;
    assert_eq!(owner.next_deadline(), None);
    let id = w.inbox(&w.owner)[0].id.clone();
    let done = async |done| {
        owner.set_report_done(space, &id, done).await.unwrap();
        assert_eq!(w.inbox(&w.owner)[0].done, done);
    };
    done(true).await;
    w.c.clock.advance(DAY);
    done(false).await;
    assert_eq!(owner.next_deadline(), None);
    done(true).await;
    w.c.clock.advance(DAY);
    done(true).await;
    // It was done yesterday, and the phone has it so after a restart.
    let restarted = w.owner.restart(&w.c).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(w.inbox(&restarted), w.inbox(&w.owner));
    let gone = w.c.clock.now() + DAY * 29;
    assert_eq!(restarted.engine.next_deadline(), Some(gone));
    w.c.clock.set(gone);
    assert_eq!(new_reports(&restarted.engine.tick().await.unwrap()), 1);
    assert_eq!(w.inbox(&restarted), []);
    assert_eq!(w.records(&restarted).await, 0);
    for unknown in [id.as_str(), "nothing", "@bob:hs1.usir.test/nothing"] {
        let error = restarted
            .engine
            .set_report_done(space, unknown, true)
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
    }
}

/// A phone on which nobody is logged in any more shows the reports that it
/// has, and can tell the people in them apart.
#[tokio::test]
async fn the_archive_shows_the_reports_without_a_login() {
    let w = World::new("approval").await;
    let space = &w.c.space;
    let dismissed = w.reports(&ReportTarget::Member(user("ann"))).await;
    let id = &dismissed.report.report_id;
    w.bob.engine.dismiss_report(space, id).await.unwrap();
    w.report().await;
    for admin in [&w.owner, &w.ann, &w.bob] {
        w.opens(admin).await;
    }
    let mut has = Vec::new();
    for member in [&w.owner, &w.ann, &w.bob, &w.eve] {
        let kept = KeptCommunities::read(&*member.archive, member.id.clone()).await;
        let kept = kept.unwrap();
        let (sent, received) = (kept.sent_reports(space), kept.received_reports(space));
        assert_eq!(sent, member.engine.sent_reports(space));
        assert_eq!(received, w.inbox(member));
        has.push((sent.len(), received.len()));

        let members = kept.members(space, w.c.clock.now()).unwrap();
        let mut handles = BTreeSet::new();
        for person in ["owner", "ann", "bob", "eve"].map(user) {
            let is_kept = [&w.owner.id, &w.ann.id, &member.id].contains(&&person);
            let shown = kept.sender(space, &person).unwrap();
            let entry = members.iter().find(|entry| entry.handle == shown.handle);
            assert_eq!(entry.map(|entry| entry.role), shown.role);
            assert_eq!(shown.role.is_some(), is_kept);
            assert!(handles.insert(shown.handle));
        }
    }
    // The owner has the one about Ann as well.
    assert_eq!(has, [(0, 2), (0, 1), (1, 0), (0, 0)]);
    let kept = KeptCommunities::read(&*w.bob.archive, w.bob.id.clone()).await.unwrap();
    let elsewhere = RoomId::new("!elsewhere");
    assert_eq!(kept.sent_reports(&elsewhere), []);
    assert_eq!(kept.received_reports(&elsewhere), []);
    assert_eq!(kept.sender(&elsewhere, &w.bob.id), None);
}

/// Whoever is reported often leaves soon after, before anybody looks into it.
#[tokio::test]
async fn those_in_a_report_keep_their_names() {
    let w = World::new("approval").await;
    let space = &w.c.space;
    for (member, name) in [(&w.bob, "鲍勃"), (&w.eve, "夏娃")] {
        member.engine.set_nickname(space, Some(name)).await.unwrap();
    }
    for member in [&w.owner, &w.bob] {
        member.settle().await;
    }
    w.report().await;
    w.opens(&w.owner).await;
    for member in [&w.bob, &w.eve] {
        w.c.owner.kick(space, &member.id, None).await.unwrap();
    }
    for member in [&w.owner, &w.bob] {
        member.settle().await;
        let restarted = member.restart(&w.c).await;
        restarted.engine.begin().await.unwrap();
        let kept = KeptCommunities::read(&*member.archive, member.id.clone())
            .await
            .unwrap();
        for (of, name) in [(&w.bob, "鲍勃"), (&w.eve, "夏娃")] {
            for sender in [restarted.engine.sender(space, &of.id), kept.sender(space, &of.id)] {
                let sender = sender.unwrap();
                assert_eq!((sender.display_name.as_deref(), sender.role), (Some(name), None));
            }
        }
    }
}

/// Whoever got a report as an admin is still in it afterwards.
#[tokio::test]
async fn the_archive_knows_whom_a_report_was_for() {
    let w = World::new("approval").await;
    w.report().await;
    w.admins(&[]).await;
    let kept = KeptCommunities::read(&*w.bob.archive, w.bob.id.clone()).await.unwrap();
    let [report] = &kept.sent_reports(&w.c.space)[..] else {
        panic!("there is only one report");
    };
    assert!(report.recipients.iter().any(|(to, _)| *to == w.ann.id));
}
