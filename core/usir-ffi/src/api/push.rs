// SPDX-License-Identifier: AGPL-3.0-only

//! [`PushApi`]: Registering and unregistering push, handling a push signal in the foreground, and the unread count on the app icon.
//!
//! Defined and implemented by WP9, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # How notices arrive
//!
//! While the app is not open the account's server tells the phone, through
//! the push service of its system, that something has arrived in a room.
//! Native code gets the message, decrypts it and shows the notice, without
//! the app. This interface is for what has to happen in the app: the server
//! has to know where to reach the phone ([`PushApi::register`]), and a signal
//! can come, or a notice be tapped, while the app is open.
//!
//! An Android phone gets the signals as web pushes, encrypted for this app.
//! The keys for that are made and kept in the core library, which also reads
//! what arrives; the native code hands it over as it is.
//!
//! The code for the phone's system (`app/lib/platform/`) uses these
//! functions. The pages use [`PushApi::state`] only, to show in the settings
//! how notices arrive. What notices show, and whether peers may ask this
//! account to come online, is in `SettingsApi`; muting is a matter of each
//! conversation.
//!
//! On an Android phone that no push service reaches, the user can have the
//! app keep a connection to the server instead. Native code does that alone
//! (docs/adr/0027): nothing is registered with the server, so
//! [`PushApi::state`] knows nothing of it. `app/lib/platform/push.dart` tells
//! the page whether it is on.
//!
//! # Error codes
//!
//! Besides those of every module (`USIR_CLIENT_*`):
//!
//! - `USIR_PUSH_SERVICE_NOT_SUPPORTED` (`Unsupported`): the project's push
//!   gateway does not send to the push service that the user's UnifiedPush
//!   distributor uses (`push_services` in `contracts/constants.yaml`). The
//!   app says that notices cannot come this way: the user can install
//!   another distributor or have the app stay connected.
//!
//! The functions with a stream never fail.

use std::fmt;
use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_core::online::Place;
use usir_notify::push;
use usir_types::{RoomId, UsirError};

use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::session::follow;

/// Where the push service of this phone finds it, as the phone's system says.
/// Whoever knows it can have something sent to the phone, so it is never
/// logged or shown.
#[derive(Clone, PartialEq, Eq)]
pub enum PushTarget {
    /// Apple's push service.
    Apple {
        /// The device token.
        token: Vec<u8>,
        /// Whether the app was installed by Xcode, and has a token of Apple's
        /// sandbox.
        sandbox: bool,
    },
    /// One that takes web pushes: Google's, on phones that have its services,
    /// or the one that the user's UnifiedPush distributor uses.
    WebPush {
        /// The address that belongs to this phone (the endpoint). It has to be
        /// one that takes pushes from the holder of the constant
        /// `push_vapid_public_key` only.
        endpoint: String,
    },
}

/// Shows none of it.
impl fmt::Debug for PushTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Apple { .. } => "Apple",
            Self::WebPush { .. } => "WebPush",
        })
    }
}

/// By which way the signals come to this phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PushWay {
    /// Apple's push service.
    Apple,
    /// Google's push service.
    Google,
    /// The push service of a UnifiedPush distributor, which the app names,
    /// because the user chose it.
    UnifiedPush {
        /// The host of the push service, such as `ntfy.sh`.
        service: String,
    },
}

/// How notices come to this phone while the app is not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushState {
    /// By which way; `None` while there is none: the user has not allowed
    /// notices, the phone has no push service, or its answer is not here yet.
    /// The platform code knows which.
    pub way: Option<PushWay>,
    /// Whether the account's server knows it. If not, the core library is
    /// telling it, which can take until the phone is online again.
    pub registered: bool,
}

/// What the user goes to after tapping a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticePlace {
    /// A private chat, or the request for one.
    Chat {
        /// See `ChatSummary::chat_id`.
        chat_id: String,
    },
    /// A channel of a community.
    Channel {
        /// See `CommunityView::community_id`.
        community_id: String,
        /// See `ChannelView::key`.
        channel_id: String,
    },
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct PushApi {
    core: Arc<Core>,
}

impl PushApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// The signals for the account of this phone go to `target` from now on,
    /// and no longer where they went before. The app calls it whenever the
    /// system names a target, which it does at every start, also when it is
    /// the same: the server can have dropped the registration.
    ///
    /// Returns before the server knows; [`Self::state`] tells when it does. A
    /// target counts for whichever account is logged in, also for one that
    /// logs in later. Fails with `USIR_PUSH_SERVICE_NOT_SUPPORTED`, and with
    /// `USIR_CLIENT_INVALID_INPUT` when the target is malformed; the target
    /// before it stays then.
    pub async fn register(&self, target: PushTarget) -> Result<(), UsirError> {
        self.core.push.set_target(Some(target.into()))
    }

    /// No signals go to this phone any more: the system has withdrawn the
    /// target, or the user wants it so. Logging out ends the registration by
    /// itself.
    pub async fn unregister(&self) -> Result<(), UsirError> {
        self.core.push.set_target(None)
    }

    /// How notices come to this phone: how it is now first, then every
    /// change.
    pub fn state(&self, sink: StreamSink<PushState>) -> Result<(), UsirError> {
        let listener = move |state| sink.add(state).is_ok();
        let states = self.core.push.states();
        self.core
            .runtime
            .spawn(follow(states, |state| PushState::from(state), listener));
        Ok(())
    }

    /// A signal came while the app is in the foreground. The message comes
    /// with the next sync, if it is not here yet.
    ///
    /// Returns whether to show a notice all the same: not when the user is in
    /// that conversation, wherever in it, also with another page on top. This
    /// does not say whether `event_id` is worth one: the native code looks at
    /// the event itself before it shows a notice.
    pub async fn received(&self, room_id: String, event_id: String) -> Result<bool, UsirError> {
        let _ = event_id;
        Ok(!self.core.is_on_screen(&RoomId::new(room_id)))
    }

    /// Where a tap on the notice about `room_id` leads; `None` when this
    /// account has no such conversation (any more), and the app just opens.
    /// Right after the app starts it waits until the core library has asked
    /// the server for what is new, a few seconds at most.
    pub async fn place_of(&self, room_id: String) -> Result<Option<NoticePlace>, UsirError> {
        let place = self.core.online.place_of(&RoomId::new(room_id)).await;
        Ok(place.map(Into::into))
    }

    /// The number on the app's icon: how it is now first, then every change.
    /// It counts what the app itself shows as unread in conversations that are
    /// not muted, and it is 0 without an account. What notices told of while
    /// the app was closed counts from the start, also before the app has it.
    ///
    /// The app puts each number on the icon, also one that is the same as the
    /// one before: a notice may have put another there.
    pub fn badge(&self, sink: StreamSink<u32>) -> Result<(), UsirError> {
        let unread = self.core.online.unread();
        self.core.forward(unread, sink);
        Ok(())
    }

    /// Which of `room_ids` have messages that the user has not read yet: a
    /// notice stays until its conversation is read. The app asks after each
    /// number of [`Self::badge`] and whenever it comes to the front, with the
    /// rooms that the phone shows notices about, and takes the others away.
    pub async fn unread_among(&self, room_ids: Vec<String>) -> Result<Vec<String>, UsirError> {
        let rooms = room_ids.into_iter().map(RoomId::new).collect();
        let unread = self.core.online.unread_among(rooms).await;
        Ok(unread.into_iter().map(RoomId::into_string).collect())
    }
}

impl From<Place> for NoticePlace {
    fn from(place: Place) -> Self {
        match place {
            Place::Chat(chat) => Self::Chat {
                chat_id: chat.into_string(),
            },
            Place::Channel { community, key } => Self::Channel {
                community_id: community.id(),
                channel_id: key,
            },
        }
    }
}

impl From<PushTarget> for push::PushTarget {
    fn from(target: PushTarget) -> Self {
        match target {
            PushTarget::Apple { token, sandbox } => Self::Apple { token, sandbox },
            PushTarget::WebPush { endpoint } => Self::WebPush { endpoint },
        }
    }
}

impl From<&push::PushState> for PushState {
    fn from(state: &push::PushState) -> Self {
        Self {
            way: state.way.clone().map(|way| match way {
                push::PushWay::Apple => PushWay::Apple,
                push::PushWay::Google => PushWay::Google,
                push::PushWay::UnifiedPush { service } => PushWay::UnifiedPush { service },
            }),
            registered: state.registered,
        }
    }
}
