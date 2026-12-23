// SPDX-License-Identifier: AGPL-3.0-only

//! The transition secret of a key rotation against the C7 test vectors
//! (`contracts/testvectors/identity/own-chain.json`, `key_rotation`). The
//! statements in its chain are checked by WP4, against the same cases.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::Value;
use usir_types::canonical_json;
use usir_types::key_rotation::StoredTransition;

fn load() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contracts/testvectors/identity/own-chain.json"
    );
    serde_json::from_slice(&std::fs::read(path).expect("the test vectors")).expect("JSON")
}

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field].as_str().unwrap_or_else(|| panic!("{field} of {case}"))
}

/// The key as a transition secret holds it.
fn backup_key(hex: &str) -> String {
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex");
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(byte).collect();
    STANDARD_NO_PAD.encode(bytes)
}

#[test]
fn transition_secrets() {
    let data = load();
    let cases = data["key_rotation"].as_array().expect("cases");
    let mut read = 0;
    for case in cases {
        let (id, result, secret) = (text(case, "id"), text(case, "result"), text(case, "text"));
        let got = match (StoredTransition::read(secret.as_bytes()), result) {
            (StoredTransition::Malformed, "malformed") | (StoredTransition::Newer, "unsupported_version") => continue,
            (StoredTransition::Read(got), result) if !["malformed", "unsupported_version"].contains(&result) => got,
            (other, _) => panic!("{id}: {result} expected, not {other:?}"),
        };
        read += 1;

        // The chain goes to WP4 as it is, whatever comes of it there.
        let parsed = canonical_json::parse(secret).expect("canonical JSON");
        let object = parsed.as_object().expect("an object");
        assert_eq!(Some(got.chain()), object.get("chain"), "{id}");
        let backups: Vec<(&str, &str)> = got
            .backups()
            .iter()
            .map(|backup| (backup.version.as_str(), backup.key.as_str()))
            .collect();
        if result == "valid" {
            let expected: Vec<(&str, String)> = case["backups"]
                .as_array()
                .expect("backups")
                .iter()
                .map(|backup| (text(backup, "version"), backup_key(text(backup, "private_key_hex"))))
                .collect();
            let expected: Vec<(&str, &str)> = expected.iter().map(|(version, key)| (*version, &**key)).collect();
            assert_eq!(backups, expected, "{id}");
        }

        // Written again it reads back, and is canonical whatever it was.
        let written = got.to_text();
        assert_eq!(
            StoredTransition::read(written.as_bytes()),
            StoredTransition::Read(got),
            "{id}"
        );
        let canonical = parsed.to_canonical().expect("canonical JSON");
        assert_eq!(*written == canonical, id != "backup-key-padded", "{id}");
    }
    assert!(cases.len() >= 28 && read >= 10, "{read} of {} read", cases.len());
}
