// SPDX-License-Identifier: AGPL-3.0-only

//! What the server says of the account itself, of its communities that are
//! being closed, and of its messages that the operator deleted.

use usir_types::server_api::standing::MAX_OPERATOR_MESSAGE;
use usir_types::server_api::{Closing, Deletion, Standing, Suspension};
use usir_types::{EventId, ReportReason, RoomId};

use super::*;

const SINCE: i64 = 1_766_000_000_000;
const UNTIL: i64 = 1_768_592_000_000;

/// What the app has of `standing`, the answer of a server.
async fn read_all(standing: Value) -> Result<Standing> {
    let server = TestServer::always(reply(200, standing)).await;
    let standing = server.api(Some("s3cret")).standing().await;
    assert_eq!(server.lines(), ["GET /_usir/client/v1/account/standing"]);
    let received = server.received();
    assert_eq!(received[0].authorization.as_deref(), Some("Bearer s3cret"));
    standing
}

/// What it has of the suspension in there.
async fn read(standing: Value) -> Result<Option<Suspension>> {
    read_all(standing).await.map(|standing| standing.suspension)
}

/// What the app has of the text of an operator.
async fn message(message: impl Into<Value>) -> Option<String> {
    let said = json!({ "since_ts": SINCE, "appeal_until_ts": UNTIL, "message": message.into() });
    let suspension = read(json!({ "v": 1, "suspension": said })).await.unwrap();
    suspension.expect("suspended").message
}

#[tokio::test]
async fn the_server_says_whether_the_account_is_suspended() {
    let said = json!({
        "since_ts": SINCE,
        "appeal_until_ts": UNTIL,
        "reason": "harassment",
        "message": "三次警告以后\n还在发",
        "of_a_later_version": true,
    });
    let full = Suspension {
        since: Timestamp::from_millis(SINCE),
        appeal_until: Timestamp::from_millis(UNTIL),
        reason: Some(ReportReason::Harassment),
        message: Some("三次警告以后\n还在发".to_owned()),
    };
    assert_eq!(
        read(json!({ "v": 1, "suspension": said })).await,
        Ok(Some(full.clone()))
    );

    let bare = json!({ "since_ts": SINCE, "appeal_until_ts": UNTIL });
    let nothing_told = Suspension {
        reason: None,
        message: None,
        ..full.clone()
    };
    assert_eq!(
        read(json!({ "v": 1, "suspension": bare })).await,
        Ok(Some(nothing_told))
    );

    // A rule that this version does not know is a rule all the same.
    let newer = json!({ "since_ts": SINCE, "appeal_until_ts": UNTIL, "reason": "gambling" });
    let other = Suspension {
        reason: Some(ReportReason::Other),
        message: None,
        ..full
    };
    assert_eq!(read(json!({ "v": 1, "suspension": newer })).await, Ok(Some(other)));

    assert_eq!(read(json!({ "v": 1 })).await, Ok(None));
    assert_eq!(read(json!({ "v": 1, "suspension": null })).await, Ok(None));
}

#[tokio::test]
async fn the_server_says_when_it_last_decided_about_a_report() {
    let decided = |at: i64| Standing {
        suspension: None,
        report_decided: Some(Timestamp::from_millis(at)),
    };
    assert_eq!(
        read_all(json!({ "v": 1, "report_decided_ts": SINCE })).await,
        Ok(decided(SINCE))
    );
    // Whether the account is suspended has nothing to do with that.
    let suspended = json!({ "since_ts": SINCE, "appeal_until_ts": UNTIL });
    let both = json!({ "v": 1, "suspension": suspended, "report_decided_ts": UNTIL });
    let both = read_all(both).await.unwrap();
    assert!(both.suspension.is_some());
    assert_eq!(both.report_decided, decided(UNTIL).report_decided);

    for nothing in [json!({ "v": 1 }), json!({ "v": 1, "report_decided_ts": null })] {
        assert_eq!(read_all(nothing).await, Ok(Standing::default()));
    }
    let never = read_all(json!({ "v": 1, "report_decided_ts": i64::MAX }))
        .await
        .unwrap();
    assert_eq!(never.report_decided, Some(Timestamp::LAST_DATE));
    assert_eq!(
        failure(read_all(json!({ "v": 1, "report_decided_ts": "today" })).await),
        unwell()
    );
}

/// The page shows the operator's words as they are, and the times as dates.
#[tokio::test]
async fn nothing_of_it_can_do_harm_on_the_page() {
    assert_eq!(
        message("a\u{202e}b\u{0}c\u{2066}d\u{7}e\tf\r\ng").await.unwrap(),
        "abcde\tf\ng"
    );
    let long = "字".repeat(MAX_OPERATOR_MESSAGE + 1);
    let kept = message(long).await.expect("a text");
    assert_eq!(kept.chars().count(), MAX_OPERATOR_MESSAGE);
    for nothing in ["", " \n\t", "\u{0}\u{202e}"] {
        assert_eq!(message(nothing).await, None, "{nothing:?}");
    }

    let never = json!({ "since_ts": i64::MIN, "appeal_until_ts": i64::MAX });
    let suspension = read(json!({ "v": 1, "suspension": never })).await.unwrap().unwrap();
    assert_eq!(suspension.since, Timestamp::UNIX_EPOCH);
    assert_eq!(suspension.appeal_until, Timestamp::LAST_DATE);
}

/// What cannot be read is no news, neither good nor bad.
#[tokio::test]
async fn an_answer_that_cannot_be_read_says_nothing() {
    for odd in [
        json!({ "v": 1, "suspension": true }),
        json!({ "v": 1, "suspension": {} }),
        json!({ "v": 1, "suspension": { "since_ts": SINCE } }),
        json!({ "v": 1, "suspension": { "since_ts": "today", "appeal_until_ts": UNTIL } }),
        json!({ "v": 1, "suspension": { "since_ts": SINCE, "appeal_until_ts": UNTIL, "message": 5 } }),
        json!([]),
        json!("ok"),
    ] {
        assert_eq!(failure(read(odd.clone()).await), unwell(), "{odd}");
    }
}

#[tokio::test]
async fn a_server_that_does_not_tell_knows_of_no_suspension() {
    let answered = async |reply: Reply| {
        let server = TestServer::always(reply).await;
        server.api(Some("s3cret")).standing().await
    };
    assert_eq!(answered(refusal(404, "M_UNRECOGNIZED")).await, Ok(Standing::default()));

    // Anything else is no answer: a page of somebody in between, a server
    // that is not well, a login that is over.
    assert_eq!(
        failure(answered(reply(404, "words of the server")).await),
        (ErrorKind::NotFound, M_UNKNOWN.to_owned())
    );
    assert_eq!(failure(answered(reply(502, "")).await), unwell());
    let over = (ErrorKind::Unauthorized, "M_UNKNOWN_TOKEN".to_owned());
    assert_eq!(failure(answered(refusal(401, "M_UNKNOWN_TOKEN")).await), over);

    let server = TestServer::always(reply(200, json!({ "v": 1 }))).await;
    let nobody = server.api(None).standing().await;
    assert_eq!(nobody, Err(UsirError::no_session()));
    assert_eq!(server.received().len(), 0);
}

/// Asks why the community of the account is being closed.
async fn why(reply: Reply) -> Result<Option<Closing>> {
    let server = TestServer::always(reply).await;
    let (api, space) = (server.api(Some("s3cret")), RoomId::new("!a/../b:example.org"));
    let closing = api.closing(&space).await;
    assert_eq!(
        server.lines(),
        ["GET /_usir/client/v1/communities/!a%2F..%2Fb:example.org/closure"]
    );
    assert_eq!(server.received()[0].authorization.as_deref(), Some("Bearer s3cret"));
    closing
}

#[tokio::test]
async fn the_server_says_why_a_community_is_being_closed() {
    let answer = |closure: Value| reply(200, json!({ "v": 1, "closure": closure }));
    let said = json!({
        "closed_ts": SINCE,
        "dissolves_ts": UNTIL,
        "reason": "scam",
        "message": "刷单的广告\r\n三次了\u{202e}",
        "of_a_later_version": true,
    });
    let full = Closing {
        since: Timestamp::from_millis(SINCE),
        reason: Some(ReportReason::Scam),
        message: Some("刷单的广告\n三次了".to_owned()),
    };
    assert_eq!(why(answer(said)).await, Ok(Some(full.clone())));

    let bare = json!({ "closed_ts": SINCE, "dissolves_ts": UNTIL });
    let nothing_told = Closing {
        reason: None,
        message: None,
        ..full.clone()
    };
    assert_eq!(why(answer(bare)).await, Ok(Some(nothing_told)));

    let newer = json!({ "closed_ts": SINCE, "dissolves_ts": UNTIL, "reason": "gambling", "message": " \n" });
    let other = Closing {
        reason: Some(ReportReason::Other),
        message: None,
        ..full
    };
    assert_eq!(why(answer(newer)).await, Ok(Some(other)));

    for odd in [json!({}), json!({ "dissolves_ts": UNTIL }), json!(true), json!(null)] {
        assert_eq!(failure(why(answer(odd.clone())).await), unwell(), "{odd}");
    }
}

/// The app goes by what the space of the community says.
#[tokio::test]
async fn a_server_may_have_nothing_to_say_about_a_closing() {
    for nothing in ["M_NOT_FOUND", "M_UNRECOGNIZED"] {
        assert_eq!(why(refusal(404, nothing)).await, Ok(None));
    }
    assert_eq!(
        failure(why(reply(404, "words of the server")).await),
        (ErrorKind::NotFound, M_UNKNOWN.to_owned())
    );
    assert_eq!(failure(why(reply(502, "")).await), unwell());

    let server = TestServer::always(reply(200, json!({}))).await;
    let nobody = server.api(None).closing(&RoomId::new("!a:example.org")).await;
    assert_eq!(nobody, Err(UsirError::no_session()));
    for id in ["", "!", "..", "books", "!a b", "!a?b", "!a#b"] {
        let refused = server.api(Some("s3cret")).closing(&RoomId::new(id)).await;
        assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput, "{id:?}");
    }
    assert_eq!(server.received().len(), 0);
}

/// Asks why the operator deleted a message of the account.
async fn why_deleted(reply: Reply) -> Result<Option<Deletion>> {
    let server = TestServer::always(reply).await;
    let (room, event) = (RoomId::new("!a/../b:example.org"), EventId::new("$c/../d"));
    let deletion = server.api(Some("s3cret")).deletion(&room, &event).await;
    assert_eq!(
        server.lines(),
        ["GET /_usir/client/v1/messages/!a%2F..%2Fb:example.org/$c%2F..%2Fd/deletion"]
    );
    assert_eq!(server.received()[0].authorization.as_deref(), Some("Bearer s3cret"));
    deletion
}

#[tokio::test]
async fn the_server_says_why_a_message_was_deleted() {
    let answer = |deletion: Value| reply(200, json!({ "v": 1, "deletion": deletion }));
    let said = json!({
        "deleted_ts": SINCE,
        "reason": "spam",
        "message": "同一条广告\r\n发了三遍\u{202e}",
        "of_a_later_version": true,
    });
    let full = Deletion {
        at: Timestamp::from_millis(SINCE),
        reason: Some(ReportReason::Spam),
        message: Some("同一条广告\n发了三遍".to_owned()),
    };
    assert_eq!(why_deleted(answer(said)).await, Ok(Some(full.clone())));

    let nothing_told = Deletion {
        reason: None,
        message: None,
        ..full.clone()
    };
    let bare = json!({ "deleted_ts": SINCE });
    assert_eq!(why_deleted(answer(bare)).await, Ok(Some(nothing_told)));

    let newer = json!({ "deleted_ts": SINCE, "reason": "gambling", "message": " \n" });
    let other = Deletion {
        reason: Some(ReportReason::Other),
        message: None,
        ..full
    };
    assert_eq!(why_deleted(answer(newer)).await, Ok(Some(other)));

    for odd in [json!({}), json!({ "reason": "spam" }), json!(true), json!(null)] {
        assert_eq!(failure(why_deleted(answer(odd.clone())).await), unwell(), "{odd}");
    }
}

/// That the operator deleted it, the app has from the channel.
#[tokio::test]
async fn a_server_may_have_nothing_to_say_about_a_deletion() {
    for nothing in ["M_NOT_FOUND", "M_UNRECOGNIZED"] {
        assert_eq!(why_deleted(refusal(404, nothing)).await, Ok(None));
    }
    assert_eq!(
        failure(why_deleted(reply(404, "words of the server")).await),
        (ErrorKind::NotFound, M_UNKNOWN.to_owned())
    );
    assert_eq!(failure(why_deleted(reply(502, "")).await), unwell());

    let server = TestServer::always(reply(200, json!({}))).await;
    let (room, event) = (RoomId::new("!a:example.org"), EventId::new("$b"));
    let nobody = server.api(None).deletion(&room, &event).await;
    assert_eq!(nobody, Err(UsirError::no_session()));
    let api = server.api(Some("s3cret"));
    for (room, event) in [
        ("a", "$b"),
        ("!a?b", "$b"),
        ("!a", ""),
        ("!a", "$"),
        ("!a", ".."),
        ("!a", "$b#c"),
    ] {
        let refused = api.deletion(&RoomId::new(room), &EventId::new(event)).await;
        assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput, "{room:?} {event:?}");
    }
    assert_eq!(server.received().len(), 0);
}
