// SPDX-License-Identifier: AGPL-3.0-only

//! Reports to the operators: what goes to the server, and what it says of
//! them.

use usir_types::crypto::MessageKey;
use usir_types::server_api::{
    DirectMessage, Evidence, EvidenceResult, NewReport, OperatorKind, OwnReport, OwnReports, ReportDecision,
    ReportOperator, ReportOutcome, ReportReceipt, ReportTarget,
};
use usir_types::{CommunityRef, EventId, ReportReason, RoomId, SecretBytes};

use super::*;

const REPORT_ID: &str = "r_AAECAwQFBgcICQoLDA0ODw";

fn community() -> ReportTarget {
    ReportTarget::Community(CommunityRef {
        server_name: "other.example.org".to_owned(),
        space_id: RoomId::new("!books"),
    })
}

fn chat() -> ReportTarget {
    ReportTarget::Chat {
        room_id: RoomId::new("!chat"),
        user_id: UserId::new("@eve:other.example.org"),
    }
}

fn report(target: ReportTarget, evidence: Vec<Evidence>) -> NewReport {
    NewReport {
        target,
        reason: ReportReason::Minors,
        comment: Some("看这几条\n快".to_owned()),
        evidence,
        forward: true,
    }
}

/// [`community`] as C3 has it.
fn of_the_community() -> Value {
    json!({ "kind": "community", "community": { "server_name": "other.example.org", "space_id": "!books" } })
}

/// [`chat`] as C3 has it.
fn of_the_chat() -> Value {
    json!({ "kind": "dm", "room_id": "!chat", "user_id": "@eve:other.example.org" })
}

/// One message of a room that is not encrypted.
fn plain(event: &str) -> Evidence {
    Evidence::Plain {
        room_id: RoomId::new("!general"),
        events: vec![EventId::new(event)],
    }
}

fn operator(kind: OperatorKind, server_name: &str) -> ReportOperator {
    ReportOperator {
        kind,
        server_name: server_name.to_owned(),
    }
}

/// A server that answers everything with `body`, to somebody who is logged
/// in.
async fn answering(body: Value) -> (TestServer, Arc<dyn ServerApi>) {
    let server = TestServer::always(reply(200, body)).await;
    let api = server.api(Some("s3cret"));
    (server, api)
}

fn receipt(recipients: Value, evidence: Value) -> Value {
    json!({ "v": 1, "report_id": REPORT_ID, "recipients": recipients, "evidence": evidence })
}

fn bodies(server: &TestServer) -> Vec<Value> {
    server.received().into_iter().map(|request| request.body).collect()
}

#[tokio::test]
async fn the_server_is_asked_who_would_get_it() {
    let (server, api) = answering(json!({ "v": 1, "recipients": [{ "kind": "this_server" }] })).await;
    let own = [operator(OperatorKind::OwnServer, "example.org")];
    assert_eq!(api.report_operators(&community(), true).await.unwrap(), own);
    assert_eq!(api.report_operators(&chat(), false).await.unwrap(), own);
    let expected = [
        json!({ "v": 1, "target": of_the_community(), "forward": true }),
        json!({ "v": 1, "target": of_the_chat(), "forward": false }),
    ];
    assert_eq!(bodies(&server), expected);
    assert_eq!(server.lines(), ["POST /_usir/client/v1/reports/recipients"; 2]);
}

#[tokio::test]
async fn a_report_says_what_it_is_about() {
    let bare = NewReport {
        comment: None,
        forward: false,
        reason: ReportReason::Other,
        ..report(community(), Vec::new())
    };
    let keys = [("$one", 0), ("$two", 255)].map(|(event, byte)| MessageKey {
        event_id: EventId::new(event),
        key: SecretBytes::new(vec![byte; 32]),
    });
    let encrypted = Evidence::Encrypted {
        room_id: RoomId::new("!general"),
        messages: keys.to_vec(),
    };
    let said = [(true, 5, "加我"), (false, 6, "不要")];
    let direct = said.map(|(from_reported, ts, body)| DirectMessage {
        from_reported,
        ts: Timestamp::from_millis(ts),
        body: body.to_owned(),
    });
    let comment = "看这几条\n快";
    let cases = [
        (
            bare,
            json!({ "v": 1, "target": of_the_community(), "reason": "other", "evidence": [], "forward": false }),
        ),
        (
            report(community(), vec![encrypted, plain("$three")]),
            json!({
                "v": 1, "target": of_the_community(), "reason": "minors", "comment": comment, "forward": true,
                "evidence": [
                    { "type": "megolm", "room_id": "!general", "events": [
                        { "event_id": "$one", "message_key": "A".repeat(43) },
                        { "event_id": "$two", "message_key": format!("{}8", "_".repeat(42)) },
                    ] },
                    { "type": "room", "room_id": "!general", "event_ids": ["$three"] },
                ],
            }),
        ),
        (
            report(chat(), vec![Evidence::Direct(direct.to_vec())]),
            json!({
                "v": 1, "target": of_the_chat(), "reason": "minors", "comment": comment, "forward": true,
                "evidence": [{ "type": "direct", "messages": [
                    { "from": "reported", "ts": 5, "body": "加我" },
                    { "from": "reporter", "ts": 6, "body": "不要" },
                ] }],
            }),
        ),
    ];
    for (report, expected) in cases {
        let results = vec![json!({ "status": "not_found" }); report.messages()];
        let (server, api) = answering(receipt(json!([{ "kind": "this_server" }]), json!(results))).await;
        api.submit_report(&report).await.unwrap();
        assert_eq!(bodies(&server), [expected]);
        assert_eq!(server.lines(), ["POST /_usir/client/v1/reports"]);
    }
}

/// The user sees who reads their report, so what is unclear is no answer.
#[tokio::test]
async fn the_operators_have_names() {
    let all_of_a_community = json!([
        { "kind": "this_server", "server_name": "example.org" },
        { "kind": "community_server", "server_name": "other.example.org" },
        { "kind": "directory", "server_name": "directory.usir.example" },
    ]);
    let without_names = json!([{ "kind": "this_server" }, { "kind": "community_server" }, { "kind": "directory" }]);
    let mut odd = without_names.clone();
    odd[2]["server_name"] = json!("a name\u{202e}");
    for (recipients, directory) in [
        (all_of_a_community, "directory.usir.example"),
        (without_names, ""),
        (odd, ""),
    ] {
        let (_server, api) = answering(json!({ "v": 1, "recipients": recipients })).await;
        let expected = [
            operator(OperatorKind::OwnServer, "example.org"),
            operator(OperatorKind::CommunityServer, "other.example.org"),
            operator(OperatorKind::Directory, directory),
        ];
        assert_eq!(api.report_operators(&community(), true).await.unwrap(), expected);
    }
    let peer = json!([{ "kind": "this_server" }, { "kind": "peer_server" }]);
    let (_server, api) = answering(json!({ "v": 1, "recipients": peer })).await;
    let expected = [
        operator(OperatorKind::OwnServer, "example.org"),
        operator(OperatorKind::PeerServer, "other.example.org"),
    ];
    assert_eq!(api.report_operators(&chat(), true).await.unwrap(), expected);

    let own = json!({ "kind": "this_server" });
    for (target, recipients) in [
        (community(), json!([])),
        (community(), json!([{ "kind": "community_server" }, own])),
        (community(), json!([own, { "kind": "peer_server" }])),
        (community(), json!([own, { "kind": "press" }])),
        (
            community(),
            json!([own, { "kind": "community_server", "server_name": "third.example.org" }]),
        ),
        (
            community(),
            json!([{ "kind": "this_server", "server_name": "other.example.org" }]),
        ),
        (chat(), json!([own, { "kind": "community_server" }])),
        (chat(), json!([own, { "kind": "directory" }])),
        (
            chat(),
            json!([own, { "kind": "peer_server", "server_name": "third.example.org" }]),
        ),
    ] {
        let (_server, api) = answering(json!({ "v": 1, "recipients": recipients })).await;
        let refused = api.report_operators(&target, true).await;
        assert_eq!(failure(refused), unwell(), "{recipients}");
        let (_server, api) = answering(receipt(recipients.clone(), json!([]))).await;
        let refused = api.submit_report(&report(target, Vec::new())).await;
        assert_eq!(failure(refused), unwell(), "{recipients}");
    }
}

#[tokio::test]
async fn every_message_has_its_result() {
    let own = json!([{ "kind": "this_server" }]);
    let report = report(community(), vec![plain("$one"), plain("$two")]);
    let results = json!([{ "event_id": "$one", "status": "verified" }, { "status": "not_found" }]);
    let (_server, api) = answering(receipt(own.clone(), results)).await;
    let expected = ReportReceipt {
        report_id: REPORT_ID.to_owned(),
        operators: vec![operator(OperatorKind::OwnServer, "example.org")],
        evidence: vec![EvidenceResult::Verified, EvidenceResult::NotFound],
    };
    assert_eq!(api.submit_report(&report).await.unwrap(), expected);

    let found = json!({ "status": "verified" });
    for results in [
        json!([found]),
        json!([found, found, found]),
        json!([found, { "status": "lost" }]),
        json!([{ "event_id": "$two", "status": "verified" }, { "event_id": "$one", "status": "verified" }]),
    ] {
        let (_server, api) = answering(receipt(own.clone(), results.clone())).await;
        assert_eq!(failure(api.submit_report(&report).await), unwell(), "{results}");
    }
    for id in ["", "7", "r_", "r_AAECAwQFBgcICQoLDA0OD", "x_AAECAwQFBgcICQoLDA0ODw"] {
        let mut other = receipt(own.clone(), json!([found, found]));
        other["report_id"] = json!(id);
        let (_server, api) = answering(other).await;
        assert_eq!(failure(api.submit_report(&report).await), unwell(), "{id}");
    }
}

/// One of the reports of the account, as C3 has it.
fn own(target: Value, more: Value) -> Value {
    let mut own = json!({
        "report_id": REPORT_ID, "created_ts": 5, "target": target, "reason": "scam",
        "recipients": [{ "kind": "this_server" }],
    });
    for (name, value) in more.as_object().expect("an object") {
        own[name] = value.clone();
    }
    own
}

#[tokio::test]
async fn whoever_reported_learns_what_was_decided() {
    let decided = |outcome: &str| {
        own(
            of_the_community(),
            json!({ "resolution": { "outcome": outcome, "ts": 9 } }),
        )
    };
    let both = json!([{ "kind": "this_server" }, { "kind": "peer_server", "server_name": "other.example.org" }]);
    let items = [
        own(of_the_chat(), json!({ "recipients": both, "reason": "a_later_one" })),
        decided("action_taken"),
        decided("no_action"),
        decided("a_later_one"),
    ];
    let (server, api) = answering(json!({ "v": 1, "items": items, "next_cursor": "a b/c" })).await;
    let page = api.own_reports(None).await.unwrap().unwrap();
    let here = operator(OperatorKind::OwnServer, "example.org");
    let of = |target: ReportTarget, reason: ReportReason| OwnReport {
        report_id: REPORT_ID.to_owned(),
        target,
        reason,
        at: Timestamp::from_millis(5),
        operators: vec![here.clone()],
        decision: None,
    };
    let as_said = |outcome: ReportOutcome| OwnReport {
        decision: Some(ReportDecision {
            outcome,
            at: Timestamp::from_millis(9),
        }),
        ..of(community(), ReportReason::Scam)
    };
    let there = operator(OperatorKind::PeerServer, "other.example.org");
    let expected = OwnReports {
        reports: vec![
            OwnReport {
                operators: vec![here.clone(), there],
                ..of(chat(), ReportReason::Other)
            },
            as_said(ReportOutcome::ActionTaken),
            as_said(ReportOutcome::NothingWrong),
            as_said(ReportOutcome::Other),
        ],
        next_cursor: Some("a b/c".to_owned()),
    };
    assert_eq!(page, expected);
    api.own_reports(page.next_cursor.as_deref()).await.unwrap();
    let path = "GET /_usir/client/v1/reports";
    assert_eq!(server.lines(), [path.to_owned(), format!("{path}?cursor=a+b%2Fc")]);
}

#[tokio::test]
async fn a_report_that_cannot_be_shown_is_left_out() {
    let nowhere = json!({ "kind": "community", "community": { "server_name": "!", "space_id": "!books" } });
    let no_room = json!({ "kind": "dm", "room_id": "$chat", "user_id": "@eve:other.example.org" });
    let nobody = json!({ "kind": "dm", "room_id": "!chat", "user_id": "eve" });
    let items = [
        own(json!({ "kind": "a_later_one" }), json!({})),
        own(nowhere, json!({})),
        own(no_room, json!({})),
        own(nobody, json!({})),
        own(of_the_chat(), json!({ "report_id": "7" })),
        json!("nothing"),
        // Whom else it went to does not matter for the rest of it.
        own(of_the_chat(), json!({ "recipients": [{ "kind": "a_later_one" }] })),
    ];
    let (_server, api) = answering(json!({ "v": 1, "items": items })).await;
    let OwnReports { reports, next_cursor } = api.own_reports(None).await.unwrap().unwrap();
    assert_eq!((reports.len(), next_cursor), (1, None));
    assert_eq!((&reports[0].target, reports[0].operators.len()), (&chat(), 0));
}

#[tokio::test]
async fn an_older_server_tells_nothing_of_reports() {
    let server = TestServer::always(refusal(405, "M_UNRECOGNIZED")).await;
    assert_eq!(server.api(Some("s3cret")).own_reports(None).await.unwrap(), None);
}

#[tokio::test]
async fn a_report_needs_a_login() {
    let server = TestServer::always(refusal(403, "M_USER_SUSPENDED")).await;
    let (api, nobody) = (server.api(Some("s3cret")), server.api(None));
    let report = report(community(), Vec::new());
    let suspended = (ErrorKind::Forbidden, "M_USER_SUSPENDED".to_owned());
    assert_eq!(failure(api.report_operators(&community(), true).await), suspended);
    assert_eq!(failure(api.submit_report(&report).await), suspended);
    let asked = server.received().len();
    let no_session = failure::<()>(Err(UsirError::no_session()));
    assert_eq!(failure(nobody.report_operators(&community(), true).await), no_session);
    assert_eq!(failure(nobody.submit_report(&report).await), no_session);
    assert_eq!(failure(nobody.own_reports(None).await), no_session);
    assert_eq!(server.received().len(), asked);
}

/// What the user wrote or handed over stays out of logs.
#[test]
fn a_report_hides_what_it_says() {
    let direct = Evidence::Direct(vec![DirectMessage {
        from_reported: true,
        ts: Timestamp::from_millis(5),
        body: "你的地址".to_owned(),
    }]);
    let shown = format!("{:?}", report(chat(), vec![direct]));
    assert!(shown.contains("from_reported: true"), "{shown}");
    assert!(!shown.contains("你的地址") && !shown.contains("看这几条"), "{shown}");
}
