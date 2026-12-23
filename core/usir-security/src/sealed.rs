// SPDX-License-Identifier: AGPL-3.0-only

//! Encrypted records, `usir-sealed-v1` (contracts/formats/sealed-record.md).
//!
//! Small records that only the account itself reads, kept in its account
//! data on the server, for now the peer records of direct chats
//! (`org.usir.dm.peer`). XChaCha20-Poly1305 under a key that HKDF-SHA256
//! derives from the account's 32-byte record key; the additional data binds
//! a record to its purpose, the account and the room. [`open`] checks in the
//! order of the format and gives the reason code of the first check that
//! fails, which tells the caller whether the record may be overwritten.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use usir_types::Rng;
use zeroize::Zeroizing;

use crate::b64;
use crate::canonical_json::{self, Object, Value};

/// The `format` of this version.
pub const FORMAT: &str = "usir-sealed-v1";

/// Every version of the format starts so: another one is a newer format.
const FORMAT_PREFIX: &str = "usir-sealed-v";

/// Bytes of a record key.
pub const RECORD_KEY_BYTES: usize = 32;

/// Bytes of a key ID.
pub const KID_BYTES: usize = 8;

/// Bytes of a nonce: a new random one for every record written.
pub const NONCE_BYTES: usize = 24;

const TAG_BYTES: usize = 16;
const KEY_LABEL: &[u8] = b"usir-sealed-v1:key";
const KID_LABEL: &[u8] = b"usir-sealed-v1:kid";
const FIELDS: [&str; 5] = ["ciphertext", "format", "kid", "nonce", "v"];

/// The purpose of a direct chat's peer record (`org.usir.dm.peer`, WP5).
pub const DM_PEER_CTX: &str = "usir:dm-peer:v1";

/// The account's record key: 32 random bytes, kept in Matrix secret storage
/// and in the device's archive ([`crate::record_key`] has the forms in which
/// it travels).
///
/// Secret: wiped from memory when dropped, never shown by `Debug`. Not
/// `Clone`: there is one copy of the key to wipe, which seals and opens by
/// reference.
pub struct RecordKey(Zeroizing<[u8; RECORD_KEY_BYTES]>);

impl RecordKey {
    /// A new record key from `rng`, which must be a secure random source.
    /// Only where secret storage is set up is one made (C2's
    /// `set_up_record_key`).
    pub fn generate(rng: &dyn Rng) -> Self {
        let mut key = Zeroizing::new([0u8; RECORD_KEY_BYTES]);
        rng.fill_bytes(key.as_mut());
        Self(key)
    }

    /// A record key from its bytes, such as the ones the device's archive
    /// keeps; the caller wipes its own copy. Taken by reference, so that the
    /// caller's array is not copied into this function's frame on the way
    /// in: the bytes go straight into memory that is wiped. Moving the key
    /// may still leave a copy on the stack, as for the other keys of this
    /// crate. A new key comes from [`RecordKey::generate`].
    pub fn from_bytes(bytes: &[u8; RECORD_KEY_BYTES]) -> Self {
        let mut key = Zeroizing::new([0u8; RECORD_KEY_BYTES]);
        key.copy_from_slice(bytes);
        Self(key)
    }

    /// The record key from its text: 32 bytes of strict unpadded base64url.
    /// `None` for anything else.
    pub fn from_text(text: &str) -> Option<Self> {
        // Decoded into memory that is wiped. The engine refuses `=` and set
        // unused bits, so the text is the one spelling of the key, as with
        // `b64::decode`; a longer text does not fit.
        let mut bytes = Zeroizing::new([0u8; 48]);
        let len = URL_SAFE_NO_PAD.decode_slice(text, bytes.as_mut()).ok()?;
        if len != RECORD_KEY_BYTES {
            return None;
        }
        let mut key = Zeroizing::new([0u8; RECORD_KEY_BYTES]);
        key.copy_from_slice(&bytes[..RECORD_KEY_BYTES]);
        Some(Self(key))
    }

    /// The record key as its bytes, for the device's archive.
    pub fn to_bytes(&self) -> Zeroizing<[u8; RECORD_KEY_BYTES]> {
        self.0.clone()
    }

    /// The record key as text, as secret storage, the message that hands it
    /// over and a backup file write it.
    pub fn to_text(&self) -> Zeroizing<String> {
        Zeroizing::new(b64::encode(self.0.as_ref()))
    }

    /// The key ID written into every record this key seals: a fingerprint
    /// of the key, from which the key cannot be worked out.
    pub fn key_id(&self) -> [u8; KID_BYTES] {
        let mut kid = [0u8; KID_BYTES];
        self.expand(KID_LABEL, &mut kid);
        kid
    }

    /// The cipher under the encryption key. The key is derived into memory
    /// that is wiped, and the cipher wipes its own copy when dropped (the
    /// `zeroize` feature of `chacha20poly1305`). Not wiped: what the
    /// derivation leaves behind (see `expand`); for each record, the
    /// XChaCha20 subkey and HChaCha20's working state, from which the
    /// encryption key can be worked back (plain arrays in `chacha20`, whose
    /// `zeroize` feature covers the cipher core only); and Poly1305's state
    /// with its one-time key (nothing in the workspace turns on the
    /// `zeroize` feature of `poly1305`).
    fn cipher(&self) -> XChaCha20Poly1305 {
        let mut key = Zeroizing::new([0u8; 32]);
        self.expand(KEY_LABEL, key.as_mut());
        XChaCha20Poly1305::new_from_slice(key.as_ref()).expect("the encryption key has 32 bytes")
    }

    /// HKDF-SHA256 with the label as `info`. No salt is HashLen zero bytes
    /// (RFC 5869), which HMAC pads to the same key as the empty salt of the
    /// format.
    ///
    /// Not wiped in any build: what `hkdf` and `hmac` leave on the stack as
    /// plain arrays, namely the pseudorandom key, the padded keys HMAC makes
    /// from it, and the last output block (for 32 bytes, the output
    /// itself). The HMAC states that the record key and the pseudorandom
    /// key pass through are wiped when dropped only where some crate turns
    /// the `zeroize` features on: `sha2`'s wipes the chaining state,
    /// `digest`'s the block buffer (`hmac`'s only turns on `digest`'s). This
    /// crate turns on neither; vodozemac, which the app links, turns on
    /// both.
    fn expand(&self, label: &[u8], out: &mut [u8]) {
        Hkdf::<Sha256>::new(None, self.0.as_ref())
            .expand(label, out)
            .expect("at most 32 bytes is a valid HKDF-SHA256 length");
    }
}

impl fmt::Debug for RecordKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecordKey(..)")
    }
}

/// The additional data of a record: the canonical JSON of its purpose, the
/// account's own ID and the room.
pub fn additional_data(ctx: &str, user_id: &str, room_id: &str) -> Vec<u8> {
    let object = Object::from([
        ("ctx".to_owned(), Value::from(ctx)),
        ("room_id".to_owned(), Value::from(room_id)),
        ("user_id".to_owned(), Value::from(user_id)),
    ]);
    Value::Object(object)
        .to_canonical()
        .expect("three strings are canonical JSON")
        .into_bytes()
}

/// Why a record is not sealed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealError {
    /// Not an object, or outside the limits of canonical JSON.
    NotARecord,
    /// Its `room_id` is not the room it is sealed for.
    OtherRoom,
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotARecord => "a record is an object within the limits of canonical JSON",
            Self::OtherRoom => "the record's room_id is another room",
        })
    }
}

impl std::error::Error for SealError {}

/// Seals `record` for the account `user_id` in `room_id` with the purpose
/// `ctx`. The nonce comes from `rng`, which must be a secure random source:
/// every record written has a new one.
pub fn seal(
    key: &RecordKey,
    rng: &dyn Rng,
    ctx: &str,
    user_id: &str,
    room_id: &str,
    record: &Value,
) -> Result<Value, SealError> {
    let object = record.as_object().ok_or(SealError::NotARecord)?;
    let plaintext = Zeroizing::new(record.to_canonical().map_err(|_| SealError::NotARecord)?);
    if object.get("room_id").and_then(Value::as_str) != Some(room_id) {
        return Err(SealError::OtherRoom);
    }
    let mut nonce = [0u8; NONCE_BYTES];
    rng.fill_bytes(&mut nonce);
    let aad = additional_data(ctx, user_id, room_id);
    let ciphertext = key
        .cipher()
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext.as_bytes(),
                aad: &aad,
            },
        )
        .expect("a record is far below the length limits of XChaCha20-Poly1305");
    Ok(Value::Object(Object::from([
        ("v".to_owned(), Value::Integer(1)),
        ("format".to_owned(), Value::from(FORMAT)),
        ("kid".to_owned(), Value::String(b64::encode(&key.key_id()))),
        ("nonce".to_owned(), Value::String(b64::encode(&nonce))),
        ("ciphertext".to_owned(), Value::String(b64::encode(&ciphertext))),
    ])))
}

/// Why a sealed record does not open, in the order of the checks.
/// [`OpenError::code`] gives the reason code of
/// `contracts/testvectors/sealed/sealed.json`; C2's `Unsealed` sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// Not an object within the limits of canonical JSON, other fields, or
    /// a field of the wrong kind or value.
    Malformed,
    /// Written by a later version of the format: never overwritten.
    NewerFormat,
    /// `kid`, `nonce` or `ciphertext` is not strict base64url of the right
    /// length.
    BadEncoding,
    /// Sealed with another record key than the one used to open it.
    OtherRecordKey,
    /// Changed, or sealed for another purpose, account or room.
    BadTag,
    /// The plaintext is not a canonical JSON object.
    NotCanonical,
    /// The record's `room_id` is another room.
    RoomMismatch,
}

impl OpenError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::NewerFormat => "newer_format",
            Self::BadEncoding => "bad_encoding",
            Self::OtherRecordKey => "other_record_key",
            Self::BadTag => "bad_tag",
            Self::NotCanonical => "not_canonical",
            Self::RoomMismatch => "room_mismatch",
        }
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for OpenError {}

/// Opens a record sealed for the account `user_id` in `room_id` with the
/// purpose `ctx`, in the nine steps of the format.
pub fn open(key: &RecordKey, ctx: &str, user_id: &str, room_id: &str, sealed: &Value) -> Result<Value, OpenError> {
    // 1. An object within the limits of canonical JSON: a value built in
    // code can hold integers out of range or nest too deeply; text that
    // breaks the other limits does not parse (`open_text`).
    let object = sealed.as_object().ok_or(OpenError::Malformed)?;
    if !sealed.is_canonical() {
        return Err(OpenError::Malformed);
    }
    // 2. A newer format, never overwritten.
    let v = object.get("v");
    let format = object.get("format").and_then(Value::as_str);
    let newer_v = v.and_then(Value::as_integer).is_some_and(|v| v > 1);
    let newer_format = format.is_some_and(|f| f.starts_with(FORMAT_PREFIX) && f != FORMAT);
    if newer_v || newer_format {
        return Err(OpenError::NewerFormat);
    }
    // 3. The fields of this version.
    let text = |name: &str| object.get(name).and_then(Value::as_str);
    let (Some(kid), Some(nonce), Some(ciphertext)) = (text("kid"), text("nonce"), text("ciphertext")) else {
        return Err(OpenError::Malformed);
    };
    if object.len() != FIELDS.len()
        || !FIELDS.iter().all(|f| object.contains_key(*f))
        || v.and_then(Value::as_integer) != Some(1)
        || format != Some(FORMAT)
    {
        return Err(OpenError::Malformed);
    }
    // 4. and 5. The key ID: a record of another record key is told apart
    // before anything is decrypted.
    let kid = b64::decode_array::<KID_BYTES>(kid).ok_or(OpenError::BadEncoding)?;
    if kid != key.key_id() {
        return Err(OpenError::OtherRecordKey);
    }
    // 6. The nonce and the ciphertext with its tag.
    let nonce = b64::decode_array::<NONCE_BYTES>(nonce).ok_or(OpenError::BadEncoding)?;
    let ciphertext = b64::decode(ciphertext)
        .filter(|c| c.len() >= TAG_BYTES)
        .ok_or(OpenError::BadEncoding)?;
    // 7. Authentic for this purpose, account and room.
    let aad = additional_data(ctx, user_id, room_id);
    let plaintext = key
        .cipher()
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| OpenError::BadTag)?;
    // 8. A canonical JSON object, written exactly so.
    let text = std::str::from_utf8(&plaintext).map_err(|_| OpenError::NotCanonical)?;
    let record = canonical_json::parse(text).map_err(|_| OpenError::NotCanonical)?;
    let canonical = Zeroizing::new(record.to_canonical().map_err(|_| OpenError::NotCanonical)?);
    if record.as_object().is_none() || canonical.as_str() != text {
        return Err(OpenError::NotCanonical);
    }
    // 9. Of this room.
    if record
        .as_object()
        .and_then(|r| r.get("room_id"))
        .and_then(Value::as_str)
        != Some(room_id)
    {
        return Err(OpenError::RoomMismatch);
    }
    Ok(record)
}

/// [`open`] of JSON text: text that does not parse strictly (signing.md,
/// duplicate keys included) is `malformed`, the first step. Account data
/// that the SDK has parsed already is read through its JSON text, so that
/// a float or an integer out of range in it is malformed as well.
pub fn open_text(key: &RecordKey, ctx: &str, user_id: &str, room_id: &str, text: &str) -> Result<Value, OpenError> {
    let sealed = canonical_json::parse(text).map_err(|_| OpenError::Malformed)?;
    open(key, ctx, user_id, room_id, &sealed)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU8, Ordering};

    use super::*;

    const USER: &str = "@uaaaaaaaaaaaaaaaa:hs1.usir.test";
    const ROOM: &str = "!room:hs1.usir.test";

    /// Every draw fills the bytes with the next value, starting at the one
    /// given.
    struct Counting(AtomicU8);

    impl Counting {
        fn new(first: u8) -> Self {
            Self(AtomicU8::new(first))
        }
    }

    impl Rng for Counting {
        fn fill_bytes(&self, dest: &mut [u8]) {
            dest.fill(self.0.fetch_add(1, Ordering::Relaxed));
        }
    }

    fn record(room: &str) -> Value {
        Value::Object(Object::from([
            ("v".to_owned(), Value::Integer(1)),
            ("room_id".to_owned(), Value::from(room)),
            ("peer".to_owned(), Value::from("@bob:hs1.usir.test")),
        ]))
    }

    fn with(sealed: &Value, field: &str, value: Value) -> Value {
        let mut object = sealed.as_object().unwrap().clone();
        object.insert(field.to_owned(), value);
        Value::Object(object)
    }

    #[test]
    fn seal_and_open() {
        let key = RecordKey::from_bytes(&[7; 32]);
        let sealed = seal(&key, &Counting::new(1), DM_PEER_CTX, USER, ROOM, &record(ROOM)).unwrap();
        assert_eq!(open(&key, DM_PEER_CTX, USER, ROOM, &sealed), Ok(record(ROOM)));
        let other = "!other:hs1.usir.test";
        assert_eq!(open(&key, DM_PEER_CTX, USER, other, &sealed), Err(OpenError::BadTag));
        assert_eq!(open(&key, "usir:other:v1", USER, ROOM, &sealed), Err(OpenError::BadTag));
        let another = RecordKey::from_bytes(&[8; 32]);
        assert_eq!(
            open(&another, DM_PEER_CTX, USER, ROOM, &sealed),
            Err(OpenError::OtherRecordKey)
        );
    }

    #[test]
    fn every_record_gets_a_new_nonce() {
        let key = RecordKey::from_bytes(&[7; 32]);
        let rng = Counting::new(1);
        let first = seal(&key, &rng, DM_PEER_CTX, USER, ROOM, &record(ROOM)).unwrap();
        let second = seal(&key, &rng, DM_PEER_CTX, USER, ROOM, &record(ROOM)).unwrap();
        let nonce = |sealed: &Value| sealed.as_object().unwrap()["nonce"].as_str().unwrap().to_owned();
        assert_eq!(nonce(&first), b64::encode(&[1; NONCE_BYTES]));
        assert_eq!(nonce(&second), b64::encode(&[2; NONCE_BYTES]));
        assert_ne!(
            first.as_object().unwrap()["ciphertext"],
            second.as_object().unwrap()["ciphertext"]
        );
        for sealed in [&first, &second] {
            assert_eq!(open(&key, DM_PEER_CTX, USER, ROOM, sealed), Ok(record(ROOM)));
        }
    }

    #[test]
    fn only_records_of_the_room_are_sealed() {
        let key = RecordKey::from_bytes(&[7; 32]);
        let seal_it = |value: &Value| seal(&key, &Counting::new(1), DM_PEER_CTX, USER, ROOM, value);
        assert_eq!(seal_it(&record("!other:hs1.usir.test")), Err(SealError::OtherRoom));
        assert_eq!(seal_it(&Value::from(ROOM)), Err(SealError::NotARecord));
        let big = with(&record(ROOM), "n", Value::Integer(1 << 53));
        assert_eq!(seal_it(&big), Err(SealError::NotARecord));
    }

    #[test]
    fn envelopes_are_read_within_the_limits_of_canonical_json() {
        let key = RecordKey::from_bytes(&[7; 32]);
        let sealed = seal(&key, &Counting::new(1), DM_PEER_CTX, USER, ROOM, &record(ROOM)).unwrap();
        let open_it = |value: &Value| open(&key, DM_PEER_CTX, USER, ROOM, value);
        // A larger version within the limits is a newer format; out of them
        // it is malformed, and so is a newer format that leaves them.
        assert_eq!(
            open_it(&with(&sealed, "v", Value::Integer(2))),
            Err(OpenError::NewerFormat)
        );
        let out_of_range = Value::Integer(canonical_json::MAX_SAFE_INTEGER + 1);
        assert_eq!(
            open_it(&with(&sealed, "v", out_of_range.clone())),
            Err(OpenError::Malformed)
        );
        let newer = Value::Object(Object::from([
            ("v".to_owned(), Value::Integer(2)),
            ("format".to_owned(), Value::from("usir-sealed-v2")),
        ]));
        assert_eq!(open_it(&newer), Err(OpenError::NewerFormat));
        assert_eq!(open_it(&with(&newer, "box", out_of_range)), Err(OpenError::Malformed));
        let mut deep = Value::Array(Vec::new());
        for _ in 1..canonical_json::MAX_DEPTH {
            deep = Value::Array(vec![deep]);
        }
        assert_eq!(open_it(&with(&newer, "box", deep)), Err(OpenError::Malformed));

        // As text: what does not parse strictly is malformed.
        let text = sealed.to_canonical().unwrap();
        let open_text_it = |text: &str| open_text(&key, DM_PEER_CTX, USER, ROOM, text);
        assert_eq!(open_text_it(&text), Ok(record(ROOM)));
        let spaced = text.replace(",\"", ", \"").replace("\":", "\": ");
        assert_eq!(open_text_it(&spaced), Ok(record(ROOM)));
        let v1 = "\"v\":1";
        for v in ["\"v\":2.0", "\"v\":1.0", "\"v\":9223372036854775808", "\"v\":1,\"v\":2"] {
            assert_eq!(open_text_it(&text.replace(v1, v)), Err(OpenError::Malformed), "{v}");
        }
        let surrogate = text.replace("\"usir-sealed-v1\"", "\"usir-sealed-v\\ud800\"");
        assert_eq!(open_text_it(&surrogate), Err(OpenError::Malformed));
        assert_eq!(open_text_it(&text[..text.len() - 1]), Err(OpenError::Malformed));
        assert_eq!(open_text_it(&text.replace(v1, "\"v\":2")), Err(OpenError::NewerFormat));
    }

    #[test]
    fn the_secret_is_strict_base64url_of_32_bytes() {
        let key = RecordKey::from_bytes(&[0xfb; 32]);
        let secret = key.to_text();
        assert_eq!(RecordKey::from_text(&secret).map(|k| k.key_id()), Some(key.key_id()));
        assert!(RecordKey::from_text(&format!("{}=", secret.as_str())).is_none());
        assert!(RecordKey::from_text(&secret[..42]).is_none());
        assert!(RecordKey::from_text(&secret.replace('-', "+")).is_none());
        assert!(RecordKey::from_text(&format!("{} ", secret.as_str())).is_none());
        // 43 characters leave two unused bits in the last one.
        let last = secret.chars().last().unwrap();
        let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let set_bit = alphabet.chars().nth(alphabet.find(last).unwrap() | 1).unwrap();
        assert!(RecordKey::from_text(&format!("{}{set_bit}", &secret[..42])).is_none());
        assert!(RecordKey::from_text(&b64::encode(&[0xfb; 31])).is_none());
        assert!(RecordKey::from_text(&b64::encode(&[0xfb; 33])).is_none());
        assert!(RecordKey::from_text(&b64::encode(&[0xfb; 64])).is_none());
        assert_eq!(format!("{key:?}"), "RecordKey(..)");
    }

    #[test]
    fn generate_uses_the_rng() {
        let key = RecordKey::generate(&Counting::new(9));
        assert_eq!(key.key_id(), RecordKey::from_bytes(&[9; 32]).key_id());
    }
}
