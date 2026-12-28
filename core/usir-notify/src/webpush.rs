// SPDX-License-Identifier: AGPL-3.0-only

//! Reading what comes as a web push (RFC 8030): the signals to an Android
//! phone, through Google's push service or the one of the user's UnifiedPush
//! distributor.
//!
//! The push gateway encrypts them for this phone (RFC 8291), so the service in
//! between reads nothing. The keys are made here. The secret ones stay in the
//! secret store and in this library: Kotlin hands over what has arrived as it
//! is, and learns only which message it is about.

use std::fmt;

use aws_lc_rs::aead::{AES_128_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::agreement::{ECDH_P256, PrivateKey, PublicKey, UnparsedPublicKey, agree};
use aws_lc_rs::encoding::{AsBigEndian, EcPrivateKeyBin};
use aws_lc_rs::error::Unspecified;
use aws_lc_rs::hkdf::{HKDF_SHA256, KeyType, Salt};
use aws_lc_rs::rand;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use usir_types::{DeviceId, EventId, Result, RoomId, SecretBytes, SecretStore, UsirError};
use zeroize::Zeroizing;

/// The name of the keys in the secret store: the private one, the
/// authentication secret, then the ID of the device that has them.
const SECRET_NAME: &str = "push.keys";

/// The lengths of a private key, of a public one and of the authentication
/// secret.
const PRIVATE: usize = 32;
const PUBLIC: usize = 65;
const AUTH: usize = 16;

/// The keys that web pushes to this phone are encrypted for. Every login has
/// its own: what still arrives for an earlier one cannot be read then, and
/// nobody can tell by the keys that two accounts were on the same phone.
pub struct PushKeys {
    private: PrivateKey,
    public: PublicKey,
    auth: Zeroizing<[u8; AUTH]>,
    /// The device that this phone was when they were made.
    device: DeviceId,
}

/// Never shows them.
impl fmt::Debug for PushKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PushKeys")
    }
}

impl PushKeys {
    /// The keys of this phone, or `None` while it has none that can be used.
    pub async fn find(secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let kept = secrets.get(SECRET_NAME).await?;
        Ok(kept.and_then(|kept| Self::from_secret(kept.expose())))
    }

    /// The keys of `device`, which this phone is; the first call makes them.
    /// One call at a time: two at once would make different ones, and only
    /// one of them would stay.
    pub(crate) async fn find_or_make(secrets: &dyn SecretStore, device: &DeviceId) -> Result<Self> {
        if let Some(keys) = Self::find(secrets).await?
            && keys.device == *device
        {
            return Ok(keys);
        }
        let failed = |_| UsirError::internal("make the keys for web push");
        let private = PrivateKey::generate(&ECDH_P256).map_err(failed)?;
        let mut auth = Zeroizing::new([0; AUTH]);
        rand::fill(&mut *auth).map_err(failed)?;
        let bytes: EcPrivateKeyBin<'_> = private.as_be_bytes().map_err(failed)?;
        let secret = SecretBytes::new([bytes.as_ref(), &*auth, device.as_str().as_bytes()].concat());
        secrets.put(SECRET_NAME, secret).await?;
        Ok(Self {
            public: private.compute_public_key().map_err(failed)?,
            private,
            auth,
            device: device.clone(),
        })
    }

    /// Whether `device`, which this phone is, has any: the app makes them when
    /// it registers for push.
    #[cfg(any(target_os = "android", test))]
    pub(crate) async fn are_of(secrets: &dyn SecretStore, device: &DeviceId) -> Result<bool> {
        Ok(Self::find(secrets).await?.is_some_and(|keys| keys.device == *device))
    }

    /// Nobody is logged in on this phone any more.
    pub(crate) async fn forget(secrets: &dyn SecretStore) -> Result<()> {
        secrets.delete(SECRET_NAME).await
    }

    fn from_secret(secret: &[u8]) -> Option<Self> {
        let (private, rest) = secret.split_at_checked(PRIVATE)?;
        let (auth, device) = rest.split_first_chunk::<AUTH>()?;
        let private = PrivateKey::from_private_key(&ECDH_P256, private).ok()?;
        Some(Self {
            public: private.compute_public_key().ok()?,
            private,
            auth: Zeroizing::new(*auth),
            device: std::str::from_utf8(device).ok()?.into(),
        })
    }

    /// The public key as a registration names it (`p256dh`): the uncompressed
    /// point, base64url without padding.
    pub fn public_key(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.public.as_ref())
    }

    /// The authentication secret as a registration names it, written the same
    /// way.
    pub fn auth(&self) -> String {
        URL_SAFE_NO_PAD.encode(*self.auth)
    }

    /// Which message `push` is about, the body of a web push as it arrived.
    /// Fails for one that was not encrypted for this phone, and for one that
    /// names no message.
    pub fn read(&self, push: &[u8]) -> Result<Signal> {
        let text = self
            .open(push)
            .map_err(|_| UsirError::invalid_input("the push is not for this phone"))?;
        serde_json::from_slice(&text).map_err(|_| UsirError::invalid_input("the push names no message"))
    }

    /// The text in `push`: a header (RFC 8188, section 2.1), then one record.
    fn open(&self, push: &[u8]) -> std::result::Result<Vec<u8>, Unspecified> {
        let (salt, rest) = push.split_first_chunk::<16>().ok_or(Unspecified)?;
        let (record_size, rest) = rest.split_first_chunk::<4>().ok_or(Unspecified)?;
        let (&key_length, rest) = rest.split_first().ok_or(Unspecified)?;
        let (sender, record) = rest.split_first_chunk::<PUBLIC>().ok_or(Unspecified)?;
        // What needs a second record is no web push.
        if usize::from(key_length) != PUBLIC || record.len() as u64 > u32::from_be_bytes(*record_size).into() {
            return Err(Unspecified);
        }

        let sender_key = UnparsedPublicKey::new(&ECDH_P256, sender);
        let keys = agree(&self.private, sender_key, Unspecified, |shared| {
            let mut input = Zeroizing::new([0; 32]);
            Salt::new(HKDF_SHA256, &*self.auth)
                .extract(shared)
                .expand(&[b"WebPush: info\0", self.public.as_ref(), sender], HKDF_SHA256)?
                .fill(&mut *input)?;
            Ok(Salt::new(HKDF_SHA256, salt).extract(&*input))
        })?;
        let key = keys.expand(&[b"Content-Encoding: aes128gcm\0"], &AES_128_GCM)?;
        let mut nonce = [0; NONCE_LEN];
        keys.expand(&[b"Content-Encoding: nonce\0"], NonceLength)?
            .fill(&mut nonce)?;

        let mut text = record.to_vec();
        let length = LessSafeKey::new(UnboundKey::from(key))
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut text)?
            .len();
        text.truncate(length);
        // Behind the text a 2 ends the last record, then zeros fill it up.
        while text.last() == Some(&0) {
            text.pop();
        }
        match text.pop() {
            Some(2) => Ok(text),
            _ => Err(Unspecified),
        }
    }
}

/// What the gateway does, for tests.
#[cfg(any(test, all(target_os = "android", debug_assertions)))]
impl PushKeys {
    /// `text` in a push for these keys.
    pub(crate) fn seal(&self, text: &[u8]) -> Vec<u8> {
        self.seal_record(&[text, &[2]].concat(), 4096)
    }

    /// A push with one record, `text` with the delimiter and the padding in it.
    fn seal_record(&self, text: &[u8], record_size: u32) -> Vec<u8> {
        let private = PrivateKey::generate(&ECDH_P256).unwrap();
        let sender = private.compute_public_key().unwrap();
        let receiver = UnparsedPublicKey::new(&ECDH_P256, self.public.as_ref());
        let salt = [7; 16];
        let keys = agree(&private, receiver, Unspecified, |shared| {
            let mut input = [0; 32];
            let info = [b"WebPush: info\0", self.public.as_ref(), sender.as_ref()];
            Salt::new(HKDF_SHA256, &*self.auth)
                .extract(shared)
                .expand(&info, HKDF_SHA256)?
                .fill(&mut input)?;
            Ok(Salt::new(HKDF_SHA256, &salt).extract(&input))
        })
        .unwrap();
        let key = keys.expand(&[b"Content-Encoding: aes128gcm\0"], &AES_128_GCM).unwrap();
        let mut nonce = [0; NONCE_LEN];
        let info: [&[u8]; 1] = [b"Content-Encoding: nonce\0"];
        keys.expand(&info, NonceLength).unwrap().fill(&mut nonce).unwrap();
        let mut record = text.to_vec();
        LessSafeKey::new(UnboundKey::from(key))
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut record)
            .unwrap();
        [&salt, &record_size.to_be_bytes()[..], &[65], sender.as_ref(), &record].concat()
    }
}

struct NonceLength;

impl KeyType for NonceLength {
    fn len(&self) -> usize {
        NONCE_LEN
    }
}

/// What a push says (`contracts/events/push/README.md`): in which room which
/// event has come.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signal {
    /// The room.
    pub room_id: RoomId,
    /// The event.
    pub event_id: EventId,
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use usir_testkit::platform::MemorySecretStore;

    use super::*;

    fn decode(text: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(text).unwrap()
    }

    /// The receiver of the example in RFC 8291.
    fn receiver() -> PushKeys {
        let private = decode("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94");
        let auth = decode("BTBZMqHH6r4Tts7J_aSIgg");
        PushKeys::from_secret(&[private, auth].concat()).unwrap()
    }

    #[test]
    fn the_example_of_the_rfc() {
        let keys = receiver();
        assert_eq!(
            keys.public_key(),
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4"
        );
        assert_eq!(keys.auth(), "BTBZMqHH6r4Tts7J_aSIgg");
        let push = decode(
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6\
             PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN",
        );
        assert_eq!(keys.open(&push).unwrap(), b"When I grow up, I want to be a watermelon");
    }

    #[test]
    fn a_signal() {
        let keys = receiver();
        let text = br#"{"room_id":"!room:a.usir.test","event_id":"$event"}"#;
        let expected = Signal {
            room_id: "!room:a.usir.test".into(),
            event_id: "$event".into(),
        };
        for padding in [&[2][..], &[2, 0, 0, 0]] {
            let push = keys.seal_record(&[text, padding].concat(), 4096);
            assert_eq!(keys.read(&push).unwrap(), expected);
        }
        // Not JSON, and nothing about a message.
        for text in [
            &b"hello"[..],
            br#"{"unread":2}"#,
            br#"{"room_id":"!room:a.usir.test"}"#,
            b"",
        ] {
            let push = keys.seal(text);
            assert_eq!(keys.read(&push).unwrap_err().message, "the push names no message");
        }
    }

    #[test]
    fn what_is_not_for_this_phone() {
        let keys = receiver();
        let push = keys.seal(b"{}");
        assert!(keys.open(&push).is_ok());

        // Other keys, and only another authentication secret.
        let other = block_on(PushKeys::find_or_make(&MemorySecretStore::new(), &"PHONE".into())).unwrap();
        assert!(other.open(&push).is_err());
        let mut secret = decode("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94");
        secret.extend([0; AUTH]);
        assert!(PushKeys::from_secret(&secret).unwrap().open(&push).is_err());

        // Cut off anywhere, or changed anywhere but in the size of a record.
        for length in 0..push.len() {
            assert!(keys.open(&push[..length]).is_err(), "{length} bytes");
        }
        for at in (0..push.len()).filter(|at| !(16..20).contains(at)) {
            let mut changed = push.clone();
            changed[at] ^= 1;
            assert!(keys.open(&changed).is_err(), "byte {at}");
        }

        // More than one record, and one that is not the last.
        assert!(keys.open(&keys.seal_record(b"{}\x02", 18)).is_err());
        assert!(keys.open(&keys.seal_record(b"{}\x01", 4096)).is_err());
        assert!(keys.open(&keys.seal_record(b"\0\0\0", 4096)).is_err());
    }

    #[test]
    fn a_login_keeps_its_keys() {
        let secrets = MemorySecretStore::new();
        let make = async |device: &str| {
            let keys = PushKeys::find_or_make(&secrets, &device.into()).await.unwrap();
            (keys.public_key(), keys.auth())
        };
        let find = async || PushKeys::find(&secrets).await.unwrap();
        block_on(async {
            assert!(find().await.is_none());
            let first = make("PHONE").await;
            assert_eq!(make("PHONE").await, first);
            let kept = find().await.unwrap();
            assert_eq!((kept.public_key(), kept.auth()), first);
            assert_eq!(format!("{kept:?}"), "PushKeys");

            // The user logs in again, then logs out.
            let second = make("AGAIN").await;
            assert!(second.0 != first.0 && second.1 != first.1);
            assert_eq!(make("AGAIN").await, second);
            PushKeys::forget(&secrets).await.unwrap();
            assert!(find().await.is_none());
            assert_ne!(make("AGAIN").await, second);

            // Something else under the name counts as none.
            for bad in [vec![1; 47], vec![0; 48], [vec![1; 48], vec![0xff]].concat(), Vec::new()] {
                secrets.put(SECRET_NAME, SecretBytes::new(bad)).await.unwrap();
                assert!(find().await.is_none());
            }
            let fresh = make("PHONE").await;
            assert_eq!(find().await.unwrap().public_key(), fresh.0);
        });
    }
}
