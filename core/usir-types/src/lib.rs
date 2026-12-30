// SPDX-License-Identifier: AGPL-3.0-only

//! Interfaces between the modules of the U社 core library (contract C2) and the
//! types they share.
//!
//! Every module depends only on this crate, never on another module's
//! implementation; the real implementations are assembled in `usir-core`, and
//! every interface has an in-memory fake in `usir-testkit`. Interfaces are
//! object safe and used as `Arc<dyn Interface>`; subscriptions return a
//! [`BoxStream`]. No matrix-sdk or ruma type appears here, so that an SDK
//! upgrade only touches `usir-matrix`.
//!
//! One file per interface, changed by the work package that defines it
//! (`OWNERS.yaml`; C1 and C2 are not frozen, see `CONTRIBUTING.md`):
//!
//! | Interface | File | Defined by |
//! | --- | --- | --- |
//! | [`MatrixGateway`], [`Devices`] | `matrix.rs` | WP3 (minimal version by 0B) |
//! | [`CryptoGateway`] | `crypto.rs`, `verification.rs` | WP3; WP4 the verification of devices |
//! | [`ServerApi`] | `server_api.rs` | WP3 |
//! | [`Archive`] | `archive.rs` | WP3 |
//! | [`ConversationBackend`] | `conversation.rs` | WP3; WP5 implements direct chats |
//! | [`Transport`] | `transport.rs` | WP5 |
//! | [`Signaling`] | `signaling.rs` | WP5 |
//! | [`IdentityProvider`] | `identity.rs` | WP4 |
//! | [`SecretStore`] | `secret_store.rs` | WP3 (Linux), WP9 (native) |
//! | [`Pushers`], [`PushRules`] | `push.rs` | WP9 |
//! | [`Uploads`], [`Downloads`] | `media.rs` | WP5; WP8 implements them |
//! | [`Clock`], [`Rng`], [`Connectivity`], [`AppLifecycle`] | `clock.rs`, `rng.rs`, `connectivity.rs`, `lifecycle.rs` | WP3 |
//!
//! Each interface only has the methods its definer needs to start; the
//! documentation of each lists what the definer still adds.
//!
//! Two files are no interfaces but formats of C7 that more than one module
//! reads: [`canonical_json`] (`contracts/formats/signing.md`, by WP4), and
//! [`key_rotation`], the transition secret of a key rotation, which the
//! implementations of [`CryptoGateway`] share. The implementations of
//! [`MatrixGateway`] share [`room_creation`], what the ID of a room proves;
//! [`community`] has what names a community, [`report`] why something is
//! reported, and [`media`] what [`MatrixGateway`] and [`ServerApi`] say about
//! files. With the feature `tls` there is `tls`, which both ask what is wrong
//! with a certificate.

pub mod archive;
pub mod canonical_json;
pub mod clock;
pub mod community;
pub mod connectivity;
pub mod constants;
pub mod content;
pub mod conversation;
pub mod crypto;
pub mod error;
pub mod error_codes;
pub mod identity;
pub mod ids;
pub mod key_rotation;
pub mod lifecycle;
pub mod matrix;
pub mod media;
pub mod push;
pub mod report;
pub mod rng;
pub mod room_creation;
pub mod secret_store;
pub mod server_api;
pub mod signaling;
pub mod time;
#[cfg(feature = "tls")]
pub mod tls;
pub mod transport;
pub mod verification;

/// A boxed stream, the return type of every subscription in C2.
pub use futures::stream::BoxStream;

pub use archive::Archive;
pub use clock::{Clock, Moment, ServerTime};
pub use community::{CommunityRef, JoinMode};
pub use connectivity::{Connectivity, NetworkState};
pub use conversation::ConversationBackend;
pub use crypto::{CryptoGateway, DeviceKey, MasterKey};
pub use error::{ErrorKind, ErrorParams, Result, UsirError};
pub use identity::IdentityProvider;
pub use ids::{ConversationId, DeviceId, EventId, FileId, MessageId, RoomId, RoomKeyId, UserId};
pub use lifecycle::{AppLifecycle, LifecycleState};
pub use matrix::{Devices, MatrixGateway};
pub use media::{Downloads, MediaUri, Uploads};
pub use push::{PushRules, Pushers};
pub use report::ReportReason;
pub use rng::Rng;
pub use room_creation::RoomCreation;
pub use secret_store::{SecretAccess, SecretBytes, SecretStore};
pub use server_api::{ServerApi, Servers};
pub use signaling::Signaling;
pub use time::Timestamp;
pub use transport::{ConnectionKind, Transport};
