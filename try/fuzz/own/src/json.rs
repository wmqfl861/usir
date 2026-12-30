#![no_main]
//! The contents of events: any server can write anything into them.
use libfuzzer_sys::fuzz_target;
use usir_community::events as community;
use usir_types::RoomId;

fuzz_target!(|data: &[u8]| {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) else { return };
    let _ = community::parse_settings(&v);
    let _ = community::parse_roles(&v);
    let _ = community::parse_channels(&v);
    let _ = community::parse_status(&v);
    let _ = community::parse_mute(&v);
    let _ = community::parse_mute_all(&v);
    let _ = community::parse_dissolved(&v);
    let _ = community::parse_frozen(&v);
    let _ = community::parse_listing(&v);
    let _ = community::parse_join_question(&v);
    let _ = community::parse_channel_marker(&v);
    let _ = community::parse_origin(&v);
    let _ = community::parse_profile(&v);
    let _ = community::parse_own_picture(&v);
    let _ = community::parse_application_closed(&v);
    let _ = community::parse_report(&v);
    let _ = community::parse_report_ack(&v);
    let _ = community::parse_cause(&v);
    let _ = community::parse_join_undone(&v);
    let _ = usir_types::content::files_of(&v);
    let _ = usir_types::content::role_of(&v);
    let _ = usir_types::content::is_shown_image(&v);
    let _ = usir_types::content::is_voice(&v);
    if let Some(kind) = v["type"].as_str() {
        let _ = usir_types::signaling::Signal::from_content(kind, &v["content"]);
    }
    if let Some(c) = usir_types::room_creation::RoomCreation::from_event(&RoomId::new("!a:b"), &v) {
        let _ = format!("{c:?}");
    }
    let _ = usir_types::key_rotation::StoredTransition::read(data);
});
