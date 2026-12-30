// SPDX-License-Identifier: AGPL-3.0-only

//! What the server keeps about the account.

use usir_types::server_api::OwnDataPage;

use super::*;

/// The first page of a server that always answers with `answer`.
async fn first(answer: Reply) -> Result<Option<OwnDataPage>> {
    let server = TestServer::always(answer).await;
    server.api(Some("s3cret")).own_data(None).await
}

#[tokio::test]
async fn a_page_has_what_the_server_says() {
    let said = json!({ "user_id": "@alice:example.org", "of_a_later_version": [{ "a": null }, 1.5] });
    let page = json!({ "v": 1, "data": said, "next_cursor": "a b/c" });
    let server = TestServer::always(reply(200, page)).await;
    let api = server.api(Some("s3cret"));
    let page = api.own_data(None).await.unwrap().unwrap();
    assert_eq!(Value::Object(page.sections), said);
    api.own_data(page.next_cursor.as_deref()).await.unwrap();
    let path = "GET /_usir/client/v1/account/data";
    assert_eq!(server.lines(), [path.to_owned(), format!("{path}?cursor=a+b%2Fc")]);
    assert_eq!(server.received()[0].authorization.as_deref(), Some("Bearer s3cret"));
}

/// A page has up to 1 MiB of messages.
#[tokio::test]
async fn a_page_can_be_long() {
    let said = |bytes: usize| json!({ "v": 1, "data": { "messages": ["x".repeat(bytes)] } });
    let page = first(reply(200, said(2 * 1024 * 1024))).await.unwrap().unwrap();
    assert_eq!((page.sections.len(), page.next_cursor), (1, None));
    let too_long = first(reply(200, said(17 * 1024 * 1024))).await.unwrap_err();
    assert_eq!(too_long.kind, ErrorKind::Unavailable);
}

#[tokio::test]
async fn an_older_server_does_not_tell() {
    assert_eq!(
        first(reply(404, json!({ "errcode": "M_UNRECOGNIZED" }))).await,
        Ok(None)
    );
    let refused = first(reply(
        429,
        json!({ "errcode": "M_LIMIT_EXCEEDED", "retry_after_ms": 1500 }),
    ))
    .await;
    assert_eq!(refused.unwrap_err().retry_after_ms, Some(1500));
    let odd = first(reply(200, json!({ "v": 1, "data": [] }))).await;
    assert_eq!(odd.unwrap_err().kind, ErrorKind::Unavailable);
}

/// Neither goes into a log.
#[tokio::test]
async fn a_page_hides_what_is_on_it() {
    let page = json!({ "v": 1, "data": { "profile": { "name": "小明" } }, "next_cursor": "c2VjcmV0" });
    let page = first(reply(200, page)).await.unwrap().unwrap();
    assert_eq!(format!("{page:?}"), "OwnDataPage { sections: [\"profile\"], .. }");
}

#[tokio::test]
async fn it_needs_a_login() {
    let server = TestServer::always(reply(200, json!({}))).await;
    let refused = server.api(None).own_data(None).await;
    assert_eq!(refused.unwrap_err(), UsirError::no_session());
    assert_eq!(server.lines(), [""; 0]);
}
