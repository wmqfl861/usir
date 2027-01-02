// SPDX-License-Identifier: AGPL-3.0-only

//! The part of the suite about reports to the operators.

use usir_types::crypto::MessageKey;
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, RoomEvent, StateEvent};
use usir_types::server_api::reports::{MAX_COMMENT, MAX_EVIDENCE};
use usir_types::server_api::{
    DirectMessage, Evidence, EvidenceResult, NewReport, OperatorKind, ReportOperator, ReportTarget,
};
use usir_types::{EventId, ReportReason, RoomId, Timestamp};

use super::communities::{at_last, book_club, change, channel, open_community, somebody};
use super::*;

fn report_of(target: &ReportTarget, evidence: Vec<Evidence>) -> NewReport {
    NewReport {
        target: target.clone(),
        reason: ReportReason::Harassment,
        comment: Some("一直在骚扰 😡\n第二行".to_owned()),
        evidence,
        forward: true,
    }
}

/// Unencrypted messages of `room`.
fn plain(room: &RoomId, events: &[&EventId]) -> Evidence {
    Evidence::Plain {
        room_id: room.clone(),
        events: events.iter().copied().cloned().collect(),
    }
}

/// A message that went from device to device.
fn direct(from_reported: bool, body: &str) -> Evidence {
    Evidence::Direct(vec![DirectMessage {
        from_reported,
        ts: Timestamp::from_millis(1_797_465_600_000),
        body: body.to_owned(),
    }])
}

fn operator(kind: OperatorKind, server_name: &str) -> ReportOperator {
    ReportOperator {
        kind,
        server_name: server_name.to_owned(),
    }
}

fn kinds(operators: &[ReportOperator]) -> Vec<OperatorKind> {
    operators.iter().map(|operator| operator.kind).collect()
}

/// `device` writes a message in `room`, for which it has a key rule.
async fn say(device: &Device, room: &RoomId, body: &str) -> EventId {
    let content = json!({ "msgtype": "m.text", "body": body });
    device
        .matrix
        .send_message(room, "m.room.message", content)
        .await
        .unwrap()
}

/// `peer` asks `account` for a direct chat: its room, as the servers let it
/// through.
async fn ask_for_a_chat(peer: &Device, account: &UserId) -> RoomId {
    let chat = CreateRoom {
        invite: vec![account.clone()],
        is_direct: true,
        initial_state: vec![StateEvent::new("org.usir.dm", json!({ "v": 1 }))],
        ..CreateRoom::default()
    };
    peer.matrix.create_room(chat).await.unwrap()
}

/// `me` registers `peer` with the master key it has now for the chat `room`.
async fn register(me: &Device, peer: &UserId, room: &RoomId) {
    me.matrix.sync_once(Duration::ZERO).await.unwrap();
    let identity = me.crypto.peer_cross_signing(peer).await.unwrap();
    let rule = KeyRule::Direct {
        peer: peer.clone(),
        master_key: identity.master_key.expect("the master key of the other one"),
    };
    me.matrix.set_key_rule(room, rule).await.unwrap();
}

pub async fn a_community_is_reported_with_its_messages<H: ServerHarness>(h: &H) {
    let (owner, _, of_the_owner) = somebody(h).await;
    let community = of_the_owner.create_community(&open_community(), "one").await.unwrap();
    let another = of_the_owner.create_community(&open_community(), "two").await.unwrap();
    let room = channel(&owner, &community, "general").await;
    owner.matrix.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
    let said = say(&owner, &room, "加我赚钱").await;
    let deleted = say(&owner, &room, "发错了").await;
    owner.matrix.redact(&room, &deleted).await.unwrap();

    let (reporter, _, server) = somebody(h).await;
    for room in [&community.space_id, &room] {
        let via = [community.server_name.clone()];
        reporter.matrix.join_via(room, &via).await.unwrap();
    }
    reporter.matrix.sync_once(Duration::ZERO).await.unwrap();
    reporter.matrix.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
    let own = say(&reporter, &room, "别发了").await;

    let target = ReportTarget::Community(community.clone());
    let operators = [operator(OperatorKind::OwnServer, &community.server_name)];
    for forward in [false, true] {
        assert_eq!(server.report_operators(&target, forward).await.unwrap(), operators);
    }
    let nobodys = EventId::new("$nobody-said-this");
    let evidence = vec![plain(&room, &[&said, &deleted]), plain(&room, &[&nobodys])];
    let receipt = server.submit_report(&report_of(&target, evidence)).await.unwrap();
    assert!(receipt.report_id.starts_with("r_"), "{}", receipt.report_id);
    assert_eq!(receipt.operators, operators);
    let found = [
        EvidenceResult::Verified,
        EvidenceResult::Failed,
        EvidenceResult::NotFound,
    ];
    assert_eq!(receipt.evidence, found);

    // A report needs no messages. What the reporter wrote is none against
    // the community, nor what was said elsewhere, nor what no server has.
    let bare = NewReport {
        comment: None,
        ..report_of(&target, Vec::new())
    };
    assert_eq!(server.submit_report(&bare).await.unwrap().evidence, []);
    let foreign = plain(&another.space_id, &[&nobodys]);
    for evidence in [plain(&room, &[&said, &own]), foreign, direct(true, "加我赚钱")] {
        let refused = server.submit_report(&report_of(&target, vec![evidence])).await;
        let refused = refused.unwrap_err();
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::InvalidInput, USIR_GOVERNANCE_EVIDENCE_INVALID)
        );
    }

    let long = NewReport {
        comment: Some("字".repeat(MAX_COMMENT + 1)),
        ..bare
    };
    let many: Vec<EventId> = (0..=MAX_EVIDENCE)
        .map(|n| EventId::new(format!("$event-{n}")))
        .collect();
    let many = plain(&room, &many.iter().collect::<Vec<_>>());
    let unread = [
        long,
        report_of(&target, vec![many]),
        report_of(&target, vec![plain(&room, &[&said]), plain(&room, &[&said])]),
        report_of(&target, vec![plain(&room, &[])]),
    ];
    for report in unread {
        assert_eq!(code(server.submit_report(&report).await), M_INVALID_PARAM);
    }
}

pub async fn other_operators_get_a_report_only_if_the_user_wants<H: ServerHarness>(h: &H) {
    let (owner, session, server) = somebody(h).await;
    let own = operator(OperatorKind::OwnServer, &server.address().name);
    let there = h.community_elsewhere("在别处").await;
    let theirs = operator(OperatorKind::CommunityServer, &there.server_name);
    let target = ReportTarget::Community(there.clone());
    let both = [own, theirs];
    assert_eq!(server.report_operators(&target, true).await.unwrap(), both);
    assert_eq!(server.report_operators(&target, false).await.unwrap(), both[..1]);
    // This server has nothing of what was said there.
    let evidence = vec![plain(&there.space_id, &[&EventId::new("$said-there")])];
    let receipt = server.submit_report(&report_of(&target, evidence)).await.unwrap();
    assert_eq!(receipt.operators, both);
    assert_eq!(receipt.evidence, [EvidenceResult::NotFound]);

    // Whoever keeps the directory hears of a listed community all the same.
    let listed = server.create_community(&open_community(), "request").await.unwrap();
    let categories = server.directory_categories().await.unwrap();
    let category = &categories.first().expect("a category").key;
    let tag: String = session.user_id.localpart().unwrap().chars().take(20).collect();
    let listing = json!({ "v": 1, "listed": true, "category": category, "tags": [tag], "lang": "zh-Hans" });
    change(&owner, &listed, "org.usir.community.listing", listing).await;
    let target = ReportTarget::Community(listed);
    let operators = at_last(h, "the directory gets it", async || {
        let operators = server.report_operators(&target, false).await.unwrap();
        (operators.len() > 1).then_some(operators)
    });
    let expected = [OperatorKind::OwnServer, OperatorKind::Directory];
    assert_eq!(kinds(&operators.await), expected);
}

pub async fn only_what_is_there_can_be_reported<H: ServerHarness>(h: &H) {
    let (peer, theirs, _) = somebody(h).await;
    let (_, mine, server) = somebody(h).await;
    let (_, nobody, _) = somebody(h).await;
    let own = server.address().name.clone();
    let there = h.community_elsewhere("在别处").await;
    let here = server.create_community(&book_club(), "request").await.unwrap();
    // A chat that somebody only asked for counts.
    let chat = ask_for_a_chat(&peer, &mine.user_id).await;
    let asked = ReportTarget::Chat {
        room_id: chat.clone(),
        user_id: theirs.user_id,
    };
    let operators = server.report_operators(&asked, true).await.unwrap();
    assert_eq!(operators, [operator(OperatorKind::OwnServer, &own)]);

    let on = |server_name: &str, space: &RoomId| {
        ReportTarget::Community(CommunityRef {
            server_name: server_name.to_owned(),
            space_id: space.clone(),
        })
    };
    let with = |room: &RoomId, user: &UserId| ReportTarget::Chat {
        room_id: room.clone(),
        user_id: user.clone(),
    };
    let there_is_none = [
        (
            "a community of here said to be there",
            on(&there.server_name, &here.space_id),
        ),
        ("a community of there said to be here", on(&own, &there.space_id)),
        ("a chat with oneself", with(&chat, &mine.user_id)),
        ("a chat with somebody else", with(&chat, &nobody.user_id)),
        (
            "no chat at all",
            with(&RoomId::new("!nobody-knows-this-one"), &nobody.user_id),
        ),
        ("a community as a chat", with(&here.space_id, &nobody.user_id)),
        ("a chat as a community", on(&own, &chat)),
    ];
    for (what, target) in there_is_none {
        let refusals = [
            server.report_operators(&target, true).await.unwrap_err(),
            server.submit_report(&report_of(&target, Vec::new())).await.unwrap_err(),
        ];
        for refused in refusals {
            assert_eq!(
                (refused.kind, refused.code.as_str()),
                (ErrorKind::InvalidInput, USIR_GOVERNANCE_TARGET_INVALID),
                "{what}"
            );
        }
    }
}

pub async fn a_message_of_a_chat_opens_with_its_own_key<H: ServerHarness>(h: &H) {
    let (me, mine, server) = somebody(h).await;
    let (peer, theirs, _) = somebody(h).await;
    for device in [&me, &peer] {
        device.crypto.bootstrap_cross_signing().await.unwrap();
    }
    let room = ask_for_a_chat(&peer, &mine.user_id).await;
    me.matrix.sync_once(Duration::ZERO).await.unwrap();
    me.matrix.join(&room).await.unwrap();
    register(&me, &theirs.user_id, &room).await;
    register(&peer, &mine.user_id, &room).await;
    let reported = say(&peer, &room, "加我赚钱").await;
    let private = say(&peer, &room, "我住在三号楼").await;
    let shown = at_last(h, "the messages", async || {
        me.matrix.sync_once(Duration::ZERO).await.unwrap();
        let event = me.matrix.event(&room, &private).await.unwrap();
        matches!(event.encryption, EventEncryption::Decrypted { .. }).then_some(())
    });
    shown.await;
    let by_the_peer = |event: &RoomEvent| event.sender == theirs.user_id;
    let events = [reported.clone(), private.clone()];
    let keys = me.crypto.message_keys(&room, &events, &by_the_peer).await.unwrap();

    // The key of one message does not open the other one.
    let target = ReportTarget::Chat {
        room_id: room.clone(),
        user_id: theirs.user_id.clone(),
    };
    let encrypted = |event: &EventId, key: &MessageKey| Evidence::Encrypted {
        room_id: room.clone(),
        messages: vec![MessageKey {
            event_id: event.clone(),
            key: key.key.clone(),
        }],
    };
    let evidence = vec![
        encrypted(&reported, &keys[0]),
        direct(true, "在吗"),
        encrypted(&private, &keys[0]),
        direct(false, "别再找我了"),
    ];
    let receipt = server.submit_report(&report_of(&target, evidence)).await.unwrap();
    assert_eq!(kinds(&receipt.operators), [OperatorKind::OwnServer]);
    let found = [
        EvidenceResult::Verified,
        EvidenceResult::Unverified,
        EvidenceResult::Failed,
        EvidenceResult::Unverified,
    ];
    assert_eq!(receipt.evidence, found);
    let evidence = vec![encrypted(&private, &keys[1]), plain(&room, &[&reported])];
    let receipt = server.submit_report(&report_of(&target, evidence)).await.unwrap();
    assert_eq!(receipt.evidence, [EvidenceResult::Verified, EvidenceResult::Failed]);
}

pub async fn whoever_reported_sees_their_own<H: ServerHarness>(h: &H) {
    let (_, _, server) = somebody(h).await;
    let (_, _, another) = somebody(h).await;
    assert_eq!(server.own_reports(None).await.unwrap().unwrap().reports, []);
    let there = ReportTarget::Community(h.community_elsewhere("在别处").await);
    let community = server.create_community(&open_community(), "one").await.unwrap();
    let here = ReportTarget::Community(community);
    let earlier = server.submit_report(&report_of(&there, Vec::new())).await.unwrap();
    let not_theirs = NewReport {
        forward: false,
        ..report_of(&there, Vec::new())
    };
    let others = another.submit_report(&not_theirs).await.unwrap();
    // So that the server takes it later than the one before.
    h.pass(Duration::from_millis(10)).await;
    let later = NewReport {
        reason: ReportReason::Minors,
        ..report_of(&here, Vec::new())
    };
    let later = server.submit_report(&later).await.unwrap();

    let page = server.own_reports(None).await.unwrap().expect("the server tells");
    assert_eq!(page.next_cursor, None);
    let said = page.reports.iter();
    let said = said.map(|own| (&own.report_id, &own.target, own.reason, &own.operators, own.decision));
    let expected = [
        (&later.report_id, &here, ReportReason::Minors, &later.operators, None),
        (
            &earlier.report_id,
            &there,
            ReportReason::Harassment,
            &earlier.operators,
            None,
        ),
    ];
    assert_eq!(said.collect::<Vec<_>>(), expected);
    assert!(page.reports[1].at < page.reports[0].at);
    let theirs = another
        .own_reports(None)
        .await
        .unwrap()
        .expect("the server tells")
        .reports;
    let ids = theirs.iter().map(|own| &own.report_id).collect::<Vec<_>>();
    assert_eq!(ids, [&others.report_id]);
    assert_eq!(code(server.own_reports(Some("nowhere")).await), "M_INVALID_PARAM");
    // Nobody has decided about any of them.
    assert_eq!(server.standing().await.unwrap().report_decided, None);
}

pub async fn reports_need_a_login<H: ServerHarness>(h: &H) {
    let server = h.server();
    let target = ReportTarget::Community(CommunityRef {
        server_name: server.address().name.clone(),
        space_id: RoomId::new("!space"),
    });
    assert_eq!(code(server.report_operators(&target, true).await), NO_SESSION);
    let report = report_of(&target, Vec::new());
    assert_eq!(code(server.submit_report(&report).await), NO_SESSION);
    assert_eq!(code(server.own_reports(None).await), NO_SESSION);
}
