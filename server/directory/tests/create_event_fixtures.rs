// SPDX-License-Identifier: AGPL-3.0-only

//! The room ID derivation and the create event check against events and room
//! IDs that Synapse itself produced (tests/fixtures/create_events.json).

use serde_json::Value;
use usir_directory::event::{CreateEventError, room_id_of_create_event, verify_create_event};

fn cases() -> Vec<Value> {
    let text = include_str!("fixtures/create_events.json");
    let doc: Value = serde_json::from_str(text).expect("fixture JSON");
    doc["cases"].as_array().expect("cases").clone()
}

#[test]
fn room_ids_match_synapse() {
    let cases = cases();
    assert!(cases.len() >= 5);
    for case in cases {
        let id = case["id"].as_str().expect("id");
        let event = case["event"].as_object().expect("event");
        let expected = case["room_id"].as_str().expect("room_id");
        assert_eq!(
            room_id_of_create_event(event).expect("canonical"),
            expected,
            "case {id}"
        );
        let server_name = case["server_name"].as_str().expect("server_name");
        assert_eq!(
            verify_create_event(server_name, expected, &case["event"]),
            Ok(()),
            "case {id}"
        );
    }
}

#[test]
fn fixtures_fail_for_other_servers_and_spaces() {
    for case in cases() {
        let id = case["id"].as_str().expect("id");
        let expected = case["room_id"].as_str().expect("room_id");
        assert_eq!(
            verify_create_event("evil.example", expected, &case["event"]),
            Err(CreateEventError::ForeignCreator),
            "case {id}"
        );
        let other = "!AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        let server_name = case["server_name"].as_str().expect("server_name");
        assert_eq!(
            verify_create_event(server_name, other, &case["event"]),
            Err(CreateEventError::HashMismatch),
            "case {id}"
        );
    }
}
