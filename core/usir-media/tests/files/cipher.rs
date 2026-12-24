// SPDX-License-Identifier: AGPL-3.0-only

//! The examples were made with `openssl enc -aes-256-ctr` and
//! `openssl dgst -sha256`. That matrix-sdk reads and writes the same is in
//! `usir-matrix/tests/files.rs`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use usir_media::cipher::{Decryption, Secret};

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

/// Decrypts `bytes` in pieces of this many, and says whether they were right.
fn open(secret: &Secret, bytes: &[u8], piece: usize) -> (Vec<u8>, bool) {
    let mut decryption = Decryption::new(secret);
    let mut opened = bytes.to_vec();
    opened.chunks_mut(piece).for_each(|piece| decryption.open(piece));
    (opened, decryption.is_right())
}

#[test]
fn files_of_others_can_be_read() {
    let text = "What the server never gets to see. ".repeat(3).into_bytes();
    for example in [USUAL, OVERFLOWS] {
        let secret = Secret::read(&file(example)).unwrap();
        for piece in [1, 15, 16, 17, 1000] {
            assert_eq!(open(&secret, &encrypted(example), piece), (text.clone(), true));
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
fn a_secret_stays_out_of_the_logs() {
    let secret = Secret::read(&file(USUAL)).unwrap();
    assert_eq!(format!("{secret:?}"), "Secret");
}
