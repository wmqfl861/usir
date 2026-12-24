// SPDX-License-Identifier: AGPL-3.0-only

//! Reports of a community to the operators of servers, with messages of its
//! channels.

use usir_core::online::Modules;
use usir_types::archive::{Doubt, Marks, MessageRecord, Mutation, RecalledBy, Unreadable};
use usir_types::error::codes::INVALID_INPUT;
use usir_types::server_api::{Evidence, ReportTarget};
use usir_types::{Archive, ConversationId, EventId, MessageId};

use super::reports::Club;
use super::*;
use crate::api::reports::{
    ChannelMessage, EvidenceCheck, EvidenceResult, OperatorReport, OperatorReportTarget, ReportReason, ReportsApi,
};

/// A community of Alice, which Bob reports for what she writes in a channel.
struct Reported {
    world: World,
    id: String,
    alice: App,
    bob: App,
    room: RoomId,
}

impl Reported {
    /// An encrypted one.
    async fn new() -> Self {
        let world = World::new();
        let (alice, bob) = (App::of(&world, "alice").await, App::of(&world, "bob").await);
        let id = alice.creates("读书会", JoinMode::Approval).await;
        bob.api.apply_to_community(id.clone(), None).await.unwrap();
        let mut asking = List::of(applications(&alice.phone.core, &named(&id).unwrap())).await;
        asking.until(|people| !people.is_empty()).await;
        let page = alice.opens(&id).await;
        let invites = page.approve_application(bob.user.clone()).await.unwrap();
        assert_eq!(invites.wait().await.unwrap(), invited(&bob.user, &CHANNELS));
        let mut channels = bob.is_in(&id).await.channels.into_iter();
        let general = channels.find(|channel| channel.key == "general").unwrap();
        let room = RoomId::new(general.room_id.unwrap());
        Self {
            world,
            id,
            alice,
            bob,
            room,
        }
    }

    /// An open one.
    async fn open() -> Self {
        let club = Club::new().await;
        let room = club.lets_into("general").await;
        Self {
            world: club.world,
            id: club.id,
            alice: club.alice,
            bob: club.bob,
            room,
        }
    }

    /// `app` writes that. Gives it as Bob's phone has it.
    async fn writes(&self, app: &App, body: &str) -> MessageRecord {
        self.sends(app, json!({ "msgtype": "m.text", "body": body })).await
    }

    async fn sends(&self, app: &App, content: Value) -> MessageRecord {
        let matrix = modules(app).await.login.device.matrix;
        let event = matrix
            .send_message(&self.room, "m.room.message", content)
            .await
            .unwrap();
        let (archive, channel) = (modules(&self.bob).await.archive, ConversationId::of_channel(&self.room));
        for _ in 0..2000 {
            if let Some(message) = archive.message_of_event(&channel, &event).await.unwrap() {
                return message;
            }
            SystemClock.sleep(Duration::from_millis(5)).await;
        }
        panic!("the message does not come");
    }

    /// Bob's phone has it like that from now on.
    async fn keeps(&self, message: &MessageRecord) {
        let archive = modules(&self.bob).await.archive;
        let puts = Mutation::PutMessage(message.clone());
        archive.commit(vec![puts]).await.unwrap();
    }

    fn report(&self, messages: &[&MessageId]) -> OperatorReport {
        let messages = messages.iter().map(|id| ChannelMessage {
            channel: "general".to_owned(),
            message_id: id.to_string(),
        });
        OperatorReport {
            target: OperatorReportTarget::Community {
                community_id: self.id.clone(),
                messages: messages.collect(),
            },
            reason: ReportReason::Harassment,
            comment: None,
            forward: true,
        }
    }
}

async fn modules(app: &App) -> Modules {
    let modules = app.phone.core.online.with(|modules| async { Ok(modules) });
    modules.await.unwrap()
}

fn event_of(message: &MessageRecord) -> EventId {
    message.event_id.clone().unwrap()
}

/// `message`, of which this phone doubts who wrote it.
fn doubted(mut message: MessageRecord, doubt: Doubt) -> MessageRecord {
    let marks = Marks {
        doubt: Some(doubt),
        ..Marks::default()
    };
    assert!(message.set_marks(&marks));
    message
}

/// The acceptance criterion for the app of whoever reports: the key of each
/// message that the user picked goes along, and nothing else. The user can
/// report the community also after its owner put them out.
#[tokio::test]
async fn messages_of_channels_go_to_the_operators_with_their_keys() {
    let club = Reported::new().await;
    // What she writes in the place of the phone's own marks counts for
    // nothing, and those of the phone say nothing about the message.
    let one = json!({ "msgtype": "m.text", "body": "one", "org.usir.local": { "gap": "hers" } });
    let picked = doubted(club.sends(&club.alice, one).await, Doubt::HandedOver);
    let (deleted, mut recalled) = (
        club.writes(&club.alice, "two").await,
        club.writes(&club.alice, "three").await,
    );
    let hers = modules(&club.alice).await.login.device.matrix;
    hers.redact(&club.room, &event_of(&deleted)).await.unwrap();
    recalled.recall(RecalledBy::Sender);
    let open = doubted(club.writes(&club.alice, "four").await, Doubt::NotEncrypted);
    // The server does not have this one any more.
    let old = MessageRecord {
        id: MessageId::new("$old"),
        event_id: Some(EventId::new("$old")),
        ..picked.clone()
    };
    for message in [&picked, &recalled, &open, &old] {
        club.keeps(message).await;
    }
    let bans = club.alice.opens(&club.id).await;
    bans.ban(club.bob.user.clone(), None).await.unwrap();
    club.bob
        .is(&club.id, CommunityState::Banned { by_operator: false })
        .await;

    let messages = [&deleted, &picked, &recalled, &open, &old];
    let report = club.report(&messages.map(|message| &message.id));
    let api = ReportsApi::new(club.bob.phone.core.clone());
    let recipients = api.recipients(report.target.clone(), true).await.unwrap();
    let receipt = api.submit(report).await.unwrap();
    assert_eq!(receipt.recipients, recipients);
    let found = [
        EvidenceResult::Failed,
        EvidenceResult::Verified,
        EvidenceResult::Failed,
        EvidenceResult::Failed,
        EvidenceResult::NotFound,
    ];
    let checks = messages.iter().zip(found).map(|(message, result)| EvidenceCheck {
        message_id: message.id.to_string(),
        result,
    });
    assert_eq!(receipt.messages, checks.collect::<Vec<_>>());

    let mut taken = club.world.server.reports();
    let taken = taken.remove(0).report;
    assert_eq!(taken.target, ReportTarget::Community(named(&club.id).unwrap()));
    let with_a_key = |evidence: &Evidence| match evidence {
        Evidence::Encrypted { room_id, messages } => {
            assert_eq!(*room_id, club.room);
            messages.iter().map(|message| message.event_id.clone()).collect()
        }
        _ => Vec::new(),
    };
    let with_keys: Vec<EventId> = taken.evidence.iter().flat_map(with_a_key).collect();
    assert_eq!(with_keys, [event_of(&picked)]);
}

#[tokio::test]
async fn messages_of_an_open_community_need_no_key() {
    let club = Reported::open().await;
    let picked = club.writes(&club.alice, "one").await;
    let api = ReportsApi::new(club.bob.phone.core.clone());
    let receipt = api.submit(club.report(&[&picked.id])).await.unwrap();
    assert_eq!(receipt.messages[0].result, EvidenceResult::Verified);
    let mut taken = club.world.server.reports();
    let cited = Evidence::Plain {
        room_id: club.room.clone(),
        events: vec![event_of(&picked)],
    };
    assert_eq!(taken.remove(0).report.evidence, [cited]);
}

#[tokio::test]
async fn a_message_of_a_channel_that_cannot_go_along_stops_the_report() {
    let club = Reported::new().await;
    let picked = club.writes(&club.alice, "one").await;
    let own = club.writes(&club.bob, "two").await;
    // The server has another message in the place of this one, and this one
    // from somebody else.
    let mut swapped = club.writes(&club.alice, "three").await;
    swapped.content["body"] = json!("four");
    let mut of_another = club.writes(&club.alice, "five").await;
    of_another.sender = UserId::new("@carol:fake.usir.test");
    // This one came with a backup, and its key did not.
    let user = UserId::new(club.bob.user.clone());
    club.world.matrix.withhold_room_keys(&club.room, &user).unwrap();
    let sealed = club.writes(&club.alice, "six").await;
    assert_eq!(sealed.marks().unreadable, Some(Unreadable::KeyMissing));
    let without_key = MessageRecord {
        content: json!({ "msgtype": "m.text", "body": "seven" }),
        ..club.writes(&club.alice, "seven").await
    };
    for message in [&swapped, &of_another, &without_key] {
        club.keeps(message).await;
    }

    let api = ReportsApi::new(club.bob.phone.core.clone());
    let nothing = MessageId::new("$nothing");
    for (last, code) in [(&own.id, INVALID_INPUT), (&nothing, NOT_FOUND)] {
        let error = api.submit(club.report(&[&picked.id, last])).await.unwrap_err();
        assert_eq!((error.code.as_str(), error.params), (code, None));
    }
    let mut elsewhere = club.report(&[&picked.id]);
    let OperatorReportTarget::Community { messages, .. } = &mut elsewhere.target else {
        unreachable!("it is a community");
    };
    messages[0].channel = "nowhere".to_owned();
    assert_eq!(api.submit(elsewhere).await.unwrap_err().kind, ErrorKind::NotFound);

    for message in [&swapped, &of_another, &sealed, &without_key] {
        let error = api.submit(club.report(&[&picked.id, &message.id])).await.unwrap_err();
        assert_eq!(
            (error.kind, error.code.as_str()),
            (ErrorKind::Conflict, "USIR_REPORT_MESSAGE_DIFFERS")
        );
        assert_eq!(error.params.unwrap().message_id, Some(message.id.to_string()));
    }
    assert_eq!(club.world.server.reports(), []);
}
