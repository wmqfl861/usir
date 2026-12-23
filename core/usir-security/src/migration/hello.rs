// SPDX-License-Identifier: AGPL-3.0-only

//! The first message each phone sends the other: who it is, signed for this
//! channel (docs/protocol/wp4-migration.md, section 3).
//!
//! A key identity signs with its current key, which both phones make from the
//! seed. Any other account signs with the key of the device, which the other
//! phone asks the server for; what the server says is not enough on the new
//! phone, so the old one also commits itself to a number for the
//! [digits](super::digits).

use std::fmt;

use usir_types::{DeviceId, UserId};

use crate::b64;
use crate::canonical_json::{self, Object, Value};
use crate::signed::{self, FirstCheck, has_fields, is_v1, object_with, sig_encoding_ok};
use crate::signing::{self, PublicKey};

/// `ctx` of a hello.
pub const HELLO_CTX: &str = "usir:migration:v1";
/// Bytes of the handshake hash of a channel.
pub const HANDSHAKE_BYTES: usize = 32;
/// Bytes of a commitment.
pub const COMMIT_BYTES: usize = 32;

const FIELDS: [&str; 6] = ["ctx", "handshake", "role", "sig", "user_id", "v"];
const DEVICE: &str = "device_id";
const COMMIT: &str = "commit";

/// Which of the two phones one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The phone that has everything.
    Old,
    /// The phone it goes to.
    New,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Self::Old => "old",
            Self::New => "new",
        }
    }
}

/// What a phone says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Which of the two it is.
    pub role: Role,
    /// Its account.
    pub user_id: UserId,
    /// The handshake hash of the channel.
    pub handshake: [u8; HANDSHAKE_BYTES],
    /// Its device, whose key signs. `None` for a key identity.
    pub device_id: Option<DeviceId>,
    /// On the old phone of an account that is no key identity: what it is
    /// bound to for the digits.
    pub commit: Option<[u8; COMMIT_BYTES]>,
}

impl Hello {
    /// The object to sign, without its `sig`.
    pub fn to_object(&self) -> Object {
        let mut fields = vec![
            ("role", self.role.as_str().into()),
            ("user_id", self.user_id.as_str().into()),
            ("handshake", b64::encode(&self.handshake).into()),
        ];
        if let Some(device_id) = &self.device_id {
            fields.push((DEVICE, device_id.as_str().into()));
        }
        if let Some(commit) = &self.commit {
            fields.push((COMMIT, b64::encode(commit).into()));
        }
        object_with(HELLO_CTX, fields)
    }
}

/// The device that a hello has to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpectedDevice<'a> {
    /// None: the account is a key identity.
    NoDevice,
    /// This one: the old phone has it from the QR code.
    This(&'a DeviceId),
    /// Any other than this one: the new phone knows only itself.
    NotThis(&'a DeviceId),
}

/// What a phone expects of the other one's hello.
#[derive(Clone, Copy, Debug)]
pub struct Expected<'a> {
    /// Which of the two the other one is.
    pub role: Role,
    /// The account of both.
    pub user_id: &'a UserId,
    /// The handshake hash of the channel, as this phone has it.
    pub handshake: &'a [u8; HANDSHAKE_BYTES],
    /// The device.
    pub device: ExpectedDevice<'a>,
}

/// Why the phone at the other end is not the one it should be.
/// [`HelloError::code`] gives the reason code of
/// `contracts/testvectors/migration/hello.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelloError {
    /// Not an object, outside the limits of canonical JSON, other fields, or
    /// a field of the wrong kind.
    Malformed,
    /// `ctx` is not `usir:migration:v1`.
    WrongCtx,
    /// A later version of the format.
    UnsupportedVersion,
    /// The other phone says it is the same one of the two as this one.
    WrongRole,
    /// Another account.
    WrongAccount,
    /// Made for another channel.
    WrongHandshake,
    /// Not the device it should be.
    WrongDevice,
    /// `sig` is not 64 bytes of strict base64url.
    BadSigEncoding,
    /// The signature does not verify.
    BadSignature,
}

impl HelloError {
    /// The reason code of the test vectors.
    pub fn code(self) -> &'static str {
        match self {
            Self::Malformed => "malformed",
            Self::WrongCtx => "wrong_ctx",
            Self::UnsupportedVersion => "unsupported_version",
            Self::WrongRole => "wrong_role",
            Self::WrongAccount => "wrong_account",
            Self::WrongHandshake => "wrong_handshake",
            Self::WrongDevice => "wrong_device",
            Self::BadSigEncoding => "bad_sig_encoding",
            Self::BadSignature => "bad_signature",
        }
    }
}

impl From<FirstCheck> for HelloError {
    fn from(check: FirstCheck) -> Self {
        match check {
            FirstCheck::Malformed => Self::Malformed,
            FirstCheck::WrongCtx => Self::WrongCtx,
            FirstCheck::UnsupportedVersion => Self::UnsupportedVersion,
        }
    }
}

impl fmt::Display for HelloError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for HelloError {}

/// A hello that says what it should, but whose signature is still to be
/// checked: only then does it say anything.
#[derive(Debug)]
pub struct Unverified {
    value: Value,
    device_id: Option<DeviceId>,
    commit: Option<[u8; COMMIT_BYTES]>,
}

impl Unverified {
    /// The device it names, whose key verifies it; `None` for a key identity,
    /// whose current key does.
    pub fn device_id(&self) -> Option<&DeviceId> {
        self.device_id.as_ref()
    }

    /// Checks the signature with `public_key`, and gives what the old phone
    /// of an account that is no key identity is bound to for the digits.
    pub fn verify(self, public_key: &PublicKey) -> Result<Option<[u8; COMMIT_BYTES]>, HelloError> {
        signing::verify(&self.value, HELLO_CTX, public_key).map_err(|_| HelloError::BadSignature)?;
        Ok(self.commit)
    }
}

/// Reads the hello `text` and checks everything but its signature, in the
/// order of the protocol.
pub fn read(text: &str, expected: &Expected<'_>) -> Result<Unverified, HelloError> {
    use HelloError::Malformed;
    let value = canonical_json::parse(text).map_err(|_| Malformed)?;
    let object = signed::first_checks(&value, HELLO_CTX)?;
    if !has_fields(object, &FIELDS, &[DEVICE, COMMIT]) || !is_v1(object.get("v")) {
        return Err(Malformed);
    }
    let string = |field: &str| object.get(field).map(|value| value.as_str().ok_or(Malformed));
    let required = |field: &str| string(field).unwrap_or(Err(Malformed));
    let (role, user_id) = (required("role")?, required("user_id")?);
    let handshake = b64::decode_array::<HANDSHAKE_BYTES>(required("handshake")?).ok_or(Malformed)?;
    let device_id = string(DEVICE).transpose()?.map(DeviceId::new);
    let commit = string(COMMIT)
        .transpose()?
        .map(|commit| b64::decode_array::<COMMIT_BYTES>(commit).ok_or(Malformed))
        .transpose()?;
    if role != Role::Old.as_str() && role != Role::New.as_str() {
        return Err(Malformed);
    }
    // What a hello has besides follows from what the account is and which of
    // the two phones it is of, as this phone knows both.
    let named = !matches!(expected.device, ExpectedDevice::NoDevice);
    let commits = named && role == Role::Old.as_str();
    if device_id.is_some() != named || commit.is_some() != commits {
        return Err(Malformed);
    }
    if role != expected.role.as_str() {
        return Err(HelloError::WrongRole);
    }
    if user_id != expected.user_id.as_str() {
        return Err(HelloError::WrongAccount);
    }
    if handshake != *expected.handshake {
        return Err(HelloError::WrongHandshake);
    }
    let right = match (expected.device, &device_id) {
        (ExpectedDevice::This(expected), Some(device_id)) => device_id == expected,
        (ExpectedDevice::NotThis(own), Some(device_id)) => device_id != own,
        _ => true,
    };
    if !right {
        return Err(HelloError::WrongDevice);
    }
    if !sig_encoding_ok(object) {
        return Err(HelloError::BadSigEncoding);
    }
    Ok(Unverified {
        value,
        device_id,
        commit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::IdentitySeed;

    const HANDSHAKE: [u8; HANDSHAKE_BYTES] = [9; HANDSHAKE_BYTES];

    fn seed(number: u8) -> IdentitySeed {
        IdentitySeed::from_bytes([number; 16])
    }

    fn hello(device: Option<&str>, commit: Option<u8>) -> Hello {
        Hello {
            role: Role::Old,
            user_id: UserId::new("@ualiceaaaaaaaaaaaaa:hs1.usir.test"),
            handshake: HANDSHAKE,
            device_id: device.map(DeviceId::new),
            commit: commit.map(|byte| [byte; COMMIT_BYTES]),
        }
    }

    /// `hello`, signed with the key of seed 1.
    fn text(hello: &Hello) -> String {
        let mut object = hello.to_object();
        seed(1).identity_key().sign(&mut object).unwrap();
        Value::Object(object).to_canonical().unwrap()
    }

    fn check(sent: &Hello, expected: &Expected<'_>, key: u8) -> Result<Option<[u8; COMMIT_BYTES]>, HelloError> {
        let key = seed(key).identity_key().public_key();
        read(&text(sent), expected)?.verify(&key)
    }

    #[test]
    fn a_hello_is_for_one_channel_and_one_side_of_it() {
        let sent = hello(None, None);
        let expected = Expected {
            role: Role::Old,
            user_id: &sent.user_id,
            handshake: &HANDSHAKE,
            device: ExpectedDevice::NoDevice,
        };
        assert_eq!(check(&sent, &expected, 1), Ok(None));
        assert_eq!(check(&sent, &expected, 2), Err(HelloError::BadSignature));

        let role = Role::New;
        assert_eq!(
            check(&sent, &Expected { role, ..expected }, 1),
            Err(HelloError::WrongRole)
        );
        let user_id = &UserId::new("@ubobaaaaaaaaaaaaaaa:hs1.usir.test");
        let other = Expected { user_id, ..expected };
        assert_eq!(check(&sent, &other, 1), Err(HelloError::WrongAccount));
        let handshake = &[8; HANDSHAKE_BYTES];
        let other = Expected { handshake, ..expected };
        assert_eq!(check(&sent, &other, 1), Err(HelloError::WrongHandshake));
    }

    #[test]
    fn devices_are_named_only_without_a_key_identity() {
        let (old, new) = (DeviceId::new("OLDPHONE"), DeviceId::new("NEWPHONE"));
        let sent = hello(Some("OLDPHONE"), Some(5));
        let expected = Expected {
            role: Role::Old,
            user_id: &sent.user_id,
            handshake: &HANDSHAKE,
            device: ExpectedDevice::NotThis(&new),
        };
        assert_eq!(check(&sent, &expected, 1), Ok(Some([5; COMMIT_BYTES])));
        for device in [ExpectedDevice::This(&new), ExpectedDevice::NotThis(&old)] {
            let other = Expected { device, ..expected };
            assert_eq!(check(&sent, &other, 1), Err(HelloError::WrongDevice));
        }

        let device = ExpectedDevice::NoDevice;
        let key_identity = Expected { device, ..expected };
        assert_eq!(check(&sent, &key_identity, 1), Err(HelloError::Malformed));
        for sent in [
            hello(None, None),
            hello(Some("OLDPHONE"), None),
            hello(None, Some(5)),
            Hello {
                role: Role::New,
                ..sent.clone()
            },
        ] {
            assert_eq!(check(&sent, &expected, 1), Err(HelloError::Malformed), "{sent:?}");
        }
        let new_phone = Hello {
            role: Role::New,
            ..hello(Some("NEWPHONE"), None)
        };
        let expected = Expected {
            role: Role::New,
            device: ExpectedDevice::This(&new),
            ..expected
        };
        assert_eq!(check(&new_phone, &expected, 1), Ok(None));
    }

    #[test]
    fn a_hello_has_nothing_else_in_it() {
        let sent = hello(None, None);
        let expected = Expected {
            role: Role::Old,
            user_id: &sent.user_id,
            handshake: &HANDSHAKE,
            device: ExpectedDevice::NoDevice,
        };
        let refused = |change: &dyn Fn(&mut Object)| {
            let mut object = sent.to_object();
            change(&mut object);
            let other_sig = object.remove("sig");
            seed(1).identity_key().sign(&mut object).unwrap();
            object.extend(other_sig.map(|sig| ("sig".to_owned(), sig)));
            let text = Value::Object(object).to_canonical().unwrap();
            let key = seed(1).identity_key().public_key();
            read(&text, &expected).and_then(|hello| hello.verify(&key)).unwrap_err()
        };
        let set = |field: &'static str, value: Value| {
            move |object: &mut Object| {
                object.insert(field.to_owned(), value.clone());
            }
        };
        assert_eq!(refused(&set("ctx", "usir:key-login:v1".into())), HelloError::WrongCtx);
        assert_eq!(refused(&set("v", 2.into())), HelloError::UnsupportedVersion);
        assert_eq!(refused(&set("v", "1".into())), HelloError::Malformed);
        assert_eq!(refused(&set("ts", 1.into())), HelloError::Malformed);
        assert_eq!(refused(&set("role", "both".into())), HelloError::Malformed);
        assert_eq!(refused(&set("user_id", 7.into())), HelloError::Malformed);
        assert_eq!(refused(&set("handshake", "CQkJ".into())), HelloError::Malformed);
        assert_eq!(refused(&set("sig", "AAAA".into())), HelloError::BadSigEncoding);
        assert_eq!(
            refused(&|object| {
                object.remove("handshake");
            }),
            HelloError::Malformed
        );
        for text in ["", "[]", "{}", "{\"v\":1,\"v\":1}"] {
            assert!(read(text, &expected).is_err(), "{text:?}");
        }
    }
}
