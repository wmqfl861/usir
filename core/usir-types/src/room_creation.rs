// SPDX-License-Identifier: AGPL-3.0-only

//! What the ID of a room proves about its creation.
//!
//! From room version 12 on, the ID of a room is the hash of its creation
//! event, `m.room.create` (MSC4291). Clients see three fields of that event,
//! the sender, the content and the time; the others are the same for every
//! room, or follow from these. So a client can compute the ID again, and when
//! it comes out the same, the room was created by that account with that
//! content. Nobody can change either later, and no server can tell another
//! story about them.
//!
//! That is all it proves. Clients do not see the signature of the event, so
//! a server can write a creation event in the name of any account and compute
//! an ID for it, of a room that never existed. It cannot do that for the ID
//! of an existing room. Whoever relies on the creator therefore needs the ID
//! from somewhere else than the server that shows the room, such as an
//! invite link, or its own records; or it compares the creation with
//! that of a room it knows that way, as for a channel and the space of its
//! community (`org.usir.origin` in the content of both).
//!
//! The real client and the fake share this. `server/directory` computes the
//! same for the directory of communities.

use std::collections::BTreeSet;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::canonical_json;
use crate::{EventId, RoomId, Timestamp, UserId};

/// The room version whose IDs [`RoomCreation`] knows how to compute, as
/// `room_version` names it in the content of the creation event. An earlier
/// one has IDs that prove nothing; how a later one makes them is not known
/// yet.
pub const PROVABLE_VERSION: &str = "12";

/// How a room was created, as its ID proves it
/// ([`crate::MatrixGateway::room_creation`]). See the [module](self) for what
/// it does not prove.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomCreation {
    /// The account that created the room.
    pub creator: UserId,
    /// The content of the creation event, with every field that was given to
    /// it, such as `org.usir.origin`.
    pub content: Value,
}

impl RoomCreation {
    /// The creation of `room`, if its ID is that of a creation event with
    /// this sender, time and content; `None` otherwise, and for every room
    /// whose version is not [`PROVABLE_VERSION`].
    pub fn proven(room: &RoomId, sender: &UserId, origin_server_ts: Timestamp, content: &Value) -> Option<Self> {
        (created_room_id(sender, origin_server_ts, content)? == *room).then(|| Self {
            creator: sender.clone(),
            content: content.clone(),
        })
    }

    /// [`Self::proven`] for the creation event as a server shows it to a
    /// member of the room. Not for the one that comes with an invite, which
    /// has no time.
    pub fn from_event(room: &RoomId, event: &Value) -> Option<Self> {
        let sender = UserId::new(event["sender"].as_str()?);
        let origin_server_ts = Timestamp::from_millis(event["origin_server_ts"].as_i64()?);
        Self::proven(room, &sender, origin_server_ts, &event["content"])
    }

    /// The accounts that no power level of the room can limit: the one that
    /// created it, and the `additional_creators` it named.
    pub fn creators(&self) -> BTreeSet<UserId> {
        let additional = self.content["additional_creators"].as_array();
        let additional = additional.into_iter().flatten().filter_map(Value::as_str);
        additional.map(UserId::new).chain([self.creator.clone()]).collect()
    }
}

/// The ID of the room that a creation event with this sender, time and
/// content creates; `None` when its `room_version` is not
/// [`PROVABLE_VERSION`], or when no event can have this content.
pub fn created_room_id(sender: &UserId, origin_server_ts: Timestamp, content: &Value) -> Option<RoomId> {
    if content["room_version"].as_str() != Some(PROVABLE_VERSION) {
        return None;
    }
    let mut event = json!({
        "type": "m.room.create",
        "state_key": "",
        "sender": sender.as_str(),
        "origin_server_ts": origin_server_ts.as_millis(),
        "content": content,
        "auth_events": [],
        "prev_events": [],
        "depth": 1,
    });
    // The hash of the content covers the whole event but itself. The one
    // that is the ID covers this one too, and leaves out what redacting the
    // event would: nothing, in this version.
    event["hashes"] = json!({ "sha256": STANDARD_NO_PAD.encode(hash(&event)?) });
    Some(RoomId::new(format!("!{}", URL_SAFE_NO_PAD.encode(hash(&event)?))))
}

/// Whether the ID of `room` is a hash, as from room version 12 on: earlier
/// IDs end in the name of a server.
pub fn is_hash(room: &RoomId) -> bool {
    !room.as_str().contains(':')
}

/// The ID of the event that created `room`, which is the same hash; `None`
/// when the ID of the room is none ([`is_hash`]).
pub fn creation_event(room: &RoomId) -> Option<EventId> {
    let hash = room.as_str().strip_prefix('!').filter(|_| is_hash(room))?;
    Some(EventId::new(format!("${hash}")))
}

fn hash(event: &Value) -> Option<[u8; 32]> {
    let canonical = canonical_json::Value::from_json(event)?.to_canonical().ok()?;
    Some(Sha256::digest(canonical).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creation events with the IDs that Synapse 1.167 computes for them
    /// (`make_event_from_dict` and `room_id` of a version 12 event).
    fn vectors() -> [(Value, &'static str); 3] {
        let service = "@usir-service:hs1.usir.test";
        [
            (
                json!({
                    "sender": service,
                    "origin_server_ts": 1_765_900_000_000_i64,
                    "content": {
                        "room_version": "12",
                        "type": "m.space",
                        "org.usir.origin": { "v": 1, "encrypted": true },
                    },
                }),
                "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM",
            ),
            (
                json!({
                    "sender": service,
                    "origin_server_ts": 1_765_900_001_500_i64,
                    "content": {
                        "room_version": "12",
                        "org.usir.origin": {
                            "v": 1,
                            "space_id": "!WseWns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM",
                            "key": "general",
                            "kind": "chat",
                            "encrypted": true,
                        },
                    },
                }),
                "!nc2rG0NAMdeE36Z5Yuco0652KPX44ipKF0KPr-u2FnE",
            ),
            // Everything canonical JSON has a rule for.
            (
                json!({
                    "sender": "@alice:hs2.usir.test",
                    "origin_server_ts": 1_765_900_000_000_i64,
                    "content": {
                        "room_version": "12",
                        "m.federate": true,
                        "additional_creators": ["@owner:hs1.usir.test", "@owner:hs2.usir.test"],
                        "org.usir.note": "中文 😀 \u{2028} \u{7f} \u{1} \" \\ \n",
                        "n": [0, -9_007_199_254_740_991_i64, 9_007_199_254_740_991_i64, null, false, {}],
                    },
                }),
                "!AIhupsPu-3uczvYLKFPYh3SgCCpqWaBP-fh_oNYG_UM",
            ),
        ]
    }

    #[test]
    fn ids_prove_who_created_a_room_and_how() {
        for (event, id) in vectors() {
            let room = RoomId::new(id);
            let creation = RoomCreation::from_event(&room, &event).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(creation.creator.as_str(), event["sender"]);
            assert_eq!(creation.content, event["content"]);
            assert!(is_hash(&room));
            let event_id = creation_event(&room).unwrap();
            assert_eq!(event_id.as_str().strip_prefix('$'), id.strip_prefix('!'));

            // What else a server shows with the event does not matter.
            let mut shown = event.clone();
            shown["event_id"] = json!("$anything");
            shown["unsigned"] = json!({ "age": 5 });
            assert_eq!(RoomCreation::from_event(&room, &shown), Some(creation));
        }
    }

    #[test]
    fn another_story_about_a_room_is_not_proven() {
        for (event, id) in vectors() {
            let room = RoomId::new(id);
            let changed = |change: &dyn Fn(&mut Value)| {
                let mut event = event.clone();
                change(&mut event);
                RoomCreation::from_event(&room, &event)
            };
            assert_eq!(changed(&|e| e["sender"] = json!("@mallory:hs1.usir.test")), None);
            assert_eq!(changed(&|e| e["origin_server_ts"] = json!(1_765_900_000_001_i64)), None);
            assert_eq!(changed(&|e| e["content"]["org.usir.origin"] = json!({ "v": 1 })), None);
            assert_eq!(changed(&|e| e["content"]["predecessor"] = Value::Null), None);
            // The stripped event of an invite has no time.
            assert_eq!(
                changed(&|e| _ = e.as_object_mut().unwrap().remove("origin_server_ts")),
                None
            );
            let other = RoomId::new("!AAAAns9kMFq1CoeDP0BylFn_9eF0BArZor7qWoFGUuM");
            assert_eq!(RoomCreation::from_event(&other, &event), None);
        }
    }

    #[test]
    fn other_versions_and_impossible_contents_have_no_id() {
        let sender = UserId::new("@a:s");
        let id = |content: Value| created_room_id(&sender, Timestamp::from_millis(1), &content);
        assert!(id(json!({ "room_version": "12" })).is_some());
        for content in [
            json!({ "room_version": "11" }),
            json!({ "room_version": "13" }),
            json!({ "room_version": 12 }),
            json!({}),
            Value::Null,
            json!({ "room_version": "12", "n": 1.5 }),
            json!({ "room_version": "12", "n": 9_007_199_254_740_992_i64 }),
        ] {
            assert_eq!(id(content.clone()), None, "{content}");
        }
        let earlier = RoomId::new("!room:hs1.usir.test");
        assert!(!is_hash(&earlier));
        assert_eq!(creation_event(&earlier), None);
    }

    #[test]
    fn creators_are_the_sender_and_those_it_named() {
        let creators = |additional: Value| {
            let content = json!({ "room_version": "12", "additional_creators": additional });
            let creation = RoomCreation {
                creator: UserId::new("@service:s"),
                content,
            };
            creation.creators().iter().map(ToString::to_string).collect::<Vec<_>>()
        };
        assert_eq!(creators(json!(["@b:s", "@a:s", 7])), ["@a:s", "@b:s", "@service:s"]);
        for none in [json!([]), json!("@a:s"), Value::Null] {
            assert_eq!(creators(none), ["@service:s"]);
        }
    }
}
