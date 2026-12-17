// SPDX-License-Identifier: AGPL-3.0-only

//! The Noise handshake and the session keys, with `snow`. No input or
//! output: [`super::secure`] moves the messages over a channel.

use std::fmt;
use std::sync::Arc;

use snow::params::{CipherChoice, DHChoice, HashChoice, NoiseParams};
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::{Cipher, Dh, Hash, Random};
use snow::{HandshakeState, StatelessTransportState};
use usir_types::transport::{LocalPublicKey, codes};
use usir_types::{ErrorKind, Result, Rng, UsirError};
use zeroize::Zeroizing;

use super::Binding;

/// The Noise protocol of WebRTC channels: pattern NNpsk0, X25519,
/// ChaCha20-Poly1305 and SHA-256.
pub const NOISE_PROTOCOL_WEBRTC: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";

/// The Noise protocol of face-to-face channels: pattern NKpsk0, the same
/// functions. The listening phone's static public key is in the QR code.
pub const NOISE_PROTOCOL_LOCAL: &str = "Noise_NKpsk0_25519_ChaChaPoly_SHA256";

/// The length of each of the two handshake messages: an ephemeral public
/// key and the authentication tag of the empty payload.
pub const HANDSHAKE_MESSAGE_LEN: usize = 32 + TAG_LEN;

/// The authentication tag that every encrypted message carries.
pub const TAG_LEN: usize = 16;

/// The largest Noise message.
pub const MAX_MESSAGE_LEN: usize = 65_535;

/// Which side of the handshake this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Sends the first message: the side that sent the offer, or the phone
    /// that dials a face-to-face invite.
    Initiator,
    /// Answers it.
    Responder,
}

/// The error of every way a handshake can fail. It says nothing about which
/// part did not match, to the user or to the peer.
pub(crate) fn handshake_failed() -> UsirError {
    UsirError::new(ErrorKind::Network, codes::CONNECT_FAILED, "the handshake failed")
}

/// The static key pair of a phone that listens for a face-to-face channel:
/// new for each invite, the private key never leaves this value. `Debug`
/// shows neither key.
pub struct StaticKeypair {
    private: Zeroizing<Vec<u8>>,
    public: LocalPublicKey,
}

impl fmt::Debug for StaticKeypair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StaticKeypair(<hidden>)")
    }
}

impl StaticKeypair {
    /// A new X25519 key pair. `rng` must be cryptographically secure
    /// outside tests.
    pub fn generate(rng: Arc<dyn Rng>) -> Result<Self> {
        let params: NoiseParams = NOISE_PROTOCOL_LOCAL.parse().map_err(internal)?;
        let keypair = snow::Builder::with_resolver(params, Box::new(Resolver { rng }))
            .generate_keypair()
            .map_err(internal)?;
        let public: [u8; LocalPublicKey::LEN] = keypair
            .public
            .as_slice()
            .try_into()
            .map_err(|_| UsirError::internal("an X25519 public key is 32 bytes"))?;
        Ok(Self {
            private: Zeroizing::new(keypair.private.clone()),
            public: LocalPublicKey::from_bytes(public),
        })
    }

    /// The public key, for the invite.
    pub fn public_key(&self) -> LocalPublicKey {
        self.public
    }
}

/// One side of the handshake of C5, from start to the session keys.
///
/// The payloads of both messages are empty in version 1: the prologue and
/// the pre-shared key carry everything the two sides agree on.
pub struct Handshake {
    state: HandshakeState,
}

impl fmt::Debug for Handshake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handshake")
            .field("initiator", &self.state.is_initiator())
            .field("finished", &self.state.is_handshake_finished())
            .finish_non_exhaustive()
    }
}

impl Handshake {
    /// Starts the handshake for `binding`. The ephemeral key comes from
    /// `rng`, which must be cryptographically secure outside tests.
    /// `listening` is the static key pair of the responder of a
    /// face-to-face channel, whose public key is the binding's, and `None`
    /// otherwise; anything else fails with `USIR_CLIENT_INVALID_INPUT`.
    pub fn new(binding: &Binding, role: Role, listening: Option<&StaticKeypair>, rng: Arc<dyn Rng>) -> Result<Self> {
        let prologue = binding.prologue()?;
        let psk = binding.psk();
        let params: NoiseParams = binding.noise_protocol().parse().map_err(internal)?;
        let mut builder = snow::Builder::with_resolver(params, Box::new(Resolver { rng }))
            .prologue(&prologue)
            .map_err(internal)?
            .psk(0, &psk)
            .map_err(internal)?;
        match (binding, role, listening) {
            (Binding::WebRtc { .. }, _, None) => {}
            (Binding::Local { public_key, .. }, Role::Initiator, None) => {
                builder = builder.remote_public_key(public_key.as_bytes()).map_err(internal)?;
            }
            (Binding::Local { public_key, .. }, Role::Responder, Some(keypair)) if keypair.public == *public_key => {
                builder = builder.local_private_key(&keypair.private).map_err(internal)?;
            }
            _ => {
                return Err(UsirError::invalid_input(
                    "only the listening side of a face-to-face channel has a static key, its own",
                ));
            }
        }
        let state = match role {
            Role::Initiator => builder.build_initiator(),
            Role::Responder => builder.build_responder(),
        }
        .map_err(internal)?;
        Ok(Self { state })
    }

    /// Whether this side sends the next message.
    pub fn is_my_turn(&self) -> bool {
        self.state.is_my_turn()
    }

    /// Whether both messages have been sent or received.
    pub fn is_finished(&self) -> bool {
        self.state.is_handshake_finished()
    }

    /// The next message to send.
    pub fn write_message(&mut self) -> Result<Vec<u8>> {
        let mut message = vec![0u8; HANDSHAKE_MESSAGE_LEN];
        let len = self
            .state
            .write_message(&[], &mut message)
            .map_err(|_| handshake_failed())?;
        message.truncate(len);
        Ok(message)
    }

    /// Reads the peer's message. Fails if it does not authenticate, which
    /// happens when the two sides do not have the same binding, or if it
    /// carries a payload.
    pub fn read_message(&mut self, message: &[u8]) -> Result<()> {
        if message.len() != HANDSHAKE_MESSAGE_LEN {
            return Err(handshake_failed());
        }
        let mut payload = [0u8; HANDSHAKE_MESSAGE_LEN];
        match self.state.read_message(message, &mut payload) {
            Ok(0) => Ok(()),
            _ => Err(handshake_failed()),
        }
    }

    /// The handshake hash so far.
    pub fn handshake_hash(&self) -> [u8; 32] {
        let mut hash = [0u8; 32];
        hash.copy_from_slice(self.state.get_handshake_hash());
        hash
    }

    /// The session keys, once both messages are through.
    pub fn finish(self) -> Result<SessionKeys> {
        if !self.state.is_handshake_finished() {
            return Err(UsirError::internal("the handshake is not finished"));
        }
        let hash = self.handshake_hash();
        let initiator = self.state.is_initiator();
        let state = self.state.into_stateless_transport_mode().map_err(internal)?;
        Ok(SessionKeys { state, initiator, hash })
    }
}

/// The keys of a session, one for each direction. Every message carries a
/// nonce that is not sent: the count of messages before it in the same
/// direction, from 0.
pub struct SessionKeys {
    state: StatelessTransportState,
    initiator: bool,
    hash: [u8; 32],
}

impl fmt::Debug for SessionKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionKeys")
            .field("initiator", &self.initiator)
            .finish_non_exhaustive()
    }
}

impl SessionKeys {
    /// Encrypts the frame with the given nonce. The frame is at most
    /// [`MAX_MESSAGE_LEN`] minus [`TAG_LEN`] bytes.
    pub fn encrypt(&self, nonce: u64, frame: &[u8]) -> Result<Vec<u8>> {
        if frame.len() > MAX_MESSAGE_LEN - TAG_LEN {
            return Err(UsirError::invalid_input("the frame is too large"));
        }
        let mut message = vec![0u8; frame.len() + TAG_LEN];
        let len = self.state.write_message(nonce, frame, &mut message).map_err(internal)?;
        message.truncate(len);
        Ok(message)
    }

    /// Decrypts a message of the peer with the given nonce. `None` if it
    /// does not authenticate.
    pub fn decrypt(&self, nonce: u64, message: &[u8]) -> Option<Vec<u8>> {
        if message.len() < TAG_LEN || message.len() > MAX_MESSAGE_LEN {
            return None;
        }
        let mut frame = vec![0u8; message.len()];
        let len = self.state.read_message(nonce, message, &mut frame).ok()?;
        frame.truncate(len);
        Some(frame)
    }

    /// Whether this side started the handshake.
    pub fn is_initiator(&self) -> bool {
        self.initiator
    }

    /// The handshake hash: the same on both sides, unique to the session.
    pub fn handshake_hash(&self) -> &[u8; 32] {
        &self.hash
    }
}

fn internal(error: snow::Error) -> UsirError {
    UsirError::internal(format!("noise: {error}"))
}

/// snow's own primitives, with the ephemeral keys drawn from our `Rng`.
struct Resolver {
    rng: Arc<dyn Rng>,
}

impl CryptoResolver for Resolver {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        Some(Box::new(FromRng(self.rng.clone())))
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        DefaultResolver.resolve_dh(choice)
    }

    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        DefaultResolver.resolve_cipher(choice)
    }
}

struct FromRng(Arc<dyn Rng>);

impl Random for FromRng {
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> std::result::Result<(), snow::Error> {
        self.0.fill_bytes(dest);
        Ok(())
    }
}
