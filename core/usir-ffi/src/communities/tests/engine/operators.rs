// SPDX-License-Identifier: AGPL-3.0-only

//! Reports of a community to the operators of servers, with messages of its
//! channels.

use usir_types::MessageId;
use usir_types::archive::{RecalledBy, Unreadable};
use usir_types::error::codes::INVALID_INPUT;
use usir_types::server_api::{Evidence, ReportTarget};

use super::reports::Club;
use super::*;
use crate::api::reports::{
    ChannelMessage, EvidenceCheck, EvidenceResult, OperatorReport, OperatorReportTarget, ReportReason, ReportsApi,
};

/// Bob reports the community for what Alice writes in a channel.
impl Two {
    /// The community is an open one.
    async fn meet_in_an_open_one() -> Self {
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
        let event = app.sends(&self.room, content).await;
        self.bob.gets(&self.room, &event).await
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

fn event_of(message: &MessageRecord) -> EventId {
    message.event_id.clone().unwrap()
}

/// The acceptance criterion for the app of whoever reports: the key of each
/// message that the user picked goes along, and nothing else. The user can
/// report the community also after its owner put them out.
#[tokio::test]
async fn messages_of_channels_go_to_the_operators_with_their_keys() {
    let club = Two::meet_in("general").await;
    // What she writes in the place of the phone's own marks counts for
    // nothing, and those of the phone say nothing about the message.
    let one = json!({ "msgtype": "m.text", "body": "one", "org.usir.local": { "gap": "hers" } });
    let picked = doubted(club.sends(&club.alice, one).await, Doubt::HandedOver);
    let (deleted, mut recalled) = (
        club.writes(&club.alice, "two").await,
        club.writes(&club.alice, "three").await,
    );
    let hers = club.alice.modules().await.login.device.matrix;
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
        club.bob.keeps(message).await;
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
    let club = Two::meet_in_an_open_one().await;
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
    let club = Two::meet_in("general").await;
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
        club.bob.keeps(message).await;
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
