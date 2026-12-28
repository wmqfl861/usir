// SPDX-License-Identifier: AGPL-3.0-only

//! The C7 test vectors of `contracts/testvectors/`: account IDs, canonical
//! JSON, signatures, OIDC nonces, and WP4's identity formats, links,
//! encrypted records and what two phones say face to face. Every case of every file these formats cover runs
//! here, so Rust gives the same answers as the Python reference
//! implementation, the server modules and the website.

use std::collections::BTreeSet;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use common::{bytes_of, cases, hex, id, load, text, to_hex};
use hkdf::Hkdf;
use serde_json::Value as Json;
use sha2::{Digest as _, Sha256};
use usir_security::account_id::{self, AccountKind};
use usir_security::backup::files::{FileItem, Unproven};
use usir_security::backup::import::Imported;
use usir_security::canonical_json::{self, Value};
use usir_security::declaration::{self, ChainComparison};
use usir_security::key_reauth::{self, ReauthPurpose};
use usir_security::links::{Link, MigrationCode, OidcOutcome, Site};
use usir_security::migration::frame::{Frame, StopReason};
use usir_security::migration::hello::{Expected, ExpectedDevice, Hello, Role};
use usir_security::migration::{digits, hello};
use usir_security::mnemonic::{self, Language};
use usir_security::own_chain::{self, OwnChain};
use usir_security::record_key::BoundRecordKey;
use usir_security::sealed::{self, RecordKey};
use usir_security::seed::IdentitySeed;
use usir_security::{b64, key_login, oidc_nonce, rotation_proof, signing};
use usir_types::archive::{ConversationKind, FileRole};
use usir_types::time::Timestamp;
use usir_types::{ConversationId, DeviceId, EventId, MessageId, Rng, UserId};

mod common;

fn key32(text: &str) -> [u8; 32] {
    b64::decode_array(text).unwrap_or_else(|| panic!("not a key: {text}"))
}

fn seed(case: &Json) -> IdentitySeed {
    IdentitySeed::from_bytes(hex(text(case, "seed_hex")).try_into().unwrap())
}

/// A JSON value of a vector file as our own value, through its text.
fn value(json: &Json) -> Value {
    canonical_json::parse(&serde_json::to_string(json).unwrap()).unwrap()
}

/// A JSON value of a vector file as our own value, built directly: integers
/// out of range stay in it, so the verifiers see them. Vectors with floats
/// are JSON text (`texts`), never values.
fn built(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Integer(n.as_i64().unwrap_or_else(|| panic!("not an i64: {n}"))),
        Json::String(s) => Value::String(s.clone()),
        Json::Array(items) => Value::Array(items.iter().map(built).collect()),
        Json::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), built(v))).collect()),
    }
}

fn result_of<E>(got: Result<impl Sized, E>, code: impl Fn(E) -> &'static str) -> &'static str {
    got.err().map_or("valid", code)
}

// ---------------------------------------------------------------------------
// account-id/

#[test]
fn regular_account_ids() {
    let data = load("account-id/regular.json");
    for case in cases(&data, "derive") {
        let random: [u8; 10] = hex(text(case, "random_hex")).try_into().unwrap();
        let localpart = account_id::regular_localpart(&random);
        assert_eq!(localpart, text(case, "localpart"), "{}", id(case));
        let user_id = account_id::user_id(&localpart, text(case, "server_name")).unwrap();
        assert_eq!(user_id, text(case, "user_id"), "{}", id(case));
    }
}

#[test]
fn key_account_ids() {
    let data = load("account-id/key.json");
    for case in cases(&data, "derive") {
        let root = key32(text(case, "root_public_key"));
        let preimage = [account_id::KEY_ID_LABEL, &root].concat();
        assert_eq!(to_hex(&preimage), text(case, "preimage_hex"), "{}", id(case));
        assert_eq!(
            to_hex(&Sha256::digest(&preimage)[..20]),
            text(case, "digest20_hex"),
            "{}",
            id(case)
        );
        let localpart = account_id::key_localpart(&root);
        assert_eq!(localpart, text(case, "localpart"), "{}", id(case));
        assert_eq!(
            account_id::user_id(&localpart, text(case, "server_name")).unwrap(),
            text(case, "user_id")
        );
    }
}

#[test]
fn account_id_parsing() {
    for file in ["account-id/regular.json", "account-id/key.json"] {
        let data = load(file);
        for case in cases(&data, "parse") {
            let got = account_id::parse(text(case, "input"));
            match case.get("error") {
                Some(error) => assert_eq!(got.err().map(|e| e.code()), error.as_str(), "{file} {}", id(case)),
                None => {
                    let parsed = got.unwrap_or_else(|e| panic!("{file} {}: {e}", id(case)));
                    let kind = match parsed.kind {
                        AccountKind::Regular => "regular",
                        AccountKind::Key => "key",
                    };
                    let result = &case["result"];
                    assert_eq!(kind, text(result, "kind"), "{}", id(case));
                    assert_eq!(parsed.id_part, text(result, "id_part"), "{}", id(case));
                    assert_eq!(parsed.server_name, text(result, "server_name"), "{}", id(case));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// signing/

#[test]
fn canonical_json_cases() {
    let data = load("signing/canonical-json.json");
    for case in cases(&data, "cases") {
        let got = canonical_json::parse(text(case, "input")).and_then(|v| v.to_canonical());
        match case.get("error") {
            Some(error) => assert_eq!(got.err().map(|e| e.code()), error.as_str(), "{}", id(case)),
            None => {
                let canonical = got.unwrap_or_else(|e| panic!("{}: {e}", id(case)));
                assert_eq!(canonical, text(case, "canonical"), "{}", id(case));
                assert_eq!(
                    to_hex(canonical.as_bytes()),
                    text(case, "canonical_hex"),
                    "{}",
                    id(case)
                );
            }
        }
    }
}

fn signing_keys(data: &Json) -> Vec<(String, ed25519_dalek::SigningKey)> {
    cases(data, "keys")
        .iter()
        .map(|k| {
            let key = ed25519_dalek::SigningKey::from_bytes(&key32(text(k, "seed")));
            assert_eq!(b64::encode(&key.verifying_key().to_bytes()), text(k, "public_key"));
            (id(k).to_owned(), key)
        })
        .collect()
}

#[test]
fn ed25519_known_answers_and_signing() {
    use ed25519_dalek::Signer as _;
    let data = load("signing/ed25519.json");
    let keys = signing_keys(&data);
    let key = |name: &str| &keys.iter().find(|(n, _)| n == name).unwrap().1;
    for case in cases(&data, "ed25519_known_answer") {
        let signature = key(text(case, "key")).sign(&hex(text(case, "message_hex")));
        assert_eq!(
            to_hex(&signature.to_bytes()),
            text(case, "signature_hex"),
            "{}",
            id(case)
        );
    }
    for case in cases(&data, "sign") {
        let Value::Object(mut object) = value(&case["object"]) else {
            panic!("{}", id(case))
        };
        let input = signing::signing_input(&object).unwrap();
        assert_eq!(
            String::from_utf8(input).unwrap(),
            text(case, "signing_input"),
            "{}",
            id(case)
        );
        signing::sign(&mut object, key(text(case, "key"))).unwrap();
        assert_eq!(Value::Object(object), value(&case["signed"]), "{}", id(case));
    }
}

#[test]
fn signature_verification() {
    let data = load("signing/ed25519.json");
    for case in cases(&data, "verify") {
        let parsed = match case.get("input") {
            Some(input) => canonical_json::parse(input.as_str().unwrap()),
            None => Ok(value(&case["object"])),
        };
        let result = parsed
            .map_err(|e| e.code())
            .and_then(|v| {
                signing::verify(&v, text(case, "expected_ctx"), &key32(text(case, "public_key"))).map_err(|e| e.code())
            })
            .err()
            .unwrap_or("valid");
        assert_eq!(result, text(case, "result"), "{}", id(case));
    }
}

// ---------------------------------------------------------------------------
// identity/

fn language(name: &str) -> Language {
    match name {
        "english" => Language::English,
        "chinese_simplified" => Language::ChineseSimplified,
        other => panic!("unknown language {other}"),
    }
}

#[test]
fn word_lists_are_the_ones_listed() {
    let data = load("identity/mnemonic.json");
    for list in cases(&data, "wordlists") {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(text(list, "file"));
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(to_hex(&Sha256::digest(&bytes)), text(list, "sha256"));
        let words: Vec<&str> = std::str::from_utf8(&bytes).unwrap().lines().collect();
        assert_eq!(words, language(text(list, "language")).words());
    }
}

#[test]
fn mnemonic_encoding() {
    let data = load("identity/mnemonic.json");
    for case in cases(&data, "encode") {
        let seed = seed(case);
        assert_eq!(
            mnemonic::to_text(&seed, Language::English).as_str(),
            text(case, "english"),
            "{}",
            id(case)
        );
        let chinese = mnemonic::to_text(&seed, Language::ChineseSimplified);
        assert_eq!(chinese.as_str(), text(case, "chinese_simplified"), "{}", id(case));
        let words = mnemonic::words(&seed, Language::English);
        assert_eq!(words.join(" "), text(case, "english"), "{}", id(case));
    }
}

#[test]
fn mnemonic_parsing() {
    let data = load("identity/mnemonic.json");
    for case in cases(&data, "parse") {
        let got = mnemonic::parse(text(case, "input"));
        match case.get("error") {
            Some(error) => assert_eq!(got.err().map(|e| e.code()), error.as_str(), "{}", id(case)),
            None => {
                let (lang, seed) = got.unwrap_or_else(|e| panic!("{}: {e}", id(case)));
                assert_eq!(lang.name(), text(case, "language"), "{}", id(case));
                assert_eq!(to_hex(seed.expose()), text(case, "seed_hex"), "{}", id(case));
            }
        }
    }
}

#[test]
fn key_derivation() {
    let data = load("identity/derive.json");
    assert_eq!(
        text(&data["labels"], "identity").as_bytes(),
        usir_security::seed::IDENTITY_LABEL
    );
    assert_eq!(
        text(&data["labels"], "recovery").as_bytes(),
        usir_security::seed::RECOVERY_LABEL
    );
    for case in cases(&data, "derive") {
        let seed = seed(case);
        assert_eq!(
            mnemonic::to_text(&seed, Language::English).as_str(),
            text(case, "english"),
            "{}",
            id(case)
        );
        let (prk, hkdf) = Hkdf::<Sha256>::extract(None, seed.expose());
        assert_eq!(to_hex(&prk), text(case, "prk_hex"), "{}", id(case));
        // The private key stays inside the crate: check the derived bytes here,
        // then that the crate's key is the one they make.
        let mut private_key = [0u8; 32];
        hkdf.expand(usir_security::seed::IDENTITY_LABEL, &mut private_key)
            .unwrap();
        assert_eq!(
            to_hex(&private_key),
            text(case, "identity_private_key_hex"),
            "{}",
            id(case)
        );
        let key = seed.identity_key();
        let public_key = ed25519_dalek::SigningKey::from_bytes(&private_key)
            .verifying_key()
            .to_bytes();
        assert_eq!(key.public_key(), public_key, "{}", id(case));
        assert_eq!(
            b64::encode(&key.public_key()),
            text(case, "identity_public_key"),
            "{}",
            id(case)
        );
        let user_id = account_id::user_id(&account_id::key_localpart(&key.public_key()), "hs1.usir.test").unwrap();
        assert_eq!(user_id, text(case, "user_id"), "{}", id(case));
        let passphrase = seed.recovery_passphrase();
        assert_eq!(passphrase.as_str(), text(case, "recovery_passphrase"), "{}", id(case));
        assert_eq!(
            to_hex(&b64::decode(&passphrase).unwrap()),
            text(case, "recovery_hex"),
            "{}",
            id(case)
        );
    }
}

#[test]
fn declaration_keys_derive_from_their_seeds() {
    let data = load("identity/declarations.json");
    for key in cases(&data, "keys") {
        let seed = seed(key);
        assert_eq!(
            mnemonic::to_text(&seed, Language::English).as_str(),
            text(key, "english")
        );
        assert_eq!(b64::encode(&seed.identity_key().public_key()), text(key, "public_key"));
    }
}

#[test]
fn declaration_verification() {
    for file in ["identity/declarations.json", "identity/chain-limit.json"] {
        let data = load(file);
        for case in cases(&data, "verify") {
            let decl = built(&case["declaration"]);
            let got = declaration::verify_declaration(
                &decl,
                text(case, "expected_user_id"),
                &key32(text(case, "actual_master_key")),
            );
            match got {
                Ok(verified) => {
                    assert_eq!(text(case, "result"), "valid", "{file} {}", id(case));
                    let object = decl.as_object().unwrap();
                    let current = object["current_key"].as_str().unwrap();
                    assert_eq!(b64::encode(&verified.current_key()), current, "{}", id(case));
                    let chain_len = object["chain"].as_array().unwrap().len();
                    assert_eq!(verified.keys.len(), chain_len + 1, "{}", id(case));
                }
                Err(error) => assert_eq!(error.code(), text(case, "result"), "{file} {}", id(case)),
            }
        }
    }
}

#[test]
fn declarations_read_from_their_text() {
    let data = load("identity/declarations.json");
    for case in cases(&data, "texts") {
        let got = declaration::verify_declaration_text(
            text(case, "text"),
            text(case, "expected_user_id"),
            &key32(text(case, "actual_master_key")),
        );
        assert_eq!(result_of(got, |e| e.code()), text(case, "result"), "{}", id(case));
    }
}

#[test]
fn rotation_verification() {
    let data = load("identity/declarations.json");
    for case in cases(&data, "rotations") {
        let result = result_of(declaration::verify_rotation(&built(&case["statement"])), |e| e.code());
        assert_eq!(result, text(case, "result"), "{}", id(case));
    }
}

#[test]
fn chain_comparison() {
    let data = load("identity/declarations.json");
    let keys = |json: &Json| {
        json.as_array()
            .unwrap()
            .iter()
            .map(|k| key32(k.as_str().unwrap()))
            .collect::<Vec<_>>()
    };
    for case in cases(&data, "chain_compare") {
        let known = (!case["known"].is_null()).then(|| keys(&case["known"]));
        let result: ChainComparison = declaration::compare_chains(known.as_deref(), &keys(&case["seen"]));
        assert_eq!(result.code(), text(case, "result"), "{}", id(case));
    }
}

#[test]
fn rotations_and_declarations_are_signed_like_the_vectors() {
    // Ed25519 is deterministic, so building the valid cases again gives the same bytes.
    let data = load("identity/declarations.json");
    let named = |name: &str| {
        let key = cases(&data, "keys").iter().find(|k| id(k) == name).unwrap();
        seed(key).identity_key()
    };
    let (root, second) = (named("alice root"), named("alice second"));
    let case = cases(&data, "verify").iter().find(|c| id(c) == "one-rotation").unwrap();
    let expected = value(&case["declaration"]);
    let object = expected.as_object().unwrap();
    let chain = object["chain"].as_array().unwrap();
    let ts = |v: &Value| Timestamp::from_millis(v.as_object().unwrap()["ts"].as_integer().unwrap());
    // Any time of the day gives its midnight.
    let later = Timestamp::from_millis(ts(&chain[0]).as_millis() + 86_399_999);
    let rotation = declaration::rotation_statement(&root, &second.public_key(), later).unwrap();
    assert_eq!(rotation, chain[0]);
    let master_key = key32(object["cross_signing_master_key"].as_str().unwrap());
    let master = master_signing_key(&data, "alice cross-signing master");
    let built = declaration::declaration(
        &second,
        &root.public_key(),
        vec![rotation.clone()],
        "hs1.usir.test",
        &master,
        &master_key,
        ts(&expected),
    )
    .unwrap();
    assert_eq!(built, expected);
    // Another master key than the account's is refused before anything is signed.
    let other = master_signing_key(&data, "other cross-signing master");
    assert_eq!(
        declaration::declaration(
            &second,
            &root.public_key(),
            vec![rotation],
            "hs1.usir.test",
            &other,
            &master_key,
            ts(&expected)
        ),
        Err(declaration::WriteError::Invalid(
            declaration::DeclarationError::MasterKeyMismatch
        ))
    );
}

fn master_signing_key(data: &Json, name: &str) -> declaration::MasterSigningKey {
    let key = cases(data, "master_keys").iter().find(|k| id(k) == name).unwrap();
    declaration::MasterSigningKey::from_secret(text(key, "secret")).unwrap()
}

#[test]
fn master_keys_read_from_secret_storage() {
    let data = load("identity/declarations.json");
    assert_eq!(cases(&data, "master_keys").len(), 2);
    for key in cases(&data, "master_keys") {
        let master = master_signing_key(&data, id(key));
        assert_eq!(
            b64::encode(&master.public_key()),
            text(key, "public_key"),
            "{}",
            id(key)
        );
    }
}

#[test]
fn key_login_signatures() {
    let data = load("identity/key-login.json");
    let key = seed(&data["key"]).identity_key();
    assert_eq!(b64::encode(&key.public_key()), text(&data["key"], "public_key"));
    for case in cases(&data, "cases") {
        let challenge = key32(text(case, "challenge"));
        let now = Timestamp::from_millis(case["now_ms"].as_i64().unwrap());
        let signature = built(&case["signature"]);
        let result = key_login::verify_key_login(
            &signature,
            &key32(text(case, "public_key")),
            text(case, "server_name"),
            &challenge,
            now,
        );
        assert_eq!(result_of(result, |e| e.code()), text(case, "result"), "{}", id(case));
        if id(case) == "login" {
            assert_eq!(
                key_login::key_login(&key, text(case, "server_name"), &challenge, now).unwrap(),
                signature
            );
        }
    }
    for case in cases(&data, "texts") {
        let result = key_login::verify_key_login_text(
            text(case, "text"),
            &key32(text(case, "public_key")),
            text(case, "server_name"),
            &key32(text(case, "challenge")),
            Timestamp::from_millis(case["now_ms"].as_i64().unwrap()),
        );
        assert_eq!(result_of(result, |e| e.code()), text(case, "result"), "{}", id(case));
    }
}

fn purpose(name: &str) -> ReauthPurpose {
    ReauthPurpose::parse(name).unwrap_or_else(|| panic!("unknown purpose {name}"))
}

#[test]
fn key_reauth_signatures() {
    let data = load("identity/key-reauth.json");
    let key = seed(&data["key"]).identity_key();
    assert_eq!(b64::encode(&key.public_key()), text(&data["key"], "public_key"));
    let mut built_valid = 0;
    for case in cases(&data, "cases") {
        let reauth_id = key32(text(case, "reauth_id"));
        let now = Timestamp::from_millis(case["now_ms"].as_i64().unwrap());
        let signature = built(&case["signature"]);
        let expected = purpose(text(case, "purpose"));
        let result = key_reauth::verify_key_reauth(
            &signature,
            &key32(text(case, "public_key")),
            text(case, "server_name"),
            &reauth_id,
            expected,
            now,
        );
        assert_eq!(result_of(result, |e| e.code()), text(case, "result"), "{}", id(case));
        if ["deactivate", "matrix-uia"].contains(&id(case)) {
            let ts = Timestamp::from_millis(signature.as_object().unwrap()["ts"].as_integer().unwrap());
            let made = key_reauth::key_reauth(&key, text(case, "server_name"), &reauth_id, expected, ts).unwrap();
            assert_eq!(made, signature, "{}", id(case));
            built_valid += 1;
        }
    }
    assert_eq!(built_valid, 2);
    for case in cases(&data, "texts") {
        let result = key_reauth::verify_key_reauth_text(
            text(case, "text"),
            &key32(text(case, "public_key")),
            text(case, "server_name"),
            &key32(text(case, "reauth_id")),
            purpose(text(case, "purpose")),
            Timestamp::from_millis(case["now_ms"].as_i64().unwrap()),
        );
        assert_eq!(result_of(result, |e| e.code()), text(case, "result"), "{}", id(case));
    }
}

#[test]
fn rotation_proofs() {
    let data = load("identity/rotation-proof.json");
    let named = |name: &str| {
        let key = cases(&data, "keys").iter().find(|k| id(k) == name).unwrap();
        assert_eq!(
            b64::encode(&seed(key).identity_key().public_key()),
            text(key, "public_key")
        );
        seed(key).identity_key()
    };
    for case in cases(&data, "cases") {
        let proof = built(&case["proof"]);
        let result = rotation_proof::verify_rotation_proof(
            &proof,
            text(case, "server_name"),
            &key32(text(case, "current_key")),
            Timestamp::from_millis(case["now_ms"].as_i64().unwrap()),
        );
        assert_eq!(result_of(result, |e| e.code()), text(case, "result"), "{}", id(case));
    }
    for case in cases(&data, "texts") {
        let result = rotation_proof::verify_rotation_proof_text(
            text(case, "text"),
            text(case, "server_name"),
            &key32(text(case, "current_key")),
            Timestamp::from_millis(case["now_ms"].as_i64().unwrap()),
        );
        assert_eq!(result_of(result, |e| e.code()), text(case, "result"), "{}", id(case));
    }
    // The first case, built again: the root key rotates to the second key.
    let case = cases(&data, "cases")
        .iter()
        .find(|c| id(c) == "first-rotation")
        .unwrap();
    let expected = built(&case["proof"]);
    let object = expected.as_object().unwrap();
    let (root, second) = (named("alice root"), named("alice second"));
    let rotation_ts = object["rotation"].as_object().unwrap()["ts"].as_integer().unwrap();
    let rotation =
        declaration::rotation_statement(&root, &second.public_key(), Timestamp::from_millis(rotation_ts)).unwrap();
    assert_eq!(rotation, object["rotation"]);
    let ts = Timestamp::from_millis(object["ts"].as_integer().unwrap());
    let made = rotation_proof::rotation_proof(&second, text(case, "server_name"), &rotation, ts).unwrap();
    assert_eq!(made, expected);
}

/// The keys and result a case of own-chain.json expects of `got`.
fn check_own_chain(section: &str, case: &Json, got: Result<OwnChain, declaration::DeclarationError>) {
    let id = format!("{section} {}", id(case));
    match got {
        Ok(chain) => {
            assert_eq!(text(case, "result"), "valid", "{id}");
            let keys: Vec<Json> = chain.keys().iter().map(|k| b64::encode(k).into()).collect();
            assert_eq!(Json::Array(keys), case["keys"], "{id}");
            assert_eq!(chain.current_key(), key32(text(case, "current_key")), "{id}");
            assert_eq!(chain.statements().len() + 1, chain.keys().len(), "{id}");
            // Written again, it reads back; an identity that never rotated has no secret.
            let written = chain.to_secret();
            assert_eq!(written.is_none(), chain.statements().is_empty(), "{id}");
            if let Some(written) = written {
                let user_id = text(case, "user_id");
                let current_key = chain.current_key();
                assert_eq!(
                    own_chain::read_identity_chain(&written, user_id, &current_key).as_ref(),
                    Ok(&chain),
                    "{id}"
                );
            }
        }
        Err(error) => assert_eq!(error.code(), text(case, "result"), "{id}"),
    }
}

#[test]
fn own_chains() {
    let data = load("identity/own-chain.json");
    for case in cases(&data, "identity_chain") {
        let current_key = key32(text(case, "current_key"));
        let secret = text(case, "text");
        let got = own_chain::read_identity_chain(secret, text(case, "user_id"), &current_key);
        if let (Ok(chain), Ok(value)) = (&got, canonical_json::parse(secret)) {
            assert_eq!(chain.to_secret(), value.to_canonical().ok(), "{}", id(case));
        }
        check_own_chain("identity_chain", case, got);
    }
    // C2 checks the frame of the transition secret and its backups and hands
    // over the chain, so only the results the chain gives are checked here.
    let mut chains = 0;
    for case in cases(&data, "key_rotation") {
        if ["malformed", "unsupported_version"].contains(&text(case, "result")) {
            continue;
        }
        let secret = canonical_json::parse(text(case, "text")).unwrap();
        let chain = secret.as_object().unwrap().get("chain").unwrap();
        let current_key = key32(text(case, "current_key"));
        let got = own_chain::verify_own_chain(chain, text(case, "user_id"), &current_key);
        check_own_chain("key_rotation", case, got);
        chains += 1;
    }
    assert!(chains >= 10, "{chains}");
    for case in cases(&data, "declarations") {
        let current_key = key32(text(case, "current_key"));
        let declaration = built(&case["declaration"]);
        let got = own_chain::chain_of_declaration(&declaration, text(case, "user_id"), &current_key);
        check_own_chain("declarations", case, got);
    }
}

// ---------------------------------------------------------------------------
// oidc-nonce/

#[test]
fn oidc_nonces() {
    let data = load("oidc-nonce/nonce.json");
    for case in cases(&data, "cases") {
        let server_nonce = key32(text(case, "server_nonce"));
        assert_eq!(
            oidc_nonce::login_nonce(&server_nonce, text(case, "server_name")).as_deref(),
            Some(text(case, "nonce")),
            "{}",
            id(case)
        );
    }
    for case in cases(&data, "refused") {
        let server_nonce = key32(text(case, "server_nonce"));
        assert_eq!(text(case, "error"), "invalid_server_name", "{}", id(case));
        assert_eq!(
            oidc_nonce::login_nonce(&server_nonce, text(case, "server_name")),
            None,
            "{}",
            id(case)
        );
    }
    let data = load("oidc-nonce/reauth.json");
    for case in cases(&data, "cases") {
        let reauth_id = key32(text(case, "reauth_id"));
        let preimage = [
            oidc_nonce::REAUTH_LABEL,
            &reauth_id,
            text(case, "server_name").as_bytes(),
        ]
        .concat();
        assert_eq!(to_hex(&preimage), text(case, "preimage_hex"), "{}", id(case));
        assert_eq!(
            oidc_nonce::reauth_nonce(&reauth_id, text(case, "server_name")).as_deref(),
            Some(text(case, "nonce")),
            "{}",
            id(case)
        );
        assert_eq!(
            oidc_nonce::login_nonce(&reauth_id, text(case, "server_name")).as_deref(),
            Some(text(case, "login_nonce")),
            "{}",
            id(case)
        );
    }
    for case in cases(&data, "refused") {
        let reauth_id = key32(text(case, "reauth_id"));
        assert_eq!(text(case, "error"), "invalid_server_name", "{}", id(case));
        assert_eq!(
            oidc_nonce::reauth_nonce(&reauth_id, text(case, "server_name")),
            None,
            "{}",
            id(case)
        );
    }
}

fn site(data: &Json) -> Site<'_> {
    Site {
        website_domain: text(data, "website_domain"),
        link_scheme: text(data, "link_scheme"),
    }
}

fn addresses(fields: &Json) -> Vec<SocketAddr> {
    fields["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            let ip: IpAddr = text(a, "ip").parse().unwrap();
            SocketAddr::new(ip, u16::try_from(a["port"].as_u64().unwrap()).unwrap())
        })
        .collect()
}

/// What a parsed link gives, in the shape of the vectors' `fields`.
fn fields_of(link: &Link) -> (&'static str, Json) {
    match link {
        Link::User {
            user_id,
            master_key,
            current_key,
        } => {
            let mut fields = serde_json::json!({"user_id": user_id, "master_key": b64::encode(master_key)});
            if let Some(current_key) = current_key {
                fields["current_key"] = Json::from(b64::encode(current_key));
            }
            ("user", fields)
        }
        Link::Community { server_name, space_id } => (
            "community",
            serde_json::json!({"server_name": server_name, "space_id": space_id}),
        ),
        Link::Migration(code) => (
            "migration",
            serde_json::json!({
                "version": code.version(),
                "user_id": code.user_id(),
                "device_id": code.device_id(),
                "public_key": b64::encode(code.public_key()),
                "key": b64::encode(code.key()),
                "addresses": code.addresses().iter().map(|a| serde_json::json!({"ip": a.ip().to_string(), "port": a.port()})).collect::<Vec<_>>(),
            }),
        ),
        Link::OidcCallback(callback) => {
            let mut fields = serde_json::json!({"state": callback.state});
            match &callback.outcome {
                OidcOutcome::IdToken(token) => fields["id_token"] = Json::from(token.as_str()),
                OidcOutcome::Error(error) => fields["error"] = Json::from(error.as_str()),
            }
            ("oidc", fields)
        }
    }
}

/// The vectors' addresses as written by Python, compared as addresses, not text.
fn normalised(mut fields: Json) -> Json {
    if let Some(list) = fields.get_mut("addresses").and_then(Json::as_array_mut) {
        for a in list {
            let ip: IpAddr = text(a, "ip").parse().unwrap();
            a["ip"] = Json::from(ip.to_string());
        }
    }
    fields
}

#[test]
fn links_are_written_as_the_vectors_show() {
    let data = load("links/links.json");
    let site = site(&data);
    for case in cases(&data, "build") {
        let fields = &case["fields"];
        match text(case, "kind") {
            "user" => {
                let (user, key) = (text(fields, "user_id"), key32(text(fields, "master_key")));
                let current = fields.get("current_key").map(|k| key32(k.as_str().unwrap()));
                assert_eq!(
                    site.user_link(user, &key, current.as_ref()).as_deref(),
                    Ok(text(case, "web_link")),
                    "{}",
                    id(case)
                );
                assert_eq!(
                    site.user_app_link(user, &key, current.as_ref()).as_deref(),
                    Ok(text(case, "app_link")),
                    "{}",
                    id(case)
                );
            }
            "community" => {
                let (server, space) = (text(fields, "server_name"), text(fields, "space_id"));
                assert_eq!(
                    site.community_link(server, space).as_deref(),
                    Ok(text(case, "web_link")),
                    "{}",
                    id(case)
                );
                assert_eq!(
                    site.community_app_link(server, space).as_deref(),
                    Ok(text(case, "app_link")),
                    "{}",
                    id(case)
                );
            }
            "migration" => {
                let code = MigrationCode::new(
                    text(fields, "user_id"),
                    text(fields, "device_id"),
                    &key32(text(fields, "public_key")),
                    &key32(text(fields, "key")),
                    addresses(fields),
                )
                .unwrap();
                assert_eq!(
                    site.migration_link(&code).as_str(),
                    text(case, "app_link"),
                    "{}",
                    id(case)
                );
            }
            other => panic!("{}: kind {other}", id(case)),
        }
    }
}

#[test]
fn links_read_as_the_vectors_show() {
    let data = load("links/links.json");
    let site = site(&data);
    let parse = cases(&data, "parse");
    assert!(parse.len() > 100);
    for case in parse {
        match site.parse(text(case, "link")) {
            Ok(link) => {
                assert_eq!(text(case, "result"), "valid", "{}", id(case));
                let (kind, fields) = fields_of(&link);
                assert_eq!(kind, text(case, "kind"), "{}", id(case));
                assert_eq!(fields, normalised(case["fields"].clone()), "{}", id(case));
            }
            Err(e) => assert_eq!(e.code(), text(case, "result"), "{}", id(case)),
        }
    }
}

// ---------------------------------------------------------------------------
// sealed/

fn record_key(data: &Json, name: &str) -> RecordKey {
    RecordKey::from_text(text(&data["keys"], name)).unwrap_or_else(|| panic!("no record key {name}"))
}

/// The nonce of a vector as the random source a record is sealed with:
/// sealing draws the nonce and nothing else.
struct Nonce([u8; sealed::NONCE_BYTES]);

impl Rng for Nonce {
    fn fill_bytes(&self, dest: &mut [u8]) {
        assert_eq!(dest.len(), self.0.len(), "sealing draws only the nonce");
        dest.copy_from_slice(&self.0);
    }
}

#[test]
fn sealed_records() {
    let data = load("sealed/sealed.json");
    for case in cases(&data, "derive") {
        let key = record_key(&data, text(case, "key"));
        assert_eq!(b64::encode(&key.key_id()), text(case, "kid"));
        let mut encryption_key = [0u8; 32];
        Hkdf::<Sha256>::new(None, &key32(text(&data["keys"], text(case, "key"))))
            .expand(b"usir-sealed-v1:key", &mut encryption_key)
            .unwrap();
        assert_eq!(b64::encode(&encryption_key), text(case, "encryption_key"));
    }
    for case in cases(&data, "seal") {
        let key = record_key(&data, text(case, "key"));
        let (ctx, user, room) = (text(case, "ctx"), text(case, "user_id"), text(case, "room_id"));
        let record = built(&case["record"]);
        assert_eq!(record.to_canonical().unwrap(), text(case, "plaintext"), "{}", id(case));
        assert_eq!(
            sealed::additional_data(ctx, user, room),
            text(case, "additional_data").as_bytes(),
            "{}",
            id(case)
        );
        let nonce = Nonce(b64::decode_array(text(case, "nonce")).unwrap());
        let made = sealed::seal(&key, &nonce, ctx, user, room, &record).unwrap();
        assert_eq!(made, built(&case["sealed"]), "{}", id(case));
    }
    let mut valid = 0;
    for case in cases(&data, "open") {
        let key = record_key(&data, text(case, "key"));
        let (ctx, user, room) = (text(case, "ctx"), text(case, "user_id"), text(case, "room_id"));
        let opened = sealed::open(&key, ctx, user, room, &built(&case["sealed"]));
        assert_eq!(
            result_of(opened.clone(), |e| e.code()),
            text(case, "result"),
            "{}",
            id(case)
        );
        if let Ok(record) = opened {
            assert_eq!(record, built(&case["record"]), "{}", id(case));
            valid += 1;
        }
    }
    assert_eq!(valid, 4);
}

#[test]
fn sealed_records_read_from_their_text() {
    let data = load("sealed/sealed.json");
    let mut valid = 0;
    for case in cases(&data, "texts") {
        let key = record_key(&data, text(case, "key"));
        let (ctx, user, room) = (text(case, "ctx"), text(case, "user_id"), text(case, "room_id"));
        let opened = sealed::open_text(&key, ctx, user, room, text(case, "text"));
        assert_eq!(
            result_of(opened.clone(), |e| e.code()),
            text(case, "result"),
            "{}",
            id(case)
        );
        if let Ok(record) = opened {
            assert_eq!(record, built(&case["record"]), "{}", id(case));
            valid += 1;
        }
    }
    assert_eq!(valid, 1);
}

/// The two keys as a case of record-key.json has them.
fn keys_in_hex(bound: &BoundRecordKey) -> [String; 2] {
    [to_hex(bound.key.to_bytes().as_slice()), to_hex(&bound.master_key)]
}

fn expected_keys(case: &Json) -> [String; 2] {
    ["record_key_hex", "master_key_hex"].map(|name| text(case, name).to_owned())
}

#[test]
fn record_keys_with_their_master_key() {
    let data = load("sealed/record-key.json");
    for case in cases(&data, "write") {
        let [key, master_key] = expected_keys(case).map(|key| <[u8; 32]>::try_from(hex(&key)).unwrap());
        let key = RecordKey::from_bytes(&key);
        let bound = BoundRecordKey { key, master_key };
        assert_eq!(*bound.to_secret(), text(case, "secret"), "{}", id(case));
        assert_eq!(bound.to_content(), case["message"], "{}", id(case));
    }
    let mut valid = 0;
    for case in cases(&data, "secrets") {
        match BoundRecordKey::read_secret(text(case, "text")) {
            Ok(bound) => {
                assert_eq!(text(case, "result"), "valid", "{}", id(case));
                assert_eq!(keys_in_hex(&bound), expected_keys(case), "{}", id(case));
                valid += 1;
            }
            Err(error) => assert_eq!(error.code(), text(case, "result"), "{}", id(case)),
        }
    }
    assert_eq!(valid, 5);
    for case in cases(&data, "messages") {
        let keys = BoundRecordKey::from_content(&case["content"]);
        let expected = (text(case, "result") == "valid").then(|| expected_keys(case));
        assert_eq!(keys.as_ref().map(keys_in_hex), expected, "{}", id(case));
    }
}

// ---------------------------------------------------------------------------
// migration/

fn role(name: &str) -> Role {
    match name {
        "old" => Role::Old,
        "new" => Role::New,
        _ => panic!("no such phone: {name}"),
    }
}

#[test]
fn hellos_are_written_as_the_vectors_show() {
    let data = load("migration/hello.json");
    let keys = signing_keys(&data);
    for case in cases(&data, "made") {
        let made = Hello {
            role: role(text(case, "role")),
            user_id: UserId::new(text(case, "user_id")),
            handshake: key32(text(case, "handshake")),
            device_id: case["device_id"].as_str().map(DeviceId::new),
            commit: case["commit"].as_str().map(key32),
        };
        let (_, key) = keys.iter().find(|(name, _)| name == text(case, "key")).unwrap();
        let mut object = made.to_object();
        signing::sign(&mut object, key).unwrap();
        let made = Value::Object(object).to_canonical().unwrap();
        assert_eq!(made, text(case, "text"), "{}", id(case));
    }
}

#[test]
fn hellos_read_as_the_vectors_show() {
    let data = load("migration/hello.json");
    let mut valid = 0;
    for case in cases(&data, "read") {
        let (user_id, handshake) = (UserId::new(text(case, "user_id")), key32(text(case, "handshake")));
        let device = |field: &str| case["device"][field].as_str().map(DeviceId::new);
        let (this, not_this) = (device("is"), device("is_not"));
        let expected = Expected {
            role: role(text(case, "role")),
            user_id: &user_id,
            handshake: &handshake,
            device: match (&this, &not_this) {
                (Some(device), None) => ExpectedDevice::This(device),
                (None, Some(own)) => ExpectedDevice::NotThis(own),
                _ => ExpectedDevice::NoDevice,
            },
        };
        let public_key = key32(text(case, "public_key"));
        let read = hello::read(text(case, "text"), &expected).and_then(|hello| hello.verify(&public_key));
        assert_eq!(result_of(read, |e| e.code()), text(case, "result"), "{}", id(case));
        if let Ok(commit) = read {
            assert_eq!(commit, case["commit"].as_str().map(key32), "{}", id(case));
            valid += 1;
        }
    }
    assert_eq!(valid, 5);
}

#[test]
fn digits_of_a_migration() {
    let data = load("migration/digits.json");
    for case in cases(&data, "cases") {
        let [handshake, old, new] = ["handshake", "old", "new"].map(|field| key32(text(case, field)));
        let commit = digits::commitment(&handshake, &old);
        assert_eq!(b64::encode(&commit), text(case, "commit"), "{}", id(case));
        assert_eq!(
            digits::digits(&handshake, &old, &new),
            text(case, "digits"),
            "{}",
            id(case)
        );
    }
    for case in cases(&data, "typed") {
        let digits = digits::typed(text(case, "text"));
        assert_eq!(digits.as_deref(), case["digits"].as_str(), "{}", id(case));
    }
}

/// A frame of the vectors.
fn frame_of(case: &Json) -> Frame {
    let frame = &case["frame"];
    let count = |field: &str| {
        frame[field]
            .as_u64()
            .unwrap_or_else(|| panic!("{}: no {field}", id(case)))
    };
    let bytes = || bytes_of(&frame["bytes"], b"");
    match frame["type"].as_str().unwrap() {
        "hello" => Frame::Hello(frame["text"].as_str().unwrap().to_owned()),
        "nonce" => Frame::Nonce(bytes().try_into().unwrap()),
        "ready" => Frame::Ready,
        "start" => Frame::Start {
            about_bytes: count("about_bytes"),
        },
        "data" => Frame::Data(bytes().into()),
        "end" => Frame::End {
            left_out: count("left_out"),
            skipped: count("skipped"),
        },
        "taken" => Frame::Taken(count("bytes_taken")),
        "done" => Frame::Done(Imported {
            conversations: count("conversations"),
            messages: count("messages"),
            room_keys: count("room_keys"),
            files: count("files"),
            left_out: count("left_out"),
            needs_update: frame["needs_update"].as_bool().unwrap(),
            unsent: count("unsent"),
            ..Imported::default()
        }),
        "alive" => Frame::Alive,
        "stop" => Frame::Stop(match frame["reason"].as_str().unwrap() {
            "cancelled" => StopReason::Cancelled,
            "not_own" => StopReason::NotOwn,
            "wrong_digits" => StopReason::WrongDigits,
            "failed" => StopReason::Failed,
            other => panic!("{}: no such reason {other}", id(case)),
        }),
        "have" => {
            let bytes = bytes();
            let (names, rest) = bytes.as_chunks();
            assert!(rest.is_empty(), "{}", id(case));
            Frame::Have(names.to_vec())
        }
        other => panic!("{}: no such frame {other}", id(case)),
    }
}

#[test]
fn frames_of_a_migration() {
    let data = load("migration/frames.json");
    let sent = |case: &Json| bytes_of(&case["sent"], b"");
    for case in cases(&data, "frames") {
        let frame = frame_of(case);
        assert_eq!(frame.encode(), Some(sent(case)), "{}", id(case));
        assert_eq!(Frame::decode(sent(case)), Some(frame), "{}", id(case));
    }
    for case in cases(&data, "read") {
        assert_eq!(Frame::decode(sent(case)), Some(frame_of(case)), "{}", id(case));
    }
    for case in cases(&data, "refused") {
        assert_eq!(Frame::decode(sent(case)), None, "{}", id(case));
    }
}

#[test]
fn names_of_files_in_a_migration() {
    let data = load("migration/files.json");
    let mut names = BTreeSet::new();
    for case in cases(&data, "cases") {
        let kind = match text(case, "kind") {
            "channel" => ConversationKind::Channel,
            "direct" => ConversationKind::Direct,
            other => panic!("no such conversation: {other}"),
        };
        let file = FileItem {
            conversation: ConversationId::new(text(case, "conversation")),
            message: MessageId::new(text(case, "message")),
            event_id: case["event_id"].as_str().map(EventId::new),
            role: match text(case, "role") {
                "picture" => FileRole::Picture,
                "document" => FileRole::Document,
                "voice" => FileRole::Voice,
                "small" => FileRole::Small,
                other => panic!("no such role: {other}"),
            },
            size: 1,
            unproven: case["unproven"].as_str().map(|why| match why {
                "doubt" => Unproven::Doubt,
                "old_backup" => Unproven::OldBackup,
                other => panic!("no such reason: {other}"),
            }),
        };
        assert_eq!(to_hex(&file.name(kind)), text(case, "name"), "{}", id(case));
        names.insert(file.name(kind));
    }
    assert!(names.len() > 5);
}
