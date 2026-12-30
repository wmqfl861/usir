// SPDX-License-Identifier: AGPL-3.0-only

//! The part of the suite about what a server keeps about an account.

use usir_types::RoomId;
use usir_types::matrix::KeyRule;

use super::communities::{channel, open_community, somebody};
use super::*;

/// What the server of `account` keeps about it: its pages put together.
async fn copy_of(account: &dyn ServerApi) -> Map<String, Value> {
    let mut copy = Map::new();
    let mut cursor = None;
    loop {
        let page = account.own_data(cursor.as_deref()).await.unwrap();
        let page = page.expect("the server tells");
        let is_alone = page.sections.len() == 1;
        for (name, section) in page.sections {
            match (copy.get_mut(&name), section) {
                (None, section) => drop(copy.insert(name, section)),
                // Only a list goes on, and nothing else comes with it.
                (Some(Value::Array(list)), Value::Array(more)) if is_alone => list.extend(more),
                _ => panic!("{name} twice"),
            }
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => return copy,
        }
    }
}

/// The rooms of a copy, and what its messages say.
fn told(copy: &Map<String, Value>) -> (Vec<RoomId>, Vec<&Value>) {
    let list = |name: &str| copy[name].as_array().expect("a list");
    let rooms = list("rooms").iter().map(|room| {
        assert_eq!(room["membership"], "join");
        RoomId::new(room["room_id"].as_str().expect("a room"))
    });
    let said = list("messages").iter().map(|message| &message["content"]["body"]);
    (rooms.collect(), said.collect())
}

pub async fn an_account_gets_what_the_server_keeps_about_it<H: ServerHarness>(h: &H) {
    let (owner, session, server) = somebody(h).await;
    let community = server.create_community(&open_community(), "request").await.unwrap();
    let general = channel(&owner, &community, "general").await;
    owner.matrix.set_key_rule(&general, KeyRule::Unencrypted).await.unwrap();
    for body in ["一", "二", "三"] {
        let content = json!({ "msgtype": "m.text", "body": body });
        let sent = owner.matrix.send_message(&general, "m.room.message", content);
        sent.await.unwrap();
    }

    let copy = copy_of(&*server).await;
    assert_eq!(copy["user_id"], json!(session.user_id));
    let (rooms, said) = told(&copy);
    assert!(rooms.contains(&community.space_id) && rooms.contains(&general));
    assert_eq!(said, ["三", "二", "一"]);

    let (_, somebody_else, another) = somebody(h).await;
    let copy = copy_of(&*another).await;
    assert_eq!(copy["user_id"], json!(somebody_else.user_id));
    assert_eq!(told(&copy), (Vec::new(), Vec::new()));

    assert_eq!(code(server.own_data(Some("nowhere")).await), M_INVALID_PARAM);
    assert_eq!(code(h.server().own_data(None).await), NO_SESSION);
}
