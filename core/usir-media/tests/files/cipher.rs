// SPDX-License-Identifier: AGPL-3.0-only

//! The examples were made with `openssl enc -aes-256-ctr` and
//! `openssl dgst -sha256`. That matrix-sdk reads and writes the same is in
//! `usir-matrix/tests/files.rs`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use usir_media::cipher::{Decryption, Encryption, Key, Secret};
use usir_testkit::platform::SeededRng;
use usir_types::media::MediaUri;

/// Where the counter begins, the encrypted bytes and their SHA-256.
type Example = [&'static str; 3];

const USUAL: Example = [
    "obLD1OX2BxgAAAAAAAAAAA",
    "XKdL745qB2xyicqUQhXck7ieENtgR1g4lbckR6yVF4RZdjwxfD/zZTNNqIxGZ/QC9iegAarCVV6Ipb7PNvVvwqIJeFGetNBV9phsFIXo\
     r26Vyw0Q5lnCpl1hSePH7VRB7c9PWCJSSCMF",
    "7GkmIqWHabsMF42o/GPmNyjdNFfgE/qZBNky3rphONM",
];

/// Its counter overflows after two blocks.
const OVERFLOWS: Example = [
    "/////////////////////g",
    "NI3VdpVqILjanpys76lVZIf8kng+hxe/J/QxDzKvJIuXviDhQijr8N2b/0quSwX2lS9WwC/P+peGkf5FO+JCUi7P0LubDNTVadyJQXBJ\
     seq3MSA2WqEOSvb7waOimiklbiuJnFmX3SgT",
    "uf3R1R6Oqq3euOQfeKEVl5yBthMfzCLqc6qPaqeh5UU",
];

/// What the examples have encrypted.
fn text() -> Vec<u8> {
    "What the server never gets to see. ".repeat(3).into_bytes()
}

fn file([iv, _, sha256]: Example) -> Value {
    json!({
        "v": "v2",
        "url": "mxc://hs2.usir.test/file",
        "key": { "kty": "oct", "alg": "A256CTR", "k": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8" },
        "iv": iv,
        "hashes": { "sha256": sha256 },
    })
}

fn encrypted([_, bytes, _]: Example) -> Vec<u8> {
    STANDARD_NO_PAD.decode(bytes).unwrap()
}

/// The key of an example, as the archive has it: a file that is on its way
/// goes on with it when the app has been replaced by a newer one.
fn noted([iv, ..]: Example) -> Key {
    let key: Vec<u8> = (0..32).chain(STANDARD_NO_PAD.decode(iv).unwrap()).collect();
    serde_json::from_value(STANDARD_NO_PAD.encode(key).into()).unwrap()
}

/// Encrypts `bytes` in pieces of this many: what goes, and its SHA-256.
fn seal(key: Option<&Key>, bytes: &[u8], piece: usize) -> (Vec<u8>, String) {
    let mut encryption = Encryption::new(key);
    let mut sealed = bytes.to_vec();
    sealed.chunks_mut(piece).for_each(|piece| encryption.seal(piece));
    (sealed, encryption.sha256())
}

/// Decrypts `bytes` in pieces of this many, and says whether they were right.
fn open(secret: &Secret, bytes: &[u8], piece: usize) -> (Vec<u8>, bool) {
    let mut decryption = Decryption::new(secret);
    let mut opened = bytes.to_vec();
    opened.chunks_mut(piece).for_each(|piece| decryption.open(piece));
    (opened, decryption.is_right())
}

#[test]
fn files_of_others_can_be_read() {
    for example in [USUAL, OVERFLOWS] {
        let secret = Secret::read(&file(example)).unwrap();
        for piece in [1, 15, 16, 17, 1000] {
            assert_eq!(open(&secret, &encrypted(example), piece), (text(), true));
        }
    }
}

#[test]
fn another_file_is_not_the_right_one() {
    let secret = Secret::read(&file(USUAL)).unwrap();
    let bytes = encrypted(USUAL);
    let mut changed = bytes.clone();
    changed[50] ^= 1;
    let longer = [&bytes[..], &[0]].concat();
    for other in [&changed, &longer, &bytes[..bytes.len() - 1], &[]] {
        assert!(!open(&secret, other, 16).1);
    }
}

#[test]
fn nobody_has_to_write_it_in_the_same_way() {
    let secret = Secret::read(&file(USUAL)).unwrap();
    for (pointer, same) in [
        ("/key/k", "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="),
        ("/iv", "obLD1OX2BxgAAAAAAAAAAA=="),
        // The last bits are of no byte.
        ("/iv", "obLD1OX2BxgAAAAAAAAAAB"),
        ("/hashes/sha256", "7GkmIqWHabsMF42o/GPmNyjdNFfgE/qZBNky3rphONM="),
    ] {
        let mut file = file(USUAL);
        *file.pointer_mut(pointer).unwrap() = same.into();
        assert!(Secret::read(&file) == Some(secret.clone()), "{pointer}: {same}");
    }
}

#[test]
fn what_nobody_can_read_is_no_file() {
    for (pointer, other) in [
        ("/v", json!("v1")),
        ("/v", json!(null)),
        ("/key/kty", json!("RSA")),
        ("/key/alg", json!("A256GCM")),
        ("/key/k", json!(null)),
        ("/key/k", json!("AAECAwQFBgcICQoLDA0ODw")),
        // Not the letters of a key.
        ("/key/k", json!("+/+/AwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8")),
        ("/key", json!("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8")),
        ("/iv", json!("obLD1OX2Bxg")),
        ("/iv", json!([161, 178])),
        ("/hashes/sha256", json!("7GkmIqWHabsMF42o")),
        (
            "/hashes",
            json!({ "md5": "7GkmIqWHabsMF42o/GPmNyjdNFfgE/qZBNky3rphONM" }),
        ),
    ] {
        let mut file = file(USUAL);
        *file.pointer_mut(pointer).unwrap() = other;
        assert!(Secret::read(&file).is_none(), "{pointer}");
    }
    assert!(Secret::read(&json!("v2")).is_none());
}

#[test]
fn others_can_read_the_own_files() {
    for example in [USUAL, OVERFLOWS] {
        for piece in [1, 15, 16, 17, 1000] {
            let sealed = seal(Some(&noted(example)), &text(), piece);
            assert_eq!(sealed, (encrypted(example), example[2].to_owned()));
        }
    }
    let (sealed, sha256) = seal(None, &text(), 16);
    assert_eq!(sealed, text());
    assert_eq!(sha256, "qEddrDbaa8oOaa1cXX/HFWb2i4LJv5B1EOlVsRhU+yU");
}

#[test]
fn each_file_has_a_key_of_its_own() {
    let rng = SeededRng::new(5);
    let uri = MediaUri::parse("mxc://hs1.usir.test/file").unwrap();
    let [first, second] = [(); 2].map(|()| {
        let key = Key::generate(&rng);
        // An archive gives back what it was given.
        let noted = serde_json::to_value(&key).unwrap();
        let again: Key = serde_json::from_value(noted).unwrap();
        let (sealed, sha256) = seal(Some(&key), &text(), 16);
        assert_eq!(seal(Some(&again), &text(), 16), (sealed.clone(), sha256.clone()));
        let says = key.file(&uri, &sha256);
        assert_eq!(says["url"], uri.as_str());
        let secret = Secret::read(&says).unwrap();
        assert_eq!(open(&secret, &sealed, 16), (text(), true));
        says
    });
    for part in ["/key/k", "/iv"] {
        assert_ne!(first.pointer(part), second.pointer(part), "{part}");
    }
}

#[test]
fn a_secret_stays_out_of_the_logs() {
    let secret = Secret::read(&file(USUAL)).unwrap();
    assert_eq!(format!("{secret:?} {:?}", noted(USUAL)), "Secret Key");
}
