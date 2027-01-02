// SPDX-License-Identifier: AGPL-3.0-only

//! [`MatrixClient`]: one device on a Matrix homeserver, built on matrix-sdk.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::channel::mpsc;
use futures::future::{self, BoxFuture};
use futures::lock::Mutex as AsyncMutex;
use futures::stream::BoxStream;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::{RequestConfig, StoreConfig, SyncSettings};
use matrix_sdk::deserialized_responses::{RawAnySyncOrStrippedState, TimelineEvent};
use matrix_sdk::encryption::identities::UserIdentity;
use matrix_sdk::reqwest::{self, Method, RequestBuilder};
use matrix_sdk::room::MessagesOptions;
use matrix_sdk::ruma::api::client::config::{get_room_account_data, set_room_account_data};
use matrix_sdk::ruma::api::client::device::delete_device;
use matrix_sdk::ruma::api::client::filter::{Filter, FilterDefinition, LazyLoadOptions, RoomEventFilter};
use matrix_sdk::ruma::api::client::keys::get_keys;
use matrix_sdk::ruma::api::client::media::create_mxc_uri;
use matrix_sdk::ruma::api::client::membership::invite_user::{self, v3::InvitationRecipient, v3::InviteUserId};
use matrix_sdk::ruma::api::client::membership::joined_rooms;
use matrix_sdk::ruma::api::client::message::{get_message_events, send_message_event};
use matrix_sdk::ruma::api::client::profile::get_profile_field;
use matrix_sdk::ruma::api::client::room::{create_room, get_room_event};
use matrix_sdk::ruma::api::client::state::{get_state_event_for_key, get_state_events, send_state_event};
use matrix_sdk::ruma::api::client::sync::sync_events;
use matrix_sdk::ruma::events::room::encryption::{
    PossiblyRedactedRoomEncryptionEventContent, RoomEncryptionEventContent,
};
use matrix_sdk::ruma::events::{
    AnyInitialStateEvent, AnyTimelineEvent, AnyToDeviceEventContent, InitialStateEvent, RoomAccountDataEventType,
    StateEventType,
};
use matrix_sdk::ruma::presence::PresenceState;
use matrix_sdk::ruma::profile::{ProfileFieldName, ProfileFieldValue};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    DeviceKeyAlgorithm, DeviceKeyId, MilliSecondsSinceUnixEpoch, MxcUri, OwnedDeviceId, OwnedEventId, OwnedRoomId,
    OwnedRoomOrAliasId, OwnedServerName, OwnedTransactionId, OwnedUserId, RoomId as MatrixRoomId, TransactionId,
};
use matrix_sdk::sync::SyncResponse;
use matrix_sdk::{
    Client, EncryptionState, HttpError, Room, RoomState, SessionMeta, SessionTokens, SqliteCryptoStore,
    SqliteEventCacheStore, SqliteMediaStore, SqliteStateStore, SqliteStoreConfig,
};
use matrix_sdk_base::cross_process_lock::CrossProcessLockConfig;
use matrix_sdk_base::crypto::olm::SenderDataType;
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore, IntoCryptoStore};
use matrix_sdk_base::crypto::types::SecretsBundle;
use matrix_sdk_base::crypto::vodozemac::megolm::MegolmMessage;
use matrix_sdk_base::crypto::{CollectStrategy, DeviceData, UserIdentityData};
use matrix_sdk_base::store::{DynStateStore, IntoStateStore, StateStoreDataKey, StateStoreDataValue};
use matrix_sdk_base::{BaseClient, DmRoomDefinition, RoomInfoNotableUpdateReasons, ThreadingSupport};
use serde_json::{Value, json};
use usir_types::canonical_json;
use usir_types::crypto::{
    CrossSigningReset, KeyRotationChain, KeyRotationPrepared, MasterKey, MessageKey, OldKeyBackups, OwnCrossSigning,
    PeerCrossSigning, PrivateKeys, ReauthCredential, RecoveryKey, RecoveryKeyCheck, RecoveryNote, RecoveryOutcome,
    RecoverySecret, RecoveryState, RoomKeysImported,
};
use usir_types::error::codes;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceRemoval, DeviceTarget, EventEncryption, GapPage, KeyRule, KeyRuleAlert,
    LoggedInDevice, Member, Membership, NUDGE, Outsiders, RoomEvent, RoomListCheck, RoomProfile, SentMessage, Session,
    StateEvent, SyncItem, SyncPosition, TimelineGap, ToDeviceReport, check_encryptable, codes as matrix_codes,
    rooms_left, target_account,
};
use usir_types::media::{MediaDownload, MediaStream};
use usir_types::push::{PushRule, PushRuleKind, Pusher};
use usir_types::room_creation;
use usir_types::verification::{DeviceVerification, VerificationRequest};
use usir_types::{
    Clock, CryptoGateway, DeviceId, ErrorKind, EventId, MatrixGateway, MediaUri, MessageId, PushRules, Pushers, Result,
    RoomCreation, RoomId, RoomKeyId, SecretBytes, Timestamp, UserId, UsirError,
};

use crate::convert::{self, Senders};
use crate::error::{http_error, join_error, never_connected, not_sent, sdk, stores_error};
use crate::given_keys::{self, GivenKeys};
use crate::held::HeldIdentities;
use crate::history::{self, AfterPage, Gap, History};
use crate::http::{self, Attempt, Waiting};
use crate::key_rooms::KeyRooms;
use crate::key_rules::{
    KeyRules, Recipients, Refusal, active_members, device_key, master_key_of, shows, vouches_for, went_to,
};
use crate::lists::{Lists, Told, Who, is_brought};
use crate::missing_keys::{self, Ask, MissingKeys, Request, Requests};
use crate::pause::{self, RotationPause};
use crate::recovery::{self, Recovery, store_error};
use crate::request::{address, unreadable};
use crate::reset::{self, PendingReset};
use crate::room_keys::{self, Arrivals};
use crate::senders::{Timeline, stored_identity};
use crate::store_version;
use crate::stores::{HandedOut, KeyRuleCryptoStore, KeyRuleStateStore};
use crate::syncs::{Stand, Syncs};
use crate::taking_in::{self, NotOpened, Space, space_left};
use crate::verification::{self, SecretRequests, Verifier};
use crate::{ignoring, media, push_rules, pushers, uia};

/// How long a request may take, with its answer. That a connection is dead
/// shows long before (`http`); this is for an answer that comes slowly.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// How much longer the first sync of a device may take. It has every room of
/// the account with its whole state, of a large community that is a lot.
const FIRST_SYNC_TIMEOUT: Duration = Duration::from_secs(4 * 60);

/// What logging out another device is called in errors.
const REMOVE_DEVICE: &str = "log out another device";

/// Which devices get the room keys of encrypted messages. A to-device
/// message goes only to devices that the expected identity signed, with
/// either setting ([`MatrixGateway::send_to_device`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyRecipients {
    /// Only devices their owner has cross-signed; an account without
    /// cross-signing gets no keys at all. The default, and the only setting
    /// for the app.
    #[default]
    CrossSignedDevices,
    /// Every device of the recipients, signed or not. Only for development
    /// servers that cannot set up cross-signing.
    AllDevices,
}

impl KeyRecipients {
    fn strategy(self) -> CollectStrategy {
        match self {
            Self::CrossSignedDevices => CollectStrategy::IdentityBasedStrategy,
            Self::AllDevices => CollectStrategy::AllDevices,
        }
    }
}

/// How to build a [`MatrixClient`].
#[derive(Clone)]
pub struct MatrixConfig {
    /// The homeserver's client API, for example `https://matrix.example.org`.
    pub homeserver_url: String,
    /// The directory of the SDK's SQLite stores, one per device.
    pub store_dir: PathBuf,
    /// Who gets the keys of encrypted messages.
    pub key_recipients: KeyRecipients,
    /// The name a new device gives itself at login.
    pub device_display_name: Option<String>,
    /// The clock for what the server gives no time for: when this device
    /// sent with its own room keys and when it took a key bundle (see
    /// [`MatrixGateway::invite_with_history`]), and how long a key rotation
    /// waits for an upload ([`CryptoGateway::pause_for_key_rotation`]).
    /// Without one, those sessions stay out of later bundles until a sync or
    /// a fetched event shows them used, and the wait ends with the upload.
    /// The app passes its system clock.
    pub clock: Option<Arc<dyn Clock>>,
    /// How many events of a room one sync brings at most: the latest, and a
    /// gap for the others ([`SyncItem::Gap`]). The first sync of a device, and
    /// the one after a sync that failed, bring no more than
    /// [`FEW_EVENTS`].
    pub timeline_limit: u16,
    /// Says how many bytes are left on the disk with a directory, if that can
    /// be known: what the system says, unless a test has something else to
    /// say. With too few a sync fails with
    /// [`STORAGE_FULL`](usir_types::archive::codes::STORAGE_FULL), and asks
    /// the server nothing.
    pub space_left: fn(&Path) -> Option<u64>,
}

/// How many events of a room come with a sync that has to be short.
pub const FEW_EVENTS: u16 = 10;

impl MatrixConfig {
    /// A configuration with the default key recipients, no device name, no
    /// clock, and up to 50 events of a room with a sync.
    pub fn new(homeserver_url: impl Into<String>, store_dir: impl Into<PathBuf>) -> Self {
        Self {
            homeserver_url: homeserver_url.into(),
            store_dir: store_dir.into(),
            key_recipients: KeyRecipients::default(),
            device_display_name: None,
            clock: None,
            timeline_limit: 50,
            space_left,
        }
    }

    /// The same configuration with `clock`.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = Some(clock);
        self
    }
}

impl std::fmt::Debug for MatrixConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatrixConfig")
            .field("homeserver_url", &self.homeserver_url)
            .field("store_dir", &self.store_dir)
            .field("key_recipients", &self.key_recipients)
            .field("device_display_name", &self.device_display_name)
            .field("clock", &self.clock.is_some())
            .field("timeline_limit", &self.timeline_limit)
            .finish()
    }
}

/// One device on a Matrix homeserver: the real [`MatrixGateway`] and
/// [`CryptoGateway`].
///
/// Each client owns its store directory; use one client per device and
/// directory. Syncs run one at a time.
pub struct MatrixClient {
    client: Client,
    /// The base of `client`, for its crypto machine, which `client` keeps to
    /// itself: importing room keys, and answering other devices of the
    /// account that ask for some.
    base: BaseClient,
    rules: Arc<KeyRules>,
    /// The SDK's state store without its wrapper, whose lists of accounts
    /// the key rules do not narrow.
    state_store: Arc<DynStateStore>,
    /// The SDK's crypto store, read directly for what the SDK has no
    /// interface for: exporting an inbound Megolm session, and when this
    /// device saw each session used ([`crate::history`]).
    crypto_store: Arc<DynCryptoStore>,
    /// The room keys that matrix-sdk is uploading to the key backup.
    handed_out: Arc<HandedOut>,
    arrivals: Arc<Arrivals>,
    key_rooms: Arc<KeyRooms>,
    /// The room keys that this device lacks, and those that others ask it
    /// for.
    missing_keys: MissingKeys,
    key_requests: Requests,
    history: Arc<History>,
    /// One history invite at a time, each with its own cutoff. A restore
    /// from the key backup holds it around each room's download: the SDK
    /// downloads a room's keys from the key backup also in a history
    /// invite, and reports both downloads on one channel.
    history_lock: AsyncMutex<()>,
    /// One change of a key rule at a time.
    rule_lock: AsyncMutex<()>,
    key_recipients: KeyRecipients,
    device_display_name: Option<String>,
    clock: Option<Arc<dyn Clock>>,
    /// Held during a sync: one at a time.
    last_sync: AsyncMutex<LastSync>,
    /// Up to where the syncs are taken.
    syncs: Arc<Syncs>,
    subscribers: Mutex<Vec<mpsc::UnboundedSender<SyncItem>>>,
    /// The key rule alerts reported so far, each reported once.
    alerted: Mutex<HashSet<KeyRuleAlert>>,
    /// Who is in channels of communities but not in their spaces.
    outsiders: Mutex<Outsiders>,
    /// The lists of all members of the rooms.
    lists: Lists,
    /// See [`MatrixConfig::timeline_limit`].
    timeline_limit: u16,
    /// See [`MatrixConfig::space_left`], and for which directory.
    space_left: fn(&Path) -> Option<u64>,
    store_dir: PathBuf,
    /// Whether a key rotation pauses this device.
    pause: Arc<RotationPause>,
    /// The identities of the account whose private keys it has held.
    held: Arc<HeldIdentities>,
    /// The verifications of this device and others of the account.
    verifier: Arc<Verifier>,
    /// New cross-signing keys that the server has not taken yet.
    pending_reset: AsyncMutex<Option<PendingReset>>,
    /// The sync that waits for the server.
    waiting: Arc<Waiting>,
    /// What files go to the server with, and what they come with.
    files: http::Files,
}

/// What a sync has to know of those before it. Whoever syncs holds it.
#[derive(Default)]
struct LastSync {
    space: Space,
    /// When the server's list of the account's rooms was asked for.
    room_list: RoomListCheck,
    /// Whether there was one since the start.
    has_begun: bool,
    /// The last one failed. Over a slow network the answer may have been too
    /// long.
    has_failed: bool,
    not_opened: NotOpened,
    /// The last answer, until somebody gets what it brings: the SDK has taken
    /// it in and does not ask for it again.
    kept: Option<Answer>,
    untold: Untold,
}

/// What happened beside the answers of the syncs, until somebody knows.
#[derive(Default)]
struct Untold {
    /// The rooms whose member lists were replaced.
    lists: BTreeSet<OwnedRoomId>,
    /// The peers of direct chats whose devices changed.
    peers: BTreeSet<OwnedUserId>,
}

/// What the server answered to a sync.
struct Answer {
    response: SyncResponse,
    /// The token that the sync went on from.
    since: Option<String>,
    /// The rooms that this device still has the account in although they are
    /// not in the server's list; `None` without one.
    unlisted: Option<BTreeSet<OwnedRoomId>>,
}

/// What an [`Answer`] brings.
struct News {
    items: Vec<SyncItem>,
    /// Those of the items that are alerts, which are given once.
    alerts: Vec<KeyRuleAlert>,
    /// How it leaves the account.
    stand: Stand,
}

impl MatrixClient {
    /// Opens the SDK's stores in `config.store_dir`, encrypted with
    /// `store_key`, which must be 32 random bytes kept in the
    /// [`usir_types::SecretStore`]. Makes no request; call
    /// [`MatrixGateway::login_with_token`] or
    /// [`MatrixGateway::restore_session`] next.
    ///
    /// Both this and restoring a session fail with [`STORAGE_FULL`] when the
    /// phone has no space for what the stores write as they open, and with
    /// [`BUSY`] when another process has kept them locked for too long. Nothing
    /// is wrong with them then, and they open later.
    ///
    /// [`STORAGE_FULL`]: usir_types::archive::codes::STORAGE_FULL
    /// [`BUSY`]: usir_types::archive::codes::BUSY
    pub async fn new(config: MatrixConfig, store_key: &[u8; 32]) -> Result<Self> {
        let history = Arc::new(History::new(config.clock.clone()));
        let stores = open_stores(&config.store_dir, store_key, &history).await?;
        // What the builder would make of the stores and the strategy itself.
        // It keeps no way to the crypto machine open, except to a base client
        // that it is given (hidden from its documentation, so to be checked
        // with every upgrade).
        let syncs = Syncs::resume(stores.crypto.as_ref(), stores.state.as_ref()).await?;
        let syncs = Arc::new(syncs);
        let mut base = BaseClient::new(stores.config, ThreadingSupport::Disabled, DmRoomDefinition::MatrixSpec);
        base.room_key_recipient_strategy = config.key_recipients.strategy();
        let held = Arc::<HeldIdentities>::default();
        let waiting = Arc::<Waiting>::default();
        let client = Client::builder()
            .homeserver_url(&config.homeserver_url)
            .http_client(http::client(Arc::clone(&waiting))?)
            // The answer to a login can name another address, which nobody
            // has checked. The client stays at the one it was given.
            .respect_login_well_known(false)
            .base_client(base.clone())
            // Key bundles (MSC4268): `invite_with_history` hands them over
            // through the SDK's invite, `invite` sends the bare request; a
            // device that joins after an invite takes the inviter's bundle.
            .with_enable_share_history_on_invite(true)
            // Failures come back at once; the caller retries with its own
            // clock (MatrixGateway).
            .request_config(RequestConfig::new().disable_retry().timeout(REQUEST_TIMEOUT))
            .build()
            .await
            .map_err(|e| UsirError::internal(format!("open the matrix client: {e}")))?;
        let verifier = Verifier {
            client: client.clone(),
            base: base.clone(),
            store: Arc::clone(&stores.crypto),
            handed_out: Arc::clone(&stores.handed_out),
            pause: Arc::clone(&stores.pause),
            held: Arc::clone(&held),
            secret_requests: stores.secret_requests,
            clock: config.clock.clone(),
            state: verification::State::default(),
        };
        let lists = Lists::new(Arc::clone(&stores.state), stores.told, config.clock.clone());
        syncs.follow(&client, &stores.crypto);
        Ok(Self {
            client,
            base,
            rules: stores.rules,
            state_store: stores.state,
            crypto_store: stores.crypto,
            handed_out: stores.handed_out,
            arrivals: stores.arrivals,
            key_rooms: stores.key_rooms,
            missing_keys: MissingKeys::default(),
            key_requests: Requests::default(),
            history,
            history_lock: AsyncMutex::new(()),
            rule_lock: AsyncMutex::new(()),
            key_recipients: config.key_recipients,
            device_display_name: config.device_display_name,
            clock: config.clock,
            last_sync: AsyncMutex::default(),
            syncs,
            subscribers: Mutex::new(Vec::new()),
            alerted: Mutex::new(HashSet::new()),
            outsiders: Mutex::default(),
            lists,
            timeline_limit: config.timeline_limit,
            space_left: config.space_left,
            store_dir: config.store_dir,
            pause: stores.pause,
            held,
            verifier: Arc::new(verifier),
            pending_reset: AsyncMutex::new(None),
            waiting,
            files: http::Files::new()?,
        })
    }

    /// A request of the account for a file, with one of the two clients.
    fn for_file(
        &self,
        client: &reqwest::Client,
        method: Method,
        api: [&str; 2],
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<RequestBuilder> {
        let token = self.client.access_token().ok_or_else(UsirError::no_session)?;
        let url = address(self.client.homeserver().as_str(), api, path, query)?;
        Ok(client.request(method, url).bearer_auth(token))
    }

    fn recovery(&self) -> Result<Recovery<'_>> {
        Ok(Recovery {
            client: &self.client,
            base: &self.base,
            store: self.crypto_store.as_ref(),
            handed_out: &self.handed_out,
            pause: &self.pause,
            held: &self.held,
            user: self.own_user()?,
        })
    }

    /// Whether matrix-sdk hands a room key to another device of the account
    /// that asks for it, one that the self-signing key signed: not while a
    /// key rotation pauses this device. To be set for every new crypto
    /// machine, before its first sync brings a request.
    async fn answer_room_key_requests(&self) {
        if let Some(machine) = self.base.olm_machine().await.as_ref() {
            machine.set_room_key_forwarding_enabled(!self.pause.is_paused());
        }
    }

    /// Has the SDK ask for the devices and the identities that it keeps up
    /// to date before the first sync. A sync tells whose have changed since
    /// the one before, so the first one says nothing of them: it may be that
    /// of a device that was there already ([`crate::mend`]), or of an app that
    /// ended days ago in the middle of it.
    async fn look_at_all_devices(&self) -> Result<()> {
        if self.syncs.last().token.is_none()
            && let Some(machine) = self.base.olm_machine().await.as_ref()
        {
            let marked = machine.mark_all_tracked_users_as_dirty().await;
            marked.map_err(|e| store_error("note whose devices to ask for", e))?;
        }
        Ok(())
    }

    /// Has the pending new cross-signing keys, which the server has just
    /// taken, replace those of this device.
    async fn take_reset_keys(&self, pending: &mut Option<PendingReset>) -> Result<()> {
        let Some(new) = pending.as_ref() else {
            return Err(reset::not_started());
        };
        let bundle = SecretsBundle {
            cross_signing: new.secrets(),
            backup: None,
        };
        let recovery = self.recovery()?;
        recovery.take_keys(&bundle, &new.master_key()).await?;
        recovery.fetch_own_identity().await?;
        // Kept until now: when any of this fails, submitting again uploads
        // the same keys, which the server has already, and does the rest.
        *pending = None;
        Ok(())
    }

    /// The keys of a reset that the server has taken, which this device did
    /// not hear of before the app was closed. Those that the server does not
    /// show are none of the account's: another upload would want another
    /// second verification, and the user may have given up.
    async fn unanswered_reset(&self) -> Result<Option<PendingReset>> {
        let Some(new) = PendingReset::unanswered(self.crypto_store.as_ref(), self.own_user()?).await? else {
            return Ok(None);
        };
        let shown = self.recovery()?.shown_master_key().await?;
        Ok(Some(new).filter(|new| shown == Some(new.master_key())))
    }

    fn own_user(&self) -> Result<OwnedUserId> {
        self.client
            .user_id()
            .map(ToOwned::to_owned)
            .ok_or_else(UsirError::no_session)
    }

    /// The rooms that the account is in and whose state this device has.
    fn rooms_here(&self) -> BTreeSet<OwnedRoomId> {
        let rooms = self.client.joined_rooms().into_iter();
        let rooms = rooms.filter(|room| room.is_state_fully_synced());
        rooms.map(|room| room.room_id().to_owned()).collect()
    }

    /// The other devices of the account that show encryption keys.
    async fn other_devices(&self, own_user: &OwnedUserId) -> Result<BTreeSet<OwnedDeviceId>> {
        let devices = self.crypto_store.get_user_devices(own_user).await;
        let devices = devices.map_err(|e| stores_error("read the own devices", &e))?;
        let this = self.client.device_id();
        Ok(devices.into_keys().filter(|device| Some(&**device) != this).collect())
    }

    fn room(&self, room: &RoomId) -> Result<Room> {
        let room_id = parse_room(room)?;
        self.client
            .get_room(&room_id)
            .ok_or_else(|| UsirError::new(ErrorKind::NotFound, codes::M_NOT_FOUND, "the room is not known here"))
    }

    fn subscribers(&self) -> MutexGuard<'_, Vec<mpsc::UnboundedSender<SyncItem>>> {
        self.subscribers.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn alerted(&self) -> MutexGuard<'_, HashSet<KeyRuleAlert>> {
        self.alerted.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn outsiders(&self) -> MutexGuard<'_, Outsiders> {
        self.outsiders.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The time for what happens at most now and then. Without a clock it
    /// stands still.
    fn now(&self) -> Timestamp {
        self.history.now().unwrap_or(Timestamp::UNIX_EPOCH)
    }

    /// Whether this device keeps the device list of `user` up to date:
    /// accounts that share an encrypted room with it.
    async fn tracks(&self, user: &OwnedUserId) -> Result<bool> {
        let tracked = self
            .client
            .encryption()
            .tracked_users()
            .await
            .map_err(|e| stores_error("read tracked users", &e))?;
        Ok(tracked.contains(user))
    }

    /// The cross-signing identity of `user`, fresh from the server unless
    /// this device keeps it up to date anyway.
    async fn identity(&self, user: &OwnedUserId) -> Result<Option<UserIdentity>> {
        let encryption = self.client.encryption();
        if self.tracks(user).await? {
            return encryption
                .get_user_identity(user)
                .await
                .map_err(|e| stores_error("read identity", &e));
        }
        self.fetch_identity(user).await
    }

    /// The cross-signing identity of `user`, fresh from the server, and with
    /// it their devices. Fails with
    /// [`matrix_codes::OTHER_SERVER_UNREACHABLE`] when theirs did not answer:
    /// matrix-sdk's own way to ask gives the identity from before then, or
    /// none.
    async fn fetch_identity(&self, user: &OwnedUserId) -> Result<Option<UserIdentity>> {
        const STEP: &str = "query identity";
        let encryption = self.client.encryption();
        if self.client.user_id() == Some(user) {
            // matrix-sdk notes more than the keys when it is about this
            // account.
            let own = encryption.request_user_identity(user).await;
            return own.map_err(|e| sdk(STEP, e));
        }
        let machine = self.base.olm_machine().await;
        let machine = machine
            .as_ref()
            .ok_or_else(|| UsirError::internal(format!("{STEP}: no crypto machine")))?;
        let (request_id, query) = machine.query_keys_for_users([user.as_ref()]);
        let mut request = get_keys::v3::Request::new();
        request.device_keys = query.device_keys;
        let answer = self.client.send(request).await.map_err(|e| http_error(STEP, &e))?;
        let taken_in = machine.mark_request_as_sent(&request_id, &answer).await;
        taken_in.map_err(|e| sdk(STEP, e.into()))?;
        if !tells_of(&answer, user) {
            return Err(UsirError::new(
                ErrorKind::Unavailable,
                matrix_codes::OTHER_SERVER_UNREACHABLE,
                "the server of an account does not answer",
            ));
        }
        let identity = encryption.get_user_identity(user).await;
        identity.map_err(|e| stores_error("read identity", &e))
    }

    /// The key of `event`, if `is_shown` says that the server's copy of it
    /// is the message the caller shows.
    ///
    /// The server is asked once: the session and the message index of the
    /// key are read from the very text that is decrypted for the question.
    async fn message_key(
        &self,
        room: &Room,
        event: &EventId,
        is_shown: &(dyn Fn(&RoomEvent) -> bool + Send + Sync),
    ) -> Result<MessageKey> {
        let room_id = room.room_id().to_owned();
        let response = self
            .client
            .send(get_room_event::v3::Request::new(room_id.clone(), parse_event(event)?))
            .await
            .map_err(|e| http_error("read event", &e))?;
        let json: Value = response
            .event
            .deserialize_as_unchecked()
            .map_err(|_| UsirError::internal("the server sent an event that cannot be read"))?;
        let (session_id, index) = megolm_position(&json)?;
        let session = self
            .crypto_store
            .get_inbound_group_session(&room_id, &session_id)
            .await
            .map_err(|e| stores_error("read the room keys", &e))?
            .ok_or_else(|| {
                UsirError::new(
                    ErrorKind::NotFound,
                    codes::M_NOT_FOUND,
                    "this device does not know the session of the event",
                )
            })?;
        let key = room_keys::message_key(&session, index).await?;

        // Written again from what was read above: with a name twice in the
        // server's text, two parsers could each see another event.
        let copy = Raw::new(&json)
            .map_err(|e| UsirError::internal(format!("write the event: {e}")))?
            .cast_unchecked();
        let decrypted = [room
            .decrypt_event(&copy, None)
            .await
            .map_err(|e| sdk("decrypt the event", e))?];
        let senders = Senders::of(self.crypto_store.as_ref(), &[(room.room_id(), &decrypted)], &[]).await?;
        let shown = convert::room_event(&room_id, &decrypted[0], &senders).filter(|copy| {
            matches!(copy.encryption, EventEncryption::Decrypted { .. }) && copy.event_id == *event && is_shown(copy)
        });
        if shown.is_none() {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                matrix_codes::EVENT_NOT_AS_SHOWN,
                "the server's copy of the event is not the message shown",
            ));
        }
        Ok(MessageKey {
            event_id: event.clone(),
            key,
        })
    }

    /// Records, for the history invites of this device, that the Megolm
    /// session of each encrypted event was used at the event's time.
    async fn note_sessions_used(&self, timelines: &[Timeline<'_>]) -> Result<()> {
        let mut latest: HashMap<(&MatrixRoomId, &str), Timestamp> = HashMap::new();
        for (room, events) in timelines {
            for event in *events {
                let (Some(session_id), Some(ts)) = (event.kind.session_id(), event_time(event)) else {
                    continue;
                };
                let entry = latest.entry((room, session_id)).or_insert(ts);
                *entry = (*entry).max(ts);
            }
        }
        for ((room, session_id), ts) in latest {
            history::note_used(self.crypto_store.as_ref(), room, session_id, ts)
                .await
                .map_err(|e| stores_error("note the room keys used", &e))?;
        }
        Ok(())
    }

    /// Notes the room keys that these messages need and this device lacks.
    async fn note_missing_keys(&self, timelines: &[Timeline<'_>]) -> Result<()> {
        let noted = self
            .missing_keys
            .note(self.crypto_store.as_ref(), timelines, self.now());
        noted.await.map_err(|e| stores_error("note the missing room keys", &e))
    }

    /// Gives others the room keys of channels that they ask for, and asks for
    /// those that this device lacks ([`crate::missing_keys`]). What fails is
    /// done beside a later sync.
    async fn exchange_room_keys(&self) {
        while let Some(request) = self.key_requests.next().filter(|_| !self.pause.is_paused()) {
            if self.give_once_more(&request).await.is_err() {
                self.key_requests.failed();
                return;
            }
            self.key_requests.done();
        }
        let _ = self.ask_for_missing_keys().await;
    }

    /// Gives the device that sent `request` those of the room keys that were
    /// for its account, with the identity that vouches for the device.
    async fn give_once_more(&self, request: &Request) -> Result<()> {
        let Request {
            user,
            device,
            room,
            sessions,
        } = request;
        let store = self.crypto_store.as_ref();
        let readers = self.rules.readers(room, self.state_store.as_ref()).await;
        let readers = readers.map_err(|e| stores_error("read who is in a channel", &e))?;
        let identity = stored_identity(store, user).await?;
        let master_key = identity.as_ref().and_then(master_key_of);
        let Some(master_key) = master_key.filter(|_| readers.contains(user)) else {
            return Ok(());
        };
        let current = store.get_outbound_group_session(room).await;
        let current = current.map_err(|e| stores_error("read the current room key", &e))?;
        let current = current.filter(|current| !current.invalidated());
        for session in sessions {
            if !self.key_requests.may_give(request, session) {
                continue;
            }
            let key = given_keys::once_more(store, room, session, user, &master_key).await;
            let Some(key) = key.map_err(|e| stores_error("read whom a room key was for", &e))? else {
                continue;
            };
            // Nothing new is written with it, unless the SDK gave it to this
            // device as well: it does not know of the others that have it, and
            // would go on with it once those are gone.
            let current = current.as_ref().filter(|current| current.session_id() == session);
            if let Some(current) = current
                && !went_to(&current.pickle().await, user, device)
                && let Some(channel) = self.client.get_room(room)
            {
                let ended = channel.discard_room_key().await;
                ended.map_err(|e| sdk("end the use of a room key", e))?;
            }
            let target = DeviceTarget {
                user_id: UserId::new(user.as_str()),
                device_id: device.clone(),
            };
            self.send_to_all(given_keys::ROOM_KEY, &[target], &master_key, key)
                .await?;
            self.key_requests.note_given(request, session);
        }
        Ok(())
    }

    /// Asks those who wrote what this device cannot read for the room keys.
    async fn ask_for_missing_keys(&self) -> Result<()> {
        let (own_user, store) = (self.own_user()?, self.crypto_store.as_ref());
        let asks = self.missing_keys.due(store, self.now()).await;
        let asks = asks.map_err(|e| stores_error("read the missing room keys", &e))?;
        // Until the identity of the account vouches for this device, nobody
        // gives it any.
        if asks.is_empty() || self.pause.is_paused() || !self.is_vouched_for(&own_user).await? {
            return Ok(());
        }
        for ask in asks {
            let is_channel = match self.rules.rule(&ask.room) {
                Some(rule) => matches!(rule, KeyRule::Community { .. }),
                // Nobody has said yet what it is.
                None => continue,
            };
            let asked = match ask.sender != own_user && is_channel && !self.is_from_before(&ask, &own_user).await? {
                true => {
                    self.ask_for(&ask).await?;
                    self.missing_keys.note_asked(store, &ask, self.now()).await
                }
                false => self.missing_keys.forget(store, &ask).await,
            };
            asked.map_err(|e| stores_error("note what this device asked for", &e))?;
        }
        Ok(())
    }

    /// Whether all that `ask` is about was written before the account came into
    /// the room, as far as its server says: nobody gave it the keys.
    async fn is_from_before(&self, ask: &Ask, own_user: &OwnedUserId) -> Result<bool> {
        let member = self
            .state_store
            .get_state_event(&ask.room, StateEventType::RoomMember, own_user.as_str());
        let member = member
            .await
            .map_err(|e| stores_error("read the own member event", &e))?;
        let came_in = member.and_then(|member| {
            let RawAnySyncOrStrippedState::Sync(member) = member else {
                return None;
            };
            missing_keys::came_in(&member.deserialize_as_unchecked().ok()?)
        });
        Ok(came_in.is_some_and(|came_in| ask.written_at < came_in))
    }

    /// Asks the devices of whoever wrote it for what is in `ask`. Nobody is
    /// left to ask when the identity of that account vouches for none.
    async fn ask_for(&self, ask: &Ask) -> Result<()> {
        let store = self.crypto_store.as_ref();
        let mut identity = stored_identity(store, &ask.sender).await?;
        if identity.is_none() {
            self.fetch_identity(&ask.sender).await?;
            identity = stored_identity(store, &ask.sender).await?;
        }
        let Some(identity) = identity else {
            return Ok(());
        };
        let devices = store.get_user_devices(&ask.sender).await;
        let devices = devices.map_err(|e| stores_error("read devices", &e))?;
        let vouched_for = devices
            .values()
            .filter(|device| signer(Some(&identity), device).is_some());
        let targets: Vec<DeviceTarget> = vouched_for
            .map(|device| DeviceTarget {
                user_id: UserId::new(ask.sender.as_str()),
                device_id: DeviceId::new(device.device_id().as_str()),
            })
            .collect();
        match master_key_of(&identity).filter(|_| !targets.is_empty()) {
            Some(master_key) => {
                self.send_to_all(missing_keys::REQUEST, &targets, &master_key, ask.content())
                    .await
            }
            None => Ok(()),
        }
    }

    /// Sends this to all the devices, or fails.
    async fn send_to_all(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<()> {
        let report = self.send_to_device(event_type, targets, signed_by, content).await?;
        match report.failed.is_empty() {
            true => Ok(()),
            false => Err(UsirError::network("some devices did not get a message")),
        }
    }

    /// Whether the identity of the account vouches for this device.
    async fn is_vouched_for(&self, own_user: &OwnedUserId) -> Result<bool> {
        let store = self.crypto_store.as_ref();
        let identity = stored_identity(store, own_user).await?;
        let device = store.get_own_device().await;
        let device = device.map_err(|e| stores_error("read the own device", &e))?;
        Ok(signer(identity.as_ref(), &device).is_some())
    }

    /// The token the next sync starts from, as the SDK stored it; `None`
    /// before the first sync.
    async fn sync_token(&self) -> Result<Option<String>> {
        let value = self
            .client
            .state_store()
            .get_kv_data(StateStoreDataKey::SyncToken)
            .await
            .map_err(|e| stores_error("read the sync token", &e))?;
        Ok(value.and_then(StateStoreDataValue::into_sync_token))
    }

    /// The rooms that the account is in here, but not in the server's list;
    /// `None` when it gives no list. Also those that this device has joined
    /// and no sync has brought yet: if they are deleted first, none will.
    async fn unlisted_rooms(&self) -> Option<BTreeSet<OwnedRoomId>> {
        let rooms = self.client.joined_rooms().into_iter();
        let here: BTreeSet<OwnedRoomId> = rooms.map(|room| room.room_id().to_owned()).collect();
        let response = self.client.send(joined_rooms::v3::Request::new()).await.ok()?;
        let listed: BTreeSet<OwnedRoomId> = response.joined_rooms.into_iter().collect();
        Some(here.difference(&listed).cloned().collect())
    }

    /// Asks for a sync after the `last` one and gives what it brings.
    async fn sync_after(
        &self,
        last: &mut LastSync,
        own_user: &OwnedUserId,
        attempt: Attempt<'_>,
        timeout: Duration,
    ) -> Result<Vec<SyncItem>> {
        let LastSync {
            space: _,
            room_list,
            has_begun,
            has_failed,
            not_opened,
            kept,
            untold,
        } = last;
        let answer = match kept {
            Some(answer) => answer,
            None => {
                let limit = self.timeline_limit;
                let limit = if *has_failed { limit.min(FEW_EVENTS) } else { limit };
                let compares = room_list.is_due(self.now());
                let answer = self.ask(attempt, timeout, compares, limit, not_opened);
                // First what is new: it may be all that the network is good
                // for.
                let answer = match *has_begun {
                    true => beside(answer, self.exchange_room_keys()).await,
                    false => answer.await,
                };
                // One that was given up says nothing about the network.
                if answer.as_ref().err().is_none_or(|e| e.code != codes::CANCELLED) {
                    *has_failed = answer.is_err();
                }
                kept.insert(answer?)
            }
        };
        let News { items, alerts, stand } = self.news(own_user, answer, !*has_begun, untold).await?;
        self.syncs.give(&self.crypto_store, stand, &items).await?;
        self.verifier.advance(&answer.response.to_device).await;
        self.alerted().extend(alerts);
        room_list.synced(self.now(), answer.unlisted.is_some());
        (*has_begun, *kept) = (true, None);
        *untold = Untold::default();
        for item in &items {
            if let SyncItem::State(event) = item
                && event.event_type == "m.room.create"
            {
                self.lists.come_anew(event.room_id.as_str());
            }
        }
        self.lists.catch_up(&self.client);
        self.repeat(&items);
        Ok(items)
    }

    /// Asks the server for what has come, and has the SDK take in its part of
    /// that. `compares`: together with the list of the account's rooms.
    /// `limit`: how many events of a room are to come at most.
    async fn ask(
        &self,
        attempt: Attempt<'_>,
        timeout: Duration,
        compares: bool,
        limit: u16,
        before: &mut NotOpened,
    ) -> Result<Answer> {
        if before.is_ahead {
            self.forget_sessions().await?;
            before.is_ahead = false;
        }
        let since = self.sync_token().await?;
        if since != self.syncs.last().token {
            self.syncs.lost_one();
        }
        let as_a_whole = before.may_fail();
        // An earlier one that did not come to its end.
        let opened = self.syncs.opened();
        let answered = attempt.run(async {
            self.verifier.send_what_waits().await;
            let unlisted = if compares { self.unlisted_rooms().await } else { None };
            let has_news = unlisted.as_ref().is_some_and(|rooms| !rooms.is_empty()) || self.syncs.has_some();
            let (timeout, limit) = match since {
                // The server does not wait before it answers a first sync,
                // and the SDK does for as long as is said here.
                None => (timeout.max(FIRST_SYNC_TIMEOUT), limit.min(FEW_EVENTS)),
                Some(_) if has_news => (Duration::ZERO, limit),
                Some(_) => (timeout, limit),
            };
            let sync = |timeout| -> BoxFuture<'_, _> {
                // Without a word about it this would say that the user is there.
                let settings = SyncSettings::default().set_presence(PresenceState::Offline);
                let settings = settings.timeout(timeout).filter(what_syncs_bring(limit));
                let sync = self.client.sync_once(settings);
                // Its type is too deep for the compiler.
                if as_a_whole {
                    Box::pin(taking_in::as_a_whole(Arc::clone(&self.waiting), sync))
                } else {
                    Box::pin(sync)
                }
            };
            // A list that has come, or comes meanwhile, is news as well.
            let response = match self.waiting.run_until(self.lists.news(), sync(timeout)).await {
                Some(response) => response,
                None => sync(Duration::ZERO).await,
            };
            (unlisted, response)
        });
        let Some((unlisted, response)) = answered.await else {
            return Err(UsirError::new(
                ErrorKind::Cancelled,
                codes::CANCELLED,
                "the sync was given up",
            ));
        };
        match &response {
            Ok(_) => *before = NotOpened::default(),
            Err(matrix_sdk::Error::OlmError(e)) => {
                before.add(e);
                before.is_ahead = self.forget_sessions().await.is_err();
            }
            Err(_) => {}
        }
        let mut response = response.map_err(|e| sdk("sync", e))?;
        response.to_device.splice(0..0, opened);
        Ok(Answer {
            response,
            since,
            unlisted,
        })
    }

    /// Gives up the sync that waits, and what belongs to it; `with_a_part`:
    /// also when a part of the answer is there ([`crate::http::Waiting`]).
    fn give_up_sync(&self, with_a_part: bool) {
        self.waiting.give_up(with_a_part);
        self.lists.give_up();
        // The phone may have another network now, or was away.
        self.files.leave();
    }

    /// Has the SDK go on from the Olm sessions as they are stored
    /// ([`crate::taking_in`]).
    async fn forget_sessions(&self) -> Result<()> {
        let machine = self.base.olm_machine().await;
        let machine = machine.as_ref().ok_or_else(UsirError::no_session)?;
        let forgotten = taking_in::forget_sessions(machine).await;
        forgotten.map_err(|e| store_error("read the sessions again", e))
    }

    /// What `answer` brings; `is_first` after the start. When this fails it
    /// can be asked again.
    async fn news(&self, own_user: &OwnedUserId, answer: &Answer, is_first: bool, untold: &mut Untold) -> Result<News> {
        let Answer {
            response,
            since,
            unlisted,
        } = answer;
        let rooms = &response.rooms;
        let joined = rooms.joined.iter().map(|(room, joined)| (room, &joined.timeline));
        let left = rooms.left.iter().map(|(room, left)| (room, &left.timeline));
        let timelines: Vec<Timeline<'_>> = joined
            .chain(left)
            .map(|(room, timeline)| (&**room, &*timeline.events))
            .collect();
        self.note_sessions_used(&timelines).await?;
        self.note_missing_keys(&timelines).await?;
        self.note_gaps(response, since.clone()).await?;
        let senders = Senders::of(self.crypto_store.as_ref(), &timelines, &response.to_device).await?;
        let before = self.syncs.last();
        let mut items = convert::sync_items(own_user.as_str(), response, &before.rooms, since.as_deref(), &senders);
        let own_messages = items.iter().position(|item| matches!(item, SyncItem::ToDevice(_)));
        let own_messages = own_messages.unwrap_or(items.len());
        let waiting = self.syncs.waiting().into_iter().map(SyncItem::ToDevice);
        items.splice(own_messages..own_messages, waiting);
        self.renew_room_keys(&items).await;
        items.retain(|item| match item {
            SyncItem::Timeline(event) | SyncItem::State(event) => self.shows(event, own_user),
            SyncItem::ToDevice(message) if message.event_type == missing_keys::REQUEST => {
                self.key_requests.add(message);
                false
            }
            _ => true,
        });

        let devices = self.other_devices(own_user).await?;
        if devices != *before.devices {
            items.push(SyncItem::OwnDevices);
        }
        if push_rules::come_with(response, since.is_none()) {
            items.push(SyncItem::PushRules);
        }
        untold.peers.extend(self.rules.take_changed_peers());
        items.extend(untold.peers.iter().map(|peer| SyncItem::PeerDevices {
            user_id: UserId::new(peer.as_str()),
        }));
        let is_left_out = |room: &&OwnedRoomId| !rooms.iter_all_room_ids().any(|known| known == *room);
        let mut gone: BTreeSet<&OwnedRoomId> = unlisted.iter().flatten().filter(is_left_out).collect();
        for room in &gone {
            let noted = self.base.room_left(room).await;
            noted.map_err(|e| stores_error("note that a room is gone", &e))?;
        }
        let here = self.rooms_here();
        if is_first {
            // The app ended before it had stored that they are gone.
            gone.extend(before.rooms.difference(&here).filter(is_left_out));
        }
        items.extend(gone.into_iter().map(|room| SyncItem::Gone {
            room_id: RoomId::new(room.as_str()),
        }));
        let written = items.iter().filter_map(|item| match item {
            SyncItem::Timeline(event) => Some(event),
            _ => None,
        });
        self.follow(unknown_senders(written)).await;
        let alerts = self.key_rule_alerts(own_user).await?;
        // After those: they can need whole lists as well.
        untold.lists.extend(self.lists.replaced());
        items.extend(untold.lists.iter().map(|room| SyncItem::Members {
            room_id: RoomId::new(room.as_str()),
        }));
        items.extend(alerts.iter().cloned().map(SyncItem::KeyRuleAlert));
        let stand = Stand {
            token: Some(response.next_batch.clone()),
            rooms: Arc::new(here),
            devices: Arc::new(devices),
        };
        Ok(News { items, alerts, stand })
    }

    /// Keeps, for later history invites, the gap of each joined room whose
    /// timeline this sync limited ([`Gap`]): `since` is the token
    /// the sync started from.
    async fn note_gaps(&self, response: &SyncResponse, since: Option<String>) -> Result<()> {
        for (room, joined) in &response.rooms.joined {
            let Some(mut gap) = Gap::left_by(&joined.timeline, since.as_deref(), &response.next_batch) else {
                continue;
            };
            // A history invite can go through those once more.
            gap.known.clear();
            self.history
                .add_gap(self.crypto_store.as_ref(), room, gap)
                .await
                .map_err(gap_store_error)?;
        }
        Ok(())
    }

    /// Pages back through the gaps that syncs left in `room`'s timeline,
    /// newest first, and notes the sessions of the encrypted messages there
    /// as used at the messages' times, until a page holds only messages
    /// older than `since` (#295). Keeps what is left of each gap for later
    /// invites, drops a gap whose token the server no longer takes, and
    /// stops after [`MAX_PAGES`] pages, where the next invite goes on.
    async fn page_back(&self, room: &MatrixRoomId, since: Timestamp) -> Result<()> {
        let store = self.crypto_store.as_ref();
        let mut pages = 0;
        let gaps = self.history.gaps(store, room).await.map_err(gap_store_error)?;
        for gap in gaps.into_iter().rev() {
            let mut current = gap;
            loop {
                if pages == MAX_PAGES {
                    return Ok(());
                }
                pages += 1;
                let mut request = get_message_events::v3::Request::backward(room.to_owned()).from(current.from.clone());
                request.to = current.to.clone();
                request.limit = PAGE_SIZE.into();
                request.filter = encrypted_messages();
                let response = match self.client.send(request).await {
                    Ok(response) => response,
                    Err(e) if token_refused(&e) => {
                        self.history
                            .update_gap(store, room, &current, None)
                            .await
                            .map_err(gap_store_error)?;
                        break;
                    }
                    Err(e) => return Err(http_error("page back for a history invite", &e)),
                };
                let newest = self.note_paged(room, &response.chunk).await?;
                let (end, reached) = match history::after_page(&current.from, response.end, newest, since) {
                    AfterPage::Filled => {
                        self.history
                            .update_gap(store, room, &current, None)
                            .await
                            .map_err(gap_store_error)?;
                        break;
                    }
                    AfterPage::Next(end) => (end, false),
                    AfterPage::Reached(end) => (end, true),
                };
                let left = Gap {
                    from: end,
                    to: current.to.clone(),
                    known: Vec::new(),
                };
                self.history
                    .update_gap(store, room, &current, Some(left.clone()))
                    .await
                    .map_err(gap_store_error)?;
                if reached {
                    return Ok(());
                }
                current = left;
            }
        }
        Ok(())
    }

    /// Notes the sessions of the encrypted messages in a page of
    /// `/messages` as used at their times; returns the newest time.
    async fn note_paged(&self, room: &MatrixRoomId, chunk: &[Raw<AnyTimelineEvent>]) -> Result<Option<Timestamp>> {
        let mut latest: HashMap<String, Timestamp> = HashMap::new();
        let mut newest = None;
        for raw in chunk {
            let Ok(Some(ts)) = raw.get_field::<MilliSecondsSinceUnixEpoch>("origin_server_ts") else {
                continue;
            };
            let ts = Timestamp::from_millis(i64::from(ts.get()));
            newest = newest.max(Some(ts));
            let encrypted = raw.get_field::<String>("type").ok().flatten().as_deref() == Some("m.room.encrypted");
            let content: Option<Value> = raw.get_field("content").ok().flatten();
            let session_id = content
                .as_ref()
                .and_then(|content| content.get("session_id"))
                .and_then(Value::as_str);
            if let (true, Some(session_id)) = (encrypted, session_id) {
                let entry = latest.entry(session_id.to_owned()).or_insert(ts);
                *entry = (*entry).max(ts);
            }
        }
        for (session_id, ts) in latest {
            history::note_used(self.crypto_store.as_ref(), room, &session_id, ts)
                .await
                .map_err(|e| stores_error("note the room keys used", &e))?;
        }
        Ok(newest)
    }

    /// The creation of `room`, if the store has the whole event and the
    /// room's ID proves it ([`MatrixGateway::room_creation`]).
    ///
    /// From the state store, not from what the SDK keeps of the event with
    /// the room ([`Room::create_content`]): that stays the first it saw, in a
    /// room joined after an invite the one that came with the invite, and
    /// has no time.
    async fn creation(&self, room: &Room) -> Result<Option<RoomCreation>> {
        let raw = room
            .get_state_event(StateEventType::RoomCreate, "")
            .await
            .map_err(|e| sdk("read the creation of the room", e))?;
        let Some(RawAnySyncOrStrippedState::Sync(raw)) = raw else {
            return Ok(None);
        };
        let event: Value = raw.deserialize_as_unchecked().unwrap_or_default();
        match RoomCreation::from_event(&RoomId::new(room.room_id().as_str()), &event) {
            Some(creation) => Ok(Some(creation)),
            None => Err(UsirError::new(
                ErrorKind::Conflict,
                matrix_codes::ROOM_CREATION_UNPROVEN,
                "the room's ID does not prove its creation event",
            )),
        }
    }

    /// The accounts, invited or joined, that are in `channel` but not in
    /// `space`, as far as this device knows; without the account itself and
    /// `creators`.
    async fn outside(
        &self,
        channel: &MatrixRoomId,
        space: &MatrixRoomId,
        creators: &BTreeSet<OwnedUserId>,
    ) -> Result<BTreeSet<UserId>> {
        let own_user = self.own_user()?;
        let store = self.state_store.as_ref();
        let read = |e| stores_error("read members", &e);
        let in_space = active_members(store, space).await.map_err(read)?;
        let in_channel = active_members(store, channel).await.map_err(read)?;
        let outside = in_channel.difference(&in_space);
        let outside = outside.filter(|user| **user != own_user && !creators.contains(*user));
        Ok(outside.map(|user| UserId::new(user.as_str())).collect())
    }

    /// `space`, if this account is in it.
    fn joined_space(&self, space: &MatrixRoomId) -> Option<Room> {
        let space = self.client.get_room(space);
        space.filter(|space| space.state() == RoomState::Joined)
    }

    /// Brings the lists up to date that decide who gets the room keys of
    /// `channel`: its own members, and those of `space`. An account that is
    /// in the channel alone may have come to the space a moment ago, for
    /// example when the two invites came from another server: before it goes
    /// without the room key, the server is asked again, once in a while.
    async fn complete_recipients(
        &self,
        channel: &Room,
        space: &MatrixRoomId,
        creators: &BTreeSet<OwnedUserId>,
    ) -> Result<()> {
        let Some(space) = self.joined_space(space) else {
            return Err(outside_community("this account is not in the space of the community"));
        };
        self.lists.complete(&space).await?;
        self.lists.complete(channel).await?;
        let outside = self.outside(channel.room_id(), space.room_id(), creators).await?;
        let space_id = RoomId::new(space.room_id().as_str());
        let now = self.now();
        if self.outsiders().must_ask(&space_id, &outside, now) {
            space.mark_members_missing();
            self.lists.complete(&space).await?;
            self.outsiders().asked(&space_id, &outside, now);
        }
        Ok(())
    }

    /// The content of the member event of `user` in `room`, asked of the
    /// server.
    async fn ask_for_member(&self, room: &MatrixRoomId, user: &str) -> Result<Option<Value>> {
        let request =
            get_state_event_for_key::v3::Request::new(room.to_owned(), StateEventType::RoomMember, user.to_owned());
        match self.client.send(request).await {
            Ok(response) => Ok(response.into_content().deserialize_as_unchecked().ok()),
            Err(e) => match http_error("read a member", &e) {
                e if e.code == codes::M_NOT_FOUND => Ok(None),
                e => Err(e),
            },
        }
    }

    /// Fails unless `user` is in `space`, invited or joined. Asks the server,
    /// for this one account: right after an invite this device does not know
    /// of it yet.
    async fn check_in_space(&self, space: &MatrixRoomId, user: &OwnedUserId) -> Result<()> {
        let content = self.ask_for_member(space, user.as_str()).await?.unwrap_or_default();
        let membership = content["membership"].as_str().and_then(Membership::parse);
        if membership.is_some_and(Membership::is_active) {
            Ok(())
        } else {
            Err(outside_community("the user is not in the space of the community"))
        }
    }

    /// Has the next sync ask for the identities of `users`, of whom this
    /// device has not heard as members ([`unknown_senders`]). What it learns
    /// comes to [`MatrixGateway::room_keys`].
    async fn follow(&self, users: BTreeSet<OwnedUserId>) {
        if users.is_empty() {
            return;
        }
        if let Some(machine) = self.base.olm_machine().await.as_ref() {
            // Their messages are there all the same. This passes over those
            // that it follows already.
            let _ = machine.update_tracked_users(users.iter().map(AsRef::as_ref)).await;
        }
    }

    /// Has the next message in each channel of a community start a new room
    /// key when `items` show that somebody left its space, or may have:
    /// whoever got the current one in a key bundle is on no list of those who
    /// have it. The SDK does the same for those who leave the channel.
    async fn renew_room_keys(&self, items: &[SyncItem]) {
        let left = rooms_left(items).into_iter();
        for room in left.filter_map(|room| parse_room(room).ok()) {
            for channel in self.rules.left(&room) {
                if let Some(channel) = self.client.get_room(&channel) {
                    // It fails when the SDK cannot store that it dropped the
                    // key, which it did. The items must not get lost over
                    // that: the server does not give them again.
                    let _ = channel.discard_room_key().await;
                }
            }
        }
    }

    /// Every account with a membership in `room`, read from the member
    /// events in the store, which the key rules do not narrow.
    async fn member_list(&self, room: &Room) -> Result<Vec<Member>> {
        let events = room
            .get_state_events(StateEventType::RoomMember)
            .await
            .map_err(|e| sdk("read members", e))?;
        let mut members: Vec<Member> = events.iter().filter_map(member).collect();
        // When an invitation from another server is over, the sync says that
        // only in the timeline, and the SDK takes the state from elsewhere: it
        // then has no members at all.
        let me = UserId::new(self.own_user()?.as_str());
        let membership = match room.state() {
            RoomState::Left => Some(Membership::Leave),
            RoomState::Banned => Some(Membership::Ban),
            _ => None,
        };
        if let Some(membership) = membership.filter(|_| members.iter().all(|member| member.user_id != me)) {
            members.push(Member {
                user_id: me,
                membership,
                display_name: None,
            });
        }
        members.sort_by(|a, b| a.user_id.cmp(&b.user_id));
        Ok(members)
    }

    /// Whether `room` is encrypted, as far as this device knows. It asks the
    /// server while it knows nothing, and also while it takes a room for
    /// unencrypted that `must_be` encrypted. It records only a yes: after a
    /// no the next message asks again, so one wrong answer blocks no room
    /// for good.
    ///
    /// The SDK must never ask itself ([`Room::latest_encryption_state`]): it
    /// records a late "not found" over what a sync has shown meanwhile, and
    /// the server chooses when it answers. An encrypted room could turn back
    /// between our check and the SDK's, and the message would go out in the
    /// clear. So clippy.toml bans the methods that ask, and
    /// [`Room::send_raw`], which asks while nothing is recorded, comes after
    /// a yes here or [`record_encryption`].
    async fn is_encrypted(&self, room: &Room, must_be: bool) -> Result<bool> {
        let known = room.encryption_state();
        if known.is_unknown() || (must_be && !known.is_encrypted()) {
            let request = get_state_event_for_key::v3::Request::new(
                room.room_id().to_owned(),
                StateEventType::RoomEncryption,
                String::new(),
            );
            match self.client.send(request).await {
                Ok(response) => {
                    let content = response
                        .into_content()
                        .deserialize_as_unchecked()
                        .map_err(|e| stores_error("read encryption", &e))?;
                    record_encryption(room, Some(content)).await?;
                }
                Err(e) => {
                    let e = http_error("read encryption", &e);
                    if e.code != codes::M_NOT_FOUND {
                        return Err(e);
                    }
                }
            }
        }
        Ok(room.encryption_state().is_encrypted())
    }

    /// Fails unless a message in the encrypted `room` can go out under its
    /// key rule: the rule has recipients, in a community the account is in
    /// the space and the lists of members are complete, and in a direct chat
    /// the peer has the registered master key. [`KeyRules::check_outbound`]
    /// checks again while the room key is being shared.
    async fn check_key_rule(&self, room: &Room) -> Result<()> {
        match self.rules.recipients(room.room_id()) {
            None => Err(refusal_error(Refusal::NoRule)),
            Some(Recipients::Community { space, creators }) => self.complete_recipients(room, &space, &creators).await,
            Some(Recipients::Peer { peer, master_key }) => {
                let registered = |identity: &Option<UserIdentity>| {
                    identity
                        .as_ref()
                        .and_then(self::master_key)
                        .is_some_and(|key| key.as_str() == master_key)
                };
                let mut current = self.identity(&peer).await?;
                if !registered(&current) && self.tracks(&peer).await? {
                    // The stored identity can lag behind the server's, for
                    // example right after the peer's identity was registered
                    // anew; the query also updates what the gate reads.
                    current = self.fetch_identity(&peer).await?;
                }
                if registered(&current) {
                    Ok(())
                } else {
                    Err(refusal_error(Refusal::PeerKey))
                }
            }
        }
    }

    /// Fails unless a message can go out in `room` now; otherwise whether it
    /// has to be encrypted. What this asks the server has nothing of the
    /// message.
    async fn may_send(&self, room: &Room, event_type: &str, content: &Value) -> Result<bool> {
        let must_be = |rule: KeyRule| rule != KeyRule::Unencrypted;
        let must_be_encrypted = self.rules.rule(room.room_id()).is_some_and(must_be);
        let encrypted = self.is_encrypted(room, must_be_encrypted).await?;
        // The rule as it is now, not as it was before the server answered.
        match self.rules.rule(room.room_id()) {
            None => return Err(refusal_error(Refusal::NoRule)),
            Some(_) if encrypted => {
                if self.pause.is_paused() {
                    return Err(pause::under_way());
                }
                check_encryptable(event_type, content)?;
                self.check_key_rule(room).await?;
            }
            Some(KeyRule::Unencrypted) => record_encryption(room, None).await?,
            Some(_) => {
                return Err(UsirError::new(
                    ErrorKind::Conflict,
                    matrix_codes::ROOM_NOT_ENCRYPTED,
                    "the server shows no encryption for a room that must be encrypted",
                ));
            }
        }
        Ok(encrypted)
    }

    /// Sends a message under the ID `transaction`, of which the server takes
    /// only one from this device in a room.
    async fn send(
        &self,
        room: &RoomId,
        transaction: &TransactionId,
        event_type: &str,
        content: Value,
    ) -> Result<SentMessage> {
        let room = self.room(room)?;
        let encrypted = self.may_send(&room, event_type, &content).await.map_err(not_sent)?;
        // The SDK asks for the members itself when a sync has left out
        // messages since.
        let _asking = encrypted.then(|| self.lists.asking(&room));
        let mut again = true;
        loop {
            // A refusal left over from an earlier send says nothing about
            // this one.
            self.rules.take_refusal(room.room_id());
            #[allow(clippy::disallowed_methods, reason = "after the checks above")]
            let message = room.send_raw(event_type, content.clone());
            let failed = match message.with_transaction_id(transaction).await {
                Ok(sent) => {
                    let encryption = sent.encryption_info;
                    debug_assert_eq!(encryption.is_some(), encrypted, "{event_type} in the clear");
                    return Ok(SentMessage {
                        event_id: EventId::new(sent.response.event_id.as_str()),
                        room_key: encryption.and_then(|info| info.session_id().map(RoomKeyId::new)),
                    });
                }
                Err(e) => e,
            };
            match self.rules.take_refusal(room.room_id()) {
                // Nothing went out. Somebody left the community while the
                // SDK made the room key ready for them: the second time they
                // are not on its list any more.
                Some(Refusal::OutsideSpace) if again => again = false,
                Some(refusal) => return Err(refusal_error(refusal)),
                None if never_connected(&failed) => return Err(not_sent(sdk("send message", failed))),
                None => return Err(sdk("send message", failed)),
            }
        }
    }

    /// Whether `event` may reach callers.
    fn shows(&self, event: &RoomEvent, own_user: &OwnedUserId) -> bool {
        let rule = parse_room(&event.room_id).ok().and_then(|room| self.rules.rule(&room));
        rule.is_none_or(|rule| shows(&rule, own_user, &event.sender))
    }

    /// The key rule alerts of the current state that were not reported yet.
    /// A new device of a community room's creator also starts a new room
    /// key for that room.
    async fn key_rule_alerts(&self, own_user: &OwnedUserId) -> Result<Vec<KeyRuleAlert>> {
        let encryption = self.client.encryption();
        let rooms = self.rules.all();
        let channels = rooms.iter().filter(|(_, recipients)| {
            let space = recipients.space();
            space.is_some_and(|space| self.joined_space(space).is_some())
        });
        let channels = channels.map(|(channel, _)| RoomId::new(channel.as_str()));
        let to_compare = self.outsiders().due(channels, self.now());
        let mut found = Vec::new();
        for (room_id, recipients) in rooms {
            let Some(room) = self.client.get_room(&room_id) else {
                continue;
            };
            let room_ref = RoomId::new(room_id.as_str());
            match recipients {
                Recipients::Community { space, creators } => {
                    if to_compare.contains(&room_ref)
                        && let Some(space) = self.joined_space(&space)
                    {
                        found.extend(self.outside_alerts(&room, &space, &creators).await?);
                    }
                    for creator in creators {
                        let devices = encryption
                            .get_user_devices(&creator)
                            .await
                            .map_err(|e| sdk("read devices", e))?;
                        found.extend(devices.devices().map(|device| KeyRuleAlert::CreatorDevice {
                            room_id: room_ref.clone(),
                            user_id: UserId::new(creator.as_str()),
                            device_id: DeviceId::new(device.device_id().as_str()),
                        }));
                    }
                }
                Recipients::Peer { peer, master_key } => {
                    let mut members = self.member_list(&room).await?;
                    if room.state() == RoomState::Joined && !self.lists.has(&room, Who::There).await? {
                        // Whoever else is there shows after the next sync.
                        // They get no room key in any case.
                        self.lists.miss(&room);
                        if !self.lists.vouches(&room, true).await? {
                            members.clear();
                        }
                    }
                    for member in members {
                        let third =
                            member.user_id.as_str() != own_user.as_str() && member.user_id.as_str() != peer.as_str();
                        if third && member.membership.is_active() {
                            found.push(KeyRuleAlert::ExtraMember {
                                room_id: room_ref.clone(),
                                user_id: member.user_id,
                                membership: member.membership,
                            });
                        }
                    }
                    let identity = encryption
                        .get_user_identity(&peer)
                        .await
                        .map_err(|e| stores_error("read identity", &e))?;
                    if let Some(current) = identity.as_ref().and_then(self::master_key)
                        && current.as_str() != master_key
                    {
                        found.push(KeyRuleAlert::PeerKeyChanged {
                            room_id: room_ref.clone(),
                            peer: UserId::new(peer.as_str()),
                            registered: MasterKey::new(master_key),
                            current,
                        });
                    }
                }
            }
        }

        let mut known = self.alerted().clone();
        found.retain(|alert| known.insert(alert.clone()));
        for alert in &found {
            if let KeyRuleAlert::CreatorDevice { room_id, .. } = alert {
                self.room(room_id)?
                    .discard_room_key()
                    .await
                    .map_err(|e| sdk("discard room key", e))?;
            }
        }
        Ok(found)
    }

    /// Compares the members of `channel` with those of `space`: the alerts
    /// about accounts that have not been in `space` for a while. Somebody who
    /// has not written shows only with the whole list of `channel`, which
    /// this device gets before it sends there, or when somebody reads it.
    async fn outside_alerts(
        &self,
        channel: &Room,
        space: &Room,
        creators: &BTreeSet<OwnedUserId>,
    ) -> Result<Vec<KeyRuleAlert>> {
        // Everybody that this device has not heard of there would be outside.
        if !self.lists.has(space, Who::There).await? {
            self.lists.miss(space);
            return Ok(Vec::new());
        }
        let room_id = RoomId::new(channel.room_id().as_str());
        let outside = self.outside(channel.room_id(), space.room_id(), creators).await?;
        let mut settled = self.outsiders().compared(&room_id, &outside, self.now());
        if self.new_outsiders(channel, &settled).await?.is_empty() {
            return Ok(Vec::new());
        }
        // This device may have missed that they came to the space or left the
        // channel. Without an answer nobody is reported, the next comparison
        // asks again.
        space.mark_members_missing();
        channel.mark_members_missing();
        if self.lists.complete(space).await.is_err() || self.lists.complete(channel).await.is_err() {
            return Ok(Vec::new());
        }
        let outside = self.outside(channel.room_id(), space.room_id(), creators).await?;
        settled.retain(|user| outside.contains(user));
        self.new_outsiders(channel, &settled).await
    }

    /// The alerts about `outside`, accounts in `channel`, that were not
    /// reported yet.
    async fn new_outsiders(&self, channel: &Room, outside: &BTreeSet<UserId>) -> Result<Vec<KeyRuleAlert>> {
        if outside.is_empty() {
            return Ok(Vec::new());
        }
        let members = self.member_list(channel).await?.into_iter();
        let mut alerts: Vec<KeyRuleAlert> = members
            .filter(|member| outside.contains(&member.user_id))
            .map(|member| KeyRuleAlert::OutsideCommunity {
                room_id: RoomId::new(channel.room_id().as_str()),
                user_id: member.user_id,
                membership: member.membership,
            })
            .collect();
        let alerted = self.alerted();
        alerts.retain(|alert| !alerted.contains(alert));
        Ok(alerts)
    }
}

/// The senders of `events` of whom this device knows only the device: the
/// server has not told it that they are members, which it does not do by
/// itself.
fn unknown_senders<'a>(events: impl IntoIterator<Item = &'a RoomEvent>) -> BTreeSet<OwnedUserId> {
    let is_unknown = |event: &&RoomEvent| {
        matches!(
            &event.encryption,
            EventEncryption::Decrypted {
                sender_device: Some(_),
                sender_master_key: None,
                ..
            }
        )
    };
    let unknown = events.into_iter().filter(is_unknown);
    unknown.filter_map(|event| parse_user(&event.sender).ok()).collect()
}

/// The error for an account that is not in the space of a community.
fn outside_community(message: &str) -> UsirError {
    UsirError::new(ErrorKind::Conflict, matrix_codes::OUTSIDE_COMMUNITY, message)
}

/// Records the encryption of `room`, or without `content` that it has none.
/// A room never turns back from encrypted, and what a sync has shown stays:
/// without `content` this changes only a room this device knows nothing of.
async fn record_encryption(room: &Room, content: Option<PossiblyRedactedRoomEncryptionEventContent>) -> Result<()> {
    let news = |state: EncryptionState| match content {
        Some(_) => !state.is_encrypted(),
        None => state.is_unknown(),
    };
    if !news(room.encryption_state()) {
        return Ok(());
    }
    // The SDK holds its store lock around the closure, and around each sync.
    room.update_and_save_room_info(|mut info| {
        if news(info.encryption_state()) {
            info.set_encryption_event(content.clone());
            info.mark_encryption_state_synced();
        }
        (info, RoomInfoNotableUpdateReasons::empty())
    })
    .await
    .map_err(|e| stores_error("record encryption", &e))
}

/// The SDK's stores, with what their wrappers ask.
struct Stores {
    config: StoreConfig,
    /// The state store without its wrapper.
    state: Arc<DynStateStore>,
    /// The crypto store without its wrapper.
    crypto: Arc<DynCryptoStore>,
    handed_out: Arc<HandedOut>,
    secret_requests: Arc<SecretRequests>,
    arrivals: Arc<Arrivals>,
    key_rooms: Arc<KeyRooms>,
    rules: Arc<KeyRules>,
    pause: Arc<RotationPause>,
    told: Arc<Told>,
}

/// The SDK's four SQLite stores in `dir`, encrypted with `key`; the state
/// store and the crypto store are wrapped for the key rules and the pause of
/// a key rotation.
async fn open_stores(dir: &Path, key: &[u8; 32], history: &Arc<History>) -> Result<Stores> {
    let config = SqliteStoreConfig::new(dir).key(Some(key));
    let (state, crypto, event_cache, media) = futures::try_join!(
        SqliteStateStore::open_with_config(&config),
        SqliteCryptoStore::open_with_config(&config),
        SqliteEventCacheStore::open_with_config(&config),
        SqliteMediaStore::open_with_config(&config),
    )
    .map_err(|e| stores_error("open the matrix stores", &e))?;
    store_version::note(dir);
    let state = state.into_state_store();
    let crypto = crypto.into_crypto_store();
    let pause = Arc::new(RotationPause::load(crypto.as_ref()).await?);
    let rules = Arc::new(KeyRules::new(Arc::clone(&pause)));
    let handed_out = Arc::new(HandedOut::default());
    let secret_requests = Arc::new(SecretRequests::default());
    let arrivals = Arc::new(Arrivals::default());
    let key_rooms = Arc::new(KeyRooms::default());
    let told = Arc::new(Told::default());
    // The holder name the SDK's builder uses by default.
    let config = StoreConfig::new(CrossProcessLockConfig::multi_process("main"))
        .state_store(KeyRuleStateStore {
            inner: Arc::clone(&state),
            rules: Arc::clone(&rules),
            told: Arc::clone(&told),
        })
        .crypto_store(KeyRuleCryptoStore {
            inner: Arc::clone(&crypto),
            state: Arc::clone(&state),
            rules: Arc::clone(&rules),
            history: Arc::clone(history),
            pause: Arc::clone(&pause),
            handed_out: Arc::clone(&handed_out),
            secret_requests: Arc::clone(&secret_requests),
            arrivals: Arc::clone(&arrivals),
            key_rooms: Arc::clone(&key_rooms),
            given_keys: GivenKeys::default(),
        })
        .event_cache_store(event_cache)
        .media_store(media);
    Ok(Stores {
        config,
        state,
        crypto,
        handed_out,
        secret_requests,
        arrivals,
        key_rooms,
        rules,
        pause,
        told,
    })
}

/// The error of a message that its key rule kept from going out.
fn refusal_error(refusal: Refusal) -> UsirError {
    match refusal {
        Refusal::NoRule => UsirError::new(
            ErrorKind::Conflict,
            matrix_codes::KEY_RULE_MISSING,
            "the room has no key rule",
        ),
        Refusal::PeerKey => UsirError::new(
            ErrorKind::Conflict,
            matrix_codes::PEER_KEY_CHANGED,
            "the peer does not have the registered master key",
        ),
        Refusal::Paused => pause::under_way(),
        Refusal::NotARecipient | Refusal::OutsideSpace | Refusal::Unreadable => {
            UsirError::internal(refusal.to_string())
        }
    }
}

/// An event that callers do not get, as if the server did not have it.
pub(crate) fn not_shown(why: &str) -> UsirError {
    UsirError::new(ErrorKind::NotFound, codes::M_NOT_FOUND, why)
}

/// One member event as a [`Member`]; `None` if it cannot be read.
fn member(raw: &RawAnySyncOrStrippedState) -> Option<Member> {
    let event: Value = match raw {
        RawAnySyncOrStrippedState::Sync(raw) => raw.deserialize_as_unchecked().ok()?,
        RawAnySyncOrStrippedState::Stripped(raw) => raw.deserialize_as_unchecked().ok()?,
    };
    Some(Member {
        user_id: UserId::new(event["state_key"].as_str()?),
        membership: Membership::parse(event["content"]["membership"].as_str()?)?,
        display_name: event["content"]["displayname"].as_str().map(ToOwned::to_owned),
    })
}

#[async_trait]
impl MatrixGateway for MatrixClient {
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> Result<Session> {
        if self.client.session_meta().is_some() {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::INVALID_INPUT,
                "already logged in",
            ));
        }
        let mut login = self
            .client
            .matrix_auth()
            .login_token(token)
            .device_id(device_id.as_str());
        if let Some(name) = &self.device_display_name {
            login = login.initial_device_display_name(name);
        }
        let response = login.send().await.map_err(|e| sdk("log in", e))?;
        self.rules.set_own_user(response.user_id);
        self.answer_room_key_requests().await;
        self.session()
            .ok_or_else(|| UsirError::internal("no session after login"))
    }

    async fn restore_session(&self, session: Session) -> Result<()> {
        let user_id: OwnedUserId = session
            .user_id
            .as_str()
            .try_into()
            .map_err(|_| UsirError::invalid_input("the session has an invalid user ID"))?;
        let device_id: OwnedDeviceId = session.device_id.as_str().into();
        let session = MatrixSession {
            meta: SessionMeta {
                user_id: user_id.clone(),
                device_id,
            },
            tokens: SessionTokens {
                access_token: session.access_token,
                refresh_token: session.refresh_token,
            },
        };
        self.client
            .restore_session(session)
            .await
            .map_err(|e| stores_error("restore session", &e))?;
        self.rules.set_own_user(user_id);
        self.answer_room_key_requests().await;
        self.look_at_all_devices().await
    }

    fn session(&self) -> Option<Session> {
        let session = self.client.matrix_auth().session()?;
        Some(Session {
            user_id: UserId::new(session.meta.user_id.as_str()),
            device_id: DeviceId::new(session.meta.device_id.as_str()),
            access_token: session.tokens.access_token,
            refresh_token: session.tokens.refresh_token,
        })
    }

    async fn log_out(&self) -> Result<()> {
        self.own_user()?;
        let answer = self.client.matrix_auth().logout().await;
        match answer.map_err(|e| http_error("log out", &e)) {
            Err(e) if !e.is_login_over() => Err(e),
            _ => Ok(()),
        }
    }

    async fn logged_in_devices(&self) -> Result<Vec<LoggedInDevice>> {
        self.own_user()?;
        let answer = self.client.devices().await;
        let listed = answer.map_err(|e| http_error("list the devices", &e))?.devices;
        // The addresses that they came from stay out.
        let devices = listed.into_iter().map(|device| LoggedInDevice {
            device_id: DeviceId::new(device.device_id.as_str()),
            display_name: device.display_name,
            last_seen: device.last_seen_ts.map(|ts| Timestamp::said_by_server(ts.0.into())),
        });
        Ok(devices.collect())
    }

    async fn remove_device(&self, device: &DeviceId) -> Result<DeviceRemoval> {
        self.own_user()?;
        let request = delete_device::v3::Request::new(device.as_str().into());
        let Err(error) = self.client.send(request).await else {
            return Ok(DeviceRemoval::Done);
        };
        let uia_session = uia::session_of(REMOVE_DEVICE, &error)?;
        Ok(DeviceRemoval::NeedsReauth { uia_session })
    }

    async fn finish_device_removal(
        &self,
        device: &DeviceId,
        uia_session: &str,
        credential: &ReauthCredential,
    ) -> Result<()> {
        let user = self.own_user()?;
        let mut request = delete_device::v3::Request::new(device.as_str().into());
        request.auth = Some(uia::auth(&user, uia_session, credential)?);
        uia::outcome(REMOVE_DEVICE, self.client.send(request).await)
    }

    async fn sync_once(&self, timeout: Duration) -> Result<Vec<SyncItem>> {
        let own_user = self.own_user()?;
        let attempt = self.waiting.begin();
        let mut last = self.last_sync.lock().await;
        let now = || self.clock.as_ref().map_or(Duration::ZERO, |clock| clock.uptime());
        let left = || (self.space_left)(&self.store_dir);
        last.space.suffices(left(), now())?;
        let synced = self.sync_after(&mut last, &own_user, attempt, timeout).await;
        last.space.synced(synced.as_ref().err(), left(), now());
        synced
    }

    fn interrupt_sync(&self) {
        self.give_up_sync(false);
    }

    fn break_off_sync(&self) {
        self.give_up_sync(true);
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        let (sender, receiver) = mpsc::unbounded();
        self.subscribers().push(sender);
        receiver.boxed()
    }

    fn position(&self) -> SyncPosition {
        self.syncs.position()
    }

    async fn taken(&self, position: SyncPosition) -> Result<()> {
        self.syncs.take(&self.crypto_store, position).await
    }

    fn repeat(&self, items: &[SyncItem]) {
        self.subscribers()
            .retain(|subscriber| items.iter().all(|item| subscriber.unbounded_send(item.clone()).is_ok()));
    }

    fn repeat_alerts(&self) {
        self.alerted().clear();
        self.outsiders().look_again();
    }

    async fn create_room(&self, request: CreateRoom) -> Result<RoomId> {
        let mut initial_state: Vec<Raw<AnyInitialStateEvent>> = Vec::new();
        if request.encrypted {
            initial_state.push(
                InitialStateEvent::with_empty_state_key(RoomEncryptionEventContent::with_recommended_defaults())
                    .to_raw_any(),
            );
        }
        for event in &request.initial_state {
            let raw = Raw::new(&json!({
                "type": event.event_type,
                "state_key": event.state_key,
                "content": event.content,
            }))
            .map_err(|e| UsirError::invalid_input(format!("initial state: {e}")))?;
            initial_state.push(raw.cast_unchecked());
        }
        let mut sdk_request = create_room::v3::Request::new();
        sdk_request.name = request.name;
        sdk_request.is_direct = request.is_direct;
        sdk_request.initial_state = initial_state;
        sdk_request.invite = request.invite.iter().map(parse_user).collect::<Result<_>>()?;
        if !request.creation_content.is_empty() {
            let content = Raw::new(&request.creation_content)
                .map_err(|e| UsirError::invalid_input(format!("creation content: {e}")))?;
            sdk_request.creation_content = Some(content.cast_unchecked());
        }
        let room = self
            .client
            .create_room(sdk_request)
            .await
            .map_err(|e| sdk("create room", e))?;
        Ok(RoomId::new(room.room_id().as_str()))
    }

    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let user = parse_user(user)?;
        let sdk_room = self.room(room)?;
        // The bare request: the SDK's invite hands over a key bundle.
        let recipient = InvitationRecipient::UserId(InviteUserId::new(user));
        self.client
            .send(invite_user::v3::Request::new(sdk_room.room_id().to_owned(), recipient))
            .await
            .map_err(|e| http_error("invite", &e))?;
        // As the SDK's invite does: the next message reloads the members,
        // so the invitee gets its room key even before the next sync.
        sdk_room.mark_members_missing();
        Ok(())
    }

    async fn invite_with_history(
        &self,
        room: &RoomId,
        user: &UserId,
        since: Timestamp,
        signed_by: Option<&MasterKey>,
    ) -> Result<()> {
        let user = parse_user(user)?;
        let sdk_room = self.room(room)?;
        match self.rules.recipients(sdk_room.room_id()) {
            None => return Err(refusal_error(Refusal::NoRule)),
            Some(Recipients::Peer { .. }) => {
                return Err(UsirError::invalid_input(
                    "a direct chat never hands over earlier messages",
                ));
            }
            Some(Recipients::Community { creators, .. }) if creators.contains(&user) => {
                return Err(UsirError::invalid_input("a creator of the room never gets room keys"));
            }
            // A room that is its own space has no member yet to look for.
            Some(Recipients::Community { space, .. }) if space == sdk_room.room_id() => {}
            Some(Recipients::Community { space, .. }) => self.check_in_space(&space, &user).await?,
        }
        let _one_at_a_time = self.history_lock.lock().await;
        // What the syncs left out counts too (#295).
        self.page_back(sdk_room.room_id(), since).await?;
        // The SDK builds the bundle inside its invite; the crypto store
        // hands it only the sessions seen used since `since`.
        let _cutoff = self.history.hand_over_since(sdk_room.room_id(), since);
        let invite = sdk_room.invite_user_by_id(&user);
        let Some(expected) = signed_by else {
            return invite.await.map_err(|e| sdk("invite with history", e));
        };
        // Asking now keeps an identity that is only out of date here from
        // failing the invite. The server may still replace it at any later
        // moment, so the crypto store checks it again where the SDK picks
        // the devices for the bundle.
        let identity = self.fetch_identity(&user).await?;
        if identity.as_ref().and_then(master_key).as_ref() != Some(expected) {
            return Err(refusal_error(Refusal::PeerKey));
        }
        match history::handing_over_to(user.clone(), expected.clone(), invite).await {
            (_, true) => Err(refusal_error(Refusal::PeerKey)),
            (invited, false) => invited.map_err(|e| sdk("invite with history", e)),
        }
    }

    async fn join(&self, room: &RoomId) -> Result<()> {
        let room_id = parse_room(room)?;
        self.client
            .join_room_by_id(&room_id)
            .await
            .map_err(|e| join_error("join", e))?;
        Ok(())
    }

    async fn leave(&self, room: &RoomId) -> Result<()> {
        let room = self.room(room)?;
        match room.leave().await {
            // Nothing is left to leave: the server has deleted the room. The
            // SDK takes only a refusal as that.
            Err(e)
                if e.as_client_api_error()
                    .is_some_and(|answer| answer.status_code.as_u16() == 404) =>
            {
                self.base
                    .room_left(room.room_id())
                    .await
                    .map_err(|e| UsirError::internal(format!("leave: {e}")))
            }
            left => left.map_err(|e| sdk("leave", e)),
        }
    }

    async fn join_via(&self, room: &RoomId, via: &[String]) -> Result<()> {
        let room_id: OwnedRoomOrAliasId = parse_room(room)?.into();
        self.client
            .join_room_by_id_or_alias(&room_id, &servers(via)?)
            .await
            .map_err(|e| join_error("join", e))?;
        Ok(())
    }

    async fn knock(&self, room: &RoomId, via: &[String], reason: Option<&str>) -> Result<()> {
        let room_id: OwnedRoomOrAliasId = parse_room(room)?.into();
        self.client
            .knock(room_id, reason.map(ToOwned::to_owned), servers(via)?)
            .await
            .map_err(|e| sdk("knock", e))?;
        Ok(())
    }

    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let user = parse_user(user)?;
        self.room(room)?
            .kick_user(&user, reason)
            .await
            .map_err(|e| sdk("kick", e))
    }

    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let user = parse_user(user)?;
        self.room(room)?
            .ban_user(&user, reason)
            .await
            .map_err(|e| sdk("ban", e))
    }

    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let user = parse_user(user)?;
        self.room(room)?
            .unban_user(&user, reason)
            .await
            .map_err(|e| sdk("unban", e))
    }

    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        let room = self.room(room)?;
        let event_type = StateEventType::from(event_type);
        let read = async || {
            let raw = room.get_state_event(event_type.clone(), state_key).await;
            raw.map_err(|e| sdk("read state", e))
        };
        let mut raw = read().await?;
        // The syncs always tell of the account's own membership.
        if event_type == StateEventType::RoomMember && is_brought(&room) && state_key != self.own_user()?.as_str() {
            if !self.lists.vouches(&room, raw.is_some()).await? {
                return self.ask_for_member(room.room_id(), state_key).await;
            }
            // The whole list may have come in between. Then what was here is
            // from before it, and may be from an earlier stay.
            raw = read().await?;
        }
        let event: Option<Value> = match raw {
            None => None,
            Some(RawAnySyncOrStrippedState::Sync(raw)) => raw.deserialize_as_unchecked().ok(),
            Some(RawAnySyncOrStrippedState::Stripped(raw)) => raw.deserialize_as_unchecked().ok(),
        };
        Ok(event.and_then(|mut event| event.get_mut("content").map(Value::take)))
    }

    async fn room_state(&self, room: &RoomId) -> Result<Vec<RoomEvent>> {
        let room_id = parse_room(room)?;
        let response = self
            .client
            .send(get_state_events::v3::Request::new(room_id))
            .await
            .map_err(|e| http_error("read room state", &e))?;
        response
            .room_state
            .iter()
            .map(|raw| {
                let event: Value = raw
                    .deserialize_as_unchecked()
                    .map_err(|_| UsirError::internal("the server sent a state event that cannot be read"))?;
                convert::state_event(room, &event)
                    .ok_or_else(|| UsirError::internal("the server sent a state event without its fields"))
            })
            .collect()
    }

    async fn state_events(&self, room_id: &RoomId, event_type: &str) -> Result<Vec<RoomEvent>> {
        let room = self.room(room_id)?;
        let event_type = StateEventType::from(event_type);
        if event_type == StateEventType::RoomMember && room.state() == RoomState::Joined {
            // Without an answer those that are here will do, until a later
            // sync says that all are.
            let _ = self.lists.read(&room, Who::Everybody).await;
        }
        let events = room
            .get_state_events(event_type)
            .await
            .map_err(|e| sdk("read state events", e))?;
        let events = events.iter().filter_map(|event| {
            // What came along with an invite is not signed and has no ID.
            let RawAnySyncOrStrippedState::Sync(raw) = event else {
                return None;
            };
            let event: Value = raw.deserialize_as_unchecked().ok()?;
            let event = convert::state_event(room_id, &event)?;
            Some(RoomEvent {
                replaces: None,
                ..event
            })
        });
        Ok(events.collect())
    }

    async fn event(&self, room: &RoomId, event: &EventId) -> Result<RoomEvent> {
        let own_user = self.own_user()?;
        let sdk_room = self.room(room)?;
        let event_id = parse_event(event)?;
        let timeline_event = sdk_room
            .event(&event_id, None)
            .await
            .map_err(|e| sdk("read event", e))?;
        if convert::is_deleted(&timeline_event) {
            return Err(UsirError::new(
                ErrorKind::NotFound,
                matrix_codes::MESSAGE_DELETED,
                "the message was deleted",
            ));
        }
        let timeline = [(sdk_room.room_id(), std::slice::from_ref(&timeline_event))];
        self.note_sessions_used(&timeline).await?;
        let senders = Senders::of(self.crypto_store.as_ref(), &timeline, &[]).await?;
        let event = convert::room_event(&sdk_room.room_id().to_owned(), &timeline_event, &senders)
            .ok_or_else(|| UsirError::internal("the server sent an event that cannot be read"))?;
        if !self.shows(&event, &own_user) {
            return Err(not_shown("the event is not shown in this direct chat"));
        }
        self.follow(unknown_senders([&event])).await;
        Ok(event)
    }

    async fn look_again(&self, event: &RoomEvent) -> Result<RoomEvent> {
        let room = self.room(&event.room_id)?;
        let room_id = room.room_id().to_owned();
        match &event.encryption {
            EventEncryption::Plain => Ok(event.clone()),
            EventEncryption::UnableToDecrypt => {
                let opened = room
                    .decrypt_event(&convert::sealed(event)?, None)
                    .await
                    .map_err(|e| sdk("decrypt a message", e))?;
                if opened.kind.is_utd() {
                    return Ok(event.clone());
                }
                let timeline = [(room.room_id(), std::slice::from_ref(&opened))];
                self.note_sessions_used(&timeline).await?;
                let senders = Senders::of(self.crypto_store.as_ref(), &timeline, &[]).await?;
                let opened = convert::room_event(&room_id, &opened, &senders);
                // One that makes no event stays closed.
                Ok(opened.unwrap_or_else(|| event.clone()))
            }
            EventEncryption::Decrypted { room_key, .. } => {
                let sender = parse_user(&event.sender)?;
                let Some(info) = room.get_encryption_info(room_key.as_str(), &sender).await else {
                    return Ok(event.clone());
                };
                let senders = Senders::of_key(self.crypto_store.as_ref(), &room_id, room_key.as_str()).await?;
                let now = convert::decrypted(&room_id, &info, &senders);
                let is_known =
                    matches!(&now, EventEncryption::Decrypted { sender_master_key, .. } if sender_master_key.is_some());
                Ok(RoomEvent {
                    encryption: if is_known { now } else { event.encryption.clone() },
                    ..event.clone()
                })
            }
        }
    }

    fn room_keys(&self) -> BoxStream<'static, Vec<(RoomId, RoomKeyId)>> {
        self.arrivals.subscribe()
    }

    async fn fill_gap(&self, room: &RoomId, gap: &TimelineGap, limit: usize) -> Result<GapPage> {
        let own_user = self.own_user()?;
        let sdk_room = self.room(room)?;
        // Without a token the server begins with the latest event.
        let (from, to, mut known) = match Gap::from_text(gap) {
            Some(gap) => (Some(gap.from), gap.to, gap.known),
            None if *gap == TimelineGap::whole_timeline() => (None, None, Vec::new()),
            None => return Err(UsirError::invalid_input("not a gap of a timeline")),
        };
        let mut options = MessagesOptions::backward().from(from.as_deref());
        options.to = to.clone();
        options.limit = u32::try_from(limit).unwrap_or(PAGE_SIZE).clamp(1, PAGE_SIZE).into();
        let page = sdk_room
            .messages(options)
            .await
            .map_err(|e| match e.as_client_api_error() {
                Some(answer) if answer.status_code.as_u16() == 400 => UsirError::new(
                    ErrorKind::NotFound,
                    matrix_codes::GAP_REFUSED,
                    "the server does not take the gap any more",
                ),
                _ => sdk("fill a gap", e),
            })?;
        let timeline = [(sdk_room.room_id(), page.chunk.as_slice())];
        self.note_sessions_used(&timeline).await?;
        self.note_missing_keys(&timeline).await?;
        let senders = Senders::of(self.crypto_store.as_ref(), &timeline, &[]).await?;
        let room_id = sdk_room.room_id().to_owned();
        let is_known = |event: &TimelineEvent| known.iter().any(|known| event.event_id() == Some(known));
        let (deleted, events): (Vec<_>, Vec<_>) = page.chunk.iter().rev().partition(|event| convert::is_deleted(event));
        let deleted = deleted.into_iter().filter_map(TimelineEvent::event_id);
        let deleted = deleted.map(|event| EventId::new(event.as_str())).collect();
        let events = events.into_iter().filter(|event| !is_known(event));
        let mut events: Vec<RoomEvent> = events
            .filter_map(|event| convert::room_event(&room_id, event, &senders))
            .collect();
        // Nothing comes before the creation of the room.
        let is_all = events.first().is_some_and(|event| event.event_type == "m.room.create");
        let end = page.end.filter(|end| Some(end) != from.as_ref() && !is_all);
        events.retain(|event| self.shows(event, &own_user));
        self.follow(unknown_senders(&events)).await;
        let came: HashSet<_> = history::ids(&page.chunk).collect();
        known.retain(|event| !came.contains(&**event));
        let left = end.map(|from| Gap { from, to, known }.to_text());
        Ok(GapPage { events, deleted, left })
    }

    fn join_gaps(&self, earlier: &TimelineGap, later: &TimelineGap) -> Option<TimelineGap> {
        let later = Gap::from_text(later)?;
        let earlier = match *earlier == TimelineGap::whole_timeline() {
            true => Gap {
                to: None,
                ..later.clone()
            },
            false => Gap::from_text(earlier)?,
        };
        Some(earlier.up_to(later).to_text())
    }

    fn goes_to_the_beginning(&self, gap: &TimelineGap) -> bool {
        *gap == TimelineGap::whole_timeline() || Gap::from_text(gap).is_some_and(|gap| gap.to.is_none())
    }

    async fn members(&self, room: &RoomId) -> Result<Vec<Member>> {
        let room = self.room(room)?;
        if room.state() == RoomState::Joined {
            self.lists.read(&room, Who::There).await?;
        }
        self.member_list(&room).await
    }

    async fn complete_members(&self, room: &RoomId) -> Result<Vec<Member>> {
        let room = self.room(room)?;
        if room.state() != RoomState::Joined {
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::M_FORBIDDEN,
                "the account is not in the room",
            ));
        }
        self.lists.complete(&room).await?;
        self.member_list(&room).await
    }

    async fn room_creator(&self, room: &RoomId) -> Result<Option<UserId>> {
        self.own_user()?;
        let Some(sdk_room) = self.client.get_room(&parse_room(room)?) else {
            return Ok(None);
        };
        // The SDK keeps the creation event in the room's info, from the
        // state or the stripped state, also after the stripped state is
        // dropped when an invited or knocked room is left.
        let as_told = || {
            let create = sdk_room.create_content()?;
            Some(UserId::new(create.creator.as_str()))
        };
        if !room_creation::is_hash(room) {
            return Ok(as_told());
        }
        match self.creation(&sdk_room).await {
            Ok(Some(creation)) => Ok(Some(creation.creator)),
            // A member gets the whole event with the next sync.
            Ok(None) if sdk_room.state() == RoomState::Joined => Ok(None),
            Ok(None) => Ok(as_told()),
            Err(e) if e.code == matrix_codes::ROOM_CREATION_UNPROVEN => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn room_creation(&self, room: &RoomId) -> Result<Option<RoomCreation>> {
        self.own_user()?;
        match self.client.get_room(&parse_room(room)?) {
            Some(room) => self.creation(&room).await,
            None => Ok(None),
        }
    }

    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()> {
        let own_user = self.own_user()?;
        let sdk_room = self.room(room)?;
        // The SDK asks for the members of a room itself before a message.
        self.lists.watch(&sdk_room);
        let recipients = match &rule {
            KeyRule::Unencrypted => None,
            KeyRule::Community { space } => {
                let creation = self.creation(&sdk_room).await?.ok_or_else(|| {
                    UsirError::new(
                        ErrorKind::NotFound,
                        codes::M_NOT_FOUND,
                        "the creation event of the room is not known here",
                    )
                })?;
                // Whoever has no valid ID is no member either.
                let creators = creation.creators();
                let creators = creators.iter().filter_map(|user| parse_user(user).ok()).collect();
                let space = parse_room(space)?;
                Some(Recipients::Community { space, creators })
            }
            KeyRule::Direct { peer, master_key } => {
                let peer = parse_user(peer)?;
                if peer == own_user {
                    return Err(UsirError::invalid_input(
                        "the peer of a direct chat is the account itself",
                    ));
                }
                Some(Recipients::Peer {
                    peer,
                    master_key: master_key.as_str().to_owned(),
                })
            }
        };
        let room_id = sdk_room.room_id().to_owned();
        let _one_at_a_time = self.rule_lock.lock().await;
        let earlier = self.rules.rule(&room_id);
        // The other way is fine, it only narrows who gets the keys: a
        // server may name a direct chat as a room of a community, whose
        // engine then sets its rule before the chat's own does.
        if earlier.as_ref().is_some_and(is_direct) && !is_direct(&rule) {
            return Err(UsirError::invalid_input("a direct chat never becomes a community room"));
        }
        let renew = match &earlier {
            Some(earlier) => *earlier != rule,
            None => recipients.as_ref().is_some_and(|r| self.rules.missed_leaving(r)),
        };
        if renew {
            // Meanwhile the room has no rule and sends nothing: a message
            // allowed by the new rule must not use the earlier room key.
            let earlier = self.rules.remove(&room_id);
            if let Err(e) = sdk_room.discard_room_key().await {
                // The same call again must find that the rule differs.
                if let Some((earlier, recipients)) = earlier {
                    self.rules.set(room_id, earlier, recipients);
                }
                return Err(sdk("discard room key", e));
            }
        }
        self.rules.set(room_id, rule, recipients);
        self.alerted().retain(|alert| alert_room(alert) != room);
        self.outsiders().forget(room);
        Ok(())
    }

    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.rules.rule(&parse_room(room).ok()?)
    }

    async fn send_state(&self, room: &RoomId, event: StateEvent) -> Result<EventId> {
        let response = self
            .room(room)?
            .send_state_event_raw(&event.event_type, &event.state_key, event.content)
            .await
            .map_err(|e| sdk("send state", e))?;
        Ok(EventId::new(response.event_id.as_str()))
    }

    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId> {
        let sent = self.send(room, &TransactionId::new(), event_type, content).await?;
        Ok(sent.event_id)
    }

    async fn send_message_as(
        &self,
        room: &RoomId,
        id: &MessageId,
        event_type: &str,
        content: Value,
    ) -> Result<SentMessage> {
        self.send(room, id.as_str().into(), event_type, content).await
    }

    async fn own_room_keys(&self, room: &RoomId) -> Result<Vec<RoomKeyId>> {
        let sdk_room = self.room(room)?;
        let device = self.client.encryption().curve25519_key().await;
        let device = device.ok_or_else(UsirError::no_session)?;
        // How well the store knows this device changes with the identity of
        // the account, and a session keeps what it was made with.
        let all = [
            SenderDataType::UnknownDevice,
            SenderDataType::DeviceInfo,
            SenderDataType::VerificationViolation,
            SenderDataType::SenderUnverified,
            SenderDataType::SenderVerified,
        ];
        let sessions = room_keys::of_device(self.crypto_store.as_ref(), device, &all)
            .await
            .map_err(|e| store_error("read the keys of this device", e))?;
        // One that came from elsewhere only says that it is of this device.
        let own = sessions
            .iter()
            .filter(|session| session.room_id() == sdk_room.room_id() && !session.has_been_imported());
        Ok(own.map(|session| RoomKeyId::new(session.session_id())).collect())
    }

    async fn redact(&self, room: &RoomId, event: &EventId) -> Result<()> {
        let event = parse_event(event)?;
        // The server takes a repetition for the same deletion.
        let transaction = OwnedTransactionId::from(format!("redact-{event}"));
        let deleted = self.room(room)?.redact(&event, None, Some(transaction)).await;
        deleted.map(drop).map_err(|e| http_error("delete message", &e))
    }

    async fn nudge(&self, room: &RoomId) -> Result<()> {
        // Not with the SDK's room, which encrypts whatever it sends here.
        let room_id = self.room(room)?.room_id().to_owned();
        let content = Raw::new(&json!({ "v": 1 })).map_err(|e| UsirError::internal(format!("write a nudge: {e}")))?;
        let request = send_message_event::v3::Request::new_raw(
            room_id,
            TransactionId::new(),
            NUDGE.into(),
            content.cast_unchecked(),
        );
        match self.client.send(request).await.map_err(matrix_sdk::Error::from) {
            Ok(_) => Ok(()),
            Err(e) if never_connected(&e) => Err(not_sent(sdk("nudge", e))),
            Err(e) => Err(sdk("nudge", e)),
        }
    }

    async fn reserve_media(&self) -> Result<MediaUri> {
        let step = "reserve an address";
        self.own_user()?;
        let reserved = self.client.send(create_mxc_uri::v1::Request::default()).await;
        let reserved = reserved.map_err(|e| http_error(step, &e))?;
        MediaUri::parse(reserved.content_uri.as_str()).ok_or_else(|| unreadable(step))
    }

    async fn upload_media(&self, to: &MediaUri, media_type: &str, size: u64, bytes: MediaStream) -> Result<()> {
        let path = ["upload", to.server_name(), to.media_id()];
        let request = self.for_file(&self.files.clients()?.uploads, Method::PUT, ["media", "v3"], &path, &[])?;
        self.files.run(media::upload(request, media_type, size, bytes)).await
    }

    async fn download_media(&self, from: &MediaUri) -> Result<MediaDownload> {
        let path = ["media", "download", from.server_name(), from.media_id()];
        // Whoever has the address of a file that is still to come asks again.
        let at_once = [("timeout_ms", "0")];
        let client = self.files.clients()?.downloads;
        let request = self.for_file(&client, Method::GET, ["client", "v1"], &path, &at_once)?;
        media::download(request).await
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        let user_id = parse_user(user)?;
        let encryption = self.client.encryption();
        let known = encryption.get_user_devices(&user_id).await;
        let has_some = known.map_err(|e| sdk("read devices", e))?.devices().next().is_some();
        if !has_some || !self.tracks(&user_id).await? {
            // One query for the devices and the identity: this device does
            // not follow the account yet, or has found nothing of it.
            self.fetch_identity(&user_id).await?;
        }
        // One identity, read once, and every device checked against it: the
        // server may replace the identity at any moment, also between this
        // and the next call.
        let identity = stored_identity(self.crypto_store.as_ref(), &user_id).await?;
        let devices = encryption
            .get_user_devices(&user_id)
            .await
            .map_err(|e| sdk("read devices", e))?;
        Ok(devices
            .devices()
            .map(|device| DeviceInfo {
                user_id: user.clone(),
                device_id: DeviceId::new(device.device_id().as_str()),
                key: device_key(device.as_device_keys()),
                display_name: device.display_name().map(ToOwned::to_owned),
                signed_by: signer(identity.as_ref(), &device),
            })
            .collect())
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<ToDeviceReport> {
        self.own_user()?;
        let mut report = ToDeviceReport::default();
        let Some(user) = target_account(targets)? else {
            return Ok(report);
        };
        let user_id = parse_user(user)?;
        let encryption = self.client.encryption();
        let mut found = Vec::new();
        let mut asked = false;
        let mut unanswered = None;
        for target in targets {
            let device_id: OwnedDeviceId = target.device_id.as_str().into();
            let mut device = encryption
                .get_device(&user_id, &device_id)
                .await
                .map_err(|e| stores_error("read device", &e))?;
            if device.is_none() && !asked {
                // A device this device has not seen yet: ask the server
                // once.
                match self.fetch_identity(&user_id).await {
                    Err(error) if error.code == matrix_codes::OTHER_SERVER_UNREACHABLE => unanswered = Some(error),
                    answered => drop(answered?),
                }
                asked = true;
                device = encryption
                    .get_device(&user_id, &device_id)
                    .await
                    .map_err(|e| stores_error("read device", &e))?;
            }
            found.push((target.clone(), device));
        }
        // The check is on the very keys that the message is encrypted for,
        // not on whatever has the same device ID at another moment: the SDK
        // never lets a known device change its keys, but it forgets one that
        // the server leaves out of an answer, and then takes the same ID with
        // other keys as a new device.
        let identity = stored_identity(self.crypto_store.as_ref(), &user_id).await?;
        let mut devices = Vec::new();
        for (target, device) in found {
            match device {
                Some(device) if signer(identity.as_ref(), &device).as_ref() == Some(signed_by) => {
                    devices.push((target, device));
                }
                _ => report.failed.push(target),
            }
        }
        if devices.is_empty() {
            return unanswered.map_or(Ok(report), Err);
        }

        let raw: Raw<AnyToDeviceEventContent> = Raw::new(&content)
            .map_err(|e| UsirError::invalid_input(format!("to-device content: {e}")))?
            .cast_unchecked();
        let failed = encryption
            .encrypt_and_send_raw_to_device(
                devices.iter().map(|(_, device)| device).collect(),
                event_type,
                raw,
                self.key_recipients.strategy(),
            )
            .await
            .map_err(|e| sdk("send to-device", e))?;
        for (target, _) in &devices {
            let missed = failed.iter().any(|(user, device)| {
                user.as_str() == target.user_id.as_str() && device.as_str() == target.device_id.as_str()
            });
            if missed {
                report.failed.push(target.clone());
            }
        }
        Ok(report)
    }

    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>> {
        let request = get_room_account_data::v3::Request::new(
            self.own_user()?,
            parse_room(room)?,
            RoomAccountDataEventType::from(event_type),
        );
        let content: Value = match self.client.send(request).await {
            Ok(response) => response
                .account_data
                .deserialize_as_unchecked()
                .map_err(|e| stores_error("read account data", &e))?,
            Err(e) => {
                let error = http_error("read account data", &e);
                if error.kind == ErrorKind::NotFound {
                    return Ok(None);
                }
                return Err(error);
            }
        };
        Ok(Some(content).filter(|c| c.as_object().is_none_or(|o| !o.is_empty())))
    }

    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        let data = Raw::new(&content)
            .map_err(|e| UsirError::invalid_input(format!("account data: {e}")))?
            .cast_unchecked();
        let request = set_room_account_data::v3::Request::new_raw(
            self.own_user()?,
            parse_room(room)?,
            RoomAccountDataEventType::from(event_type),
            data,
        );
        self.client
            .send(request)
            .await
            .map_err(|e| http_error("write account data", &e))?;
        Ok(())
    }

    async fn ignore_list(&self) -> Result<Option<BTreeSet<UserId>>> {
        self.own_user()?;
        ignoring::synced(&self.client).await
    }

    async fn set_ignore_list(&self, users: &BTreeSet<UserId>) -> Result<()> {
        self.own_user()?;
        ignoring::write(&self.client, users).await
    }

    async fn set_own_room_profile(&self, room: &RoomId, profile: &RoomProfile) -> Result<()> {
        const STEP: &str = "set the profile in a room";
        let own_user = self.own_user()?;
        let room_id = parse_room(room)?;
        // Asked of the server: this device may not have heard yet that the
        // account is out, and what is written here is a join then.
        let member = get_state_event_for_key::v3::Request::new(
            room_id.clone(),
            StateEventType::RoomMember,
            own_user.to_string(),
        );
        let member = self.client.send(member).await.map_err(|e| http_error(STEP, &e))?;
        let member: Value = member
            .into_content()
            .deserialize_as_unchecked()
            .map_err(|_| UsirError::internal(format!("{STEP}: the server sent a member event that cannot be read")))?;
        if member["membership"] != "join" {
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::M_FORBIDDEN,
                format!("{STEP}: the account is not in it"),
            ));
        }
        // Synapse fills in what is missing from the global profile.
        let mut content = json!({ "membership": "join" });
        if let Some(name) = &profile.displayname {
            content["displayname"] = json!(name);
        }
        if let Some(picture) = &profile.avatar_url {
            content["avatar_url"] = json!(picture);
        }
        let content = Raw::new(&content)
            .map_err(|e| UsirError::invalid_input(format!("{STEP}: {e}")))?
            .cast_unchecked();
        let request =
            send_state_event::v3::Request::new_raw(room_id, StateEventType::RoomMember, own_user.to_string(), content);
        self.client.send(request).await.map_err(|e| http_error(STEP, &e))?;
        Ok(())
    }

    async fn set_global_name(&self, name: Option<&str>) -> Result<()> {
        self.own_user()?;
        let set = self.client.account().set_display_name(name).await;
        set.map_err(|e| sdk("set the name of the account", e))
    }

    async fn set_global_avatar(&self, uri: Option<&MediaUri>) -> Result<()> {
        self.own_user()?;
        let uri = uri.map(|uri| <&MxcUri>::from(uri.as_str()));
        let set = self.client.account().set_avatar_url(uri).await;
        set.map_err(|e| sdk("set the picture of the account", e))
    }

    async fn profile_field(&self, user: &UserId, field: &str) -> Result<Option<Value>> {
        self.own_user()?;
        let request = get_profile_field::v3::Request::new(parse_user(user)?, profile_field_name(field)?);
        // The endpoint asks for no token, but a server may let only its
        // accounts read profiles, so the token goes along. As for every
        // request, no retries.
        let config = RequestConfig::new().disable_retry().force_auth();
        match self.client.send(request).with_request_config(config).await {
            Ok(response) => Ok(response
                .value
                .filter(|value| value.field_name().as_str() == field)
                .map(|value| value.value().into_owned())),
            Err(e) => {
                let error = http_error("read a profile field", &e);
                if error.kind == ErrorKind::NotFound {
                    return Ok(None);
                }
                Err(error)
            }
        }
    }

    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> Result<()> {
        self.own_user()?;
        let name = profile_field_name(field)?;
        if matches!(name, ProfileFieldName::DisplayName | ProfileFieldName::AvatarUrl) {
            return Err(UsirError::invalid_input(
                "displayname and avatar_url are not set as profile fields",
            ));
        }
        let account = self.client.account();
        match value {
            Some(value) => {
                let value = ProfileFieldValue::new(field, value)
                    .map_err(|e| UsirError::invalid_input(format!("profile field: {e}")))?;
                account
                    .set_profile_field(value)
                    .await
                    .map_err(|e| sdk("write a profile field", e))
            }
            None => account
                .delete_profile_field(name)
                .await
                .map_err(|e| sdk("delete a profile field", e)),
        }
    }
}

#[async_trait]
impl CryptoGateway for MatrixClient {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        self.own_user()?;
        let failed = |e| sdk("set up cross-signing", e);
        let (encryption, recovery) = (self.client.encryption(), self.recovery()?);
        // Never resets an existing identity, which would revoke the trust of
        // every other device of the account.
        encryption
            .bootstrap_cross_signing_if_needed(None)
            .await
            .map_err(failed)?;
        let own = recovery.own_cross_signing().await?;
        if own.has_private_keys {
            if !own.device_signed {
                recovery.finish_taking_keys().await?;
            }
        } else if recovery.held_master_key().await?.is_some() {
            // An earlier run stopped before the server had the identity, which
            // matrix-sdk has kept and takes for the account's.
            encryption.bootstrap_cross_signing(None).await.map_err(failed)?;
            recovery.note_held_identity().await?;
        }
        Ok(())
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        self.recovery()?.own_cross_signing().await
    }

    async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        self.recovery()?.held_master_key().await
    }

    async fn last_held_master_key(&self) -> Result<Option<MasterKey>> {
        self.recovery()?.last_held_master_key().await
    }

    async fn sign_with_device_key(&self, message: &str) -> Result<[u8; 64]> {
        let user = self.own_user()?;
        let machine = self.base.olm_machine().await;
        let machine = machine
            .as_ref()
            .ok_or_else(|| UsirError::internal("sign: no crypto machine"))?;
        // While this device holds the private master key, that one signs as
        // well, which nobody asked for here.
        let signatures = machine.sign(message).await.map_err(|e| store_error("sign", e))?;
        let key_id = DeviceKeyId::from_parts(DeviceKeyAlgorithm::Ed25519, machine.device_id());
        signatures
            .get_signature(&user, &key_id)
            .map(|signature| signature.to_bytes())
            .ok_or_else(|| UsirError::internal("sign: no signature of this device"))
    }

    async fn own_device_signing_key(&self, device: &DeviceId) -> Result<Option<[u8; 32]>> {
        let user = self.own_user()?;
        let encryption = self.client.encryption();
        // One query for the identity and all devices of the account; those
        // the server leaves out are gone from the store after it.
        encryption
            .request_user_identity(&user)
            .await
            .map_err(|e| sdk("query own devices", e))?;
        let device: OwnedDeviceId = device.as_str().into();
        let device = encryption
            .get_device(&user, &device)
            .await
            .map_err(|e| stores_error("read device", &e))?;
        Ok(device
            .and_then(|device| device.ed25519_key())
            .map(|key| *key.as_bytes()))
    }

    async fn message_keys(
        &self,
        room: &RoomId,
        events: &[EventId],
        is_shown: &(dyn for<'e> Fn(&'e RoomEvent) -> bool + Send + Sync),
    ) -> Result<Vec<MessageKey>> {
        let room = self.room(room)?;
        let mut keys = Vec::with_capacity(events.len());
        for event in events {
            keys.push(self.message_key(&room, event, is_shown).await?);
        }
        Ok(keys)
    }

    async fn export_private_keys(&self) -> Result<PrivateKeys> {
        self.recovery()?.export_private_keys().await
    }

    async fn import_private_keys(&self, keys: &PrivateKeys) -> Result<RecoveryOutcome> {
        let recovery = self.recovery()?;
        let _stopped = self.verifier.stop().await;
        recovery.import_private_keys(keys).await
    }

    async fn export_room_keys(&self) -> Result<BoxStream<'static, Result<Value>>> {
        self.own_user()?;
        room_keys::export_all(Arc::clone(&self.crypto_store), Arc::clone(&self.key_rooms)).await
    }

    async fn import_room_keys(&self, room_keys: Vec<Value>) -> Result<RoomKeysImported> {
        self.own_user()?;
        room_keys::import_all(&self.base, room_keys).await
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.own_user()?;
        let identity = self.identity(&parse_user(user)?).await?;
        Ok(PeerCrossSigning {
            master_key: identity.as_ref().and_then(master_key),
            verified: !self.pause.is_paused() && identity.is_some_and(|i| i.is_verified()),
        })
    }

    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.own_user()?;
        let identity = self.fetch_identity(&parse_user(user)?).await?;
        Ok(PeerCrossSigning {
            master_key: identity.as_ref().and_then(master_key),
            verified: !self.pause.is_paused() && identity.is_some_and(|i| i.is_verified()),
        })
    }

    fn generate_recovery_key(&self) -> Result<RecoveryKey> {
        Ok(RecoveryKey::new(recovery::generate_recovery_key().to_string()))
    }

    fn read_recovery_key(&self, text: &str) -> Result<Option<RecoveryKey>> {
        Ok(recovery::is_recovery_key(text).then(|| RecoveryKey::new(text.to_owned())))
    }

    async fn recovery_state(&self) -> Result<RecoveryState> {
        self.recovery()?.state().await
    }

    async fn default_recovery_key(&self) -> Result<Option<RecoveryKeyCheck>> {
        self.recovery()?.default_key_check().await
    }

    async fn default_recovery_key_id(&self) -> Result<Option<String>> {
        self.own_user()?;
        recovery::default_key_id(&self.client).await
    }

    async fn recovery_note(&self) -> Result<Option<RecoveryNote>> {
        self.own_user()?;
        recovery::note(&self.client).await
    }

    async fn set_recovery_note(&self, note: &RecoveryNote) -> Result<()> {
        self.own_user()?;
        recovery::set_note(&self.client, note).await
    }

    async fn opens_recovery_key(&self, secret: &RecoverySecret) -> Result<bool> {
        self.recovery()?.opens_a_key(secret).await
    }

    async fn opens(&self, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
        recovery::opens(secret, check).await
    }

    async fn recovery_key_check(&self, secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
        recovery::check_for(secret).await
    }

    async fn enable_recovery(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        self.recovery()?.enable(secret).await
    }

    async fn recover(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        let recovery = self.recovery()?;
        let _stopped = self.verifier.stop().await;
        recovery.recover(secret).await
    }

    async fn change_recovery_secret(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        self.recovery()?.change(current, new).await
    }

    async fn restore_room_keys_from_backup(&self) -> Result<u64> {
        let recovery = self.recovery()?;
        // The SDK stores the token with the rooms of the sync that gave it.
        let synced = self.sync_token().await?.is_some();
        recovery.restore_room_keys(&self.history_lock, synced).await
    }

    async fn restore_room_keys_with(&self, secret: &RecoverySecret) -> Result<u64> {
        let recovery = self.recovery()?;
        let synced = self.sync_token().await?.is_some();
        recovery.restore_room_keys_with(secret, synced).await
    }

    async fn reset_key_backup(&self, recovery: &RecoverySecret) -> Result<()> {
        self.recovery()?.reset_backup(recovery, self.clock.as_deref()).await
    }

    async fn secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        self.recovery()?.app_secret(recovery, name).await
    }

    async fn set_secret(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        self.recovery()?.set_app_secret(recovery, name, value).await
    }

    async fn cross_signing_master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        self.recovery()?.master_secret(recovery).await
    }

    async fn prepare_key_rotation(
        &self,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &canonical_json::Value,
    ) -> Result<KeyRotationPrepared> {
        self.recovery()?.prepare(current, new, chain).await
    }

    async fn key_rotation_chain(&self, recovery: &RecoverySecret) -> Result<KeyRotationChain> {
        self.recovery()?.rotation_chain(recovery).await
    }

    async fn pause_for_key_rotation(&self) -> Result<()> {
        let recovery = self.recovery()?;
        self.pause.begin(self.crypto_store.as_ref()).await?;
        self.answer_room_key_requests().await;
        drop(self.verifier.stop().await);
        recovery.let_upload_end(self.clock.as_deref()).await;
        Ok(())
    }

    async fn resume_after_key_rotation(&self) -> Result<()> {
        self.own_user()?;
        self.pause.end(self.crypto_store.as_ref()).await?;
        self.answer_room_key_requests().await;
        Ok(())
    }

    fn paused_for_key_rotation(&self) -> Result<bool> {
        self.own_user()?;
        Ok(self.pause.is_paused())
    }

    async fn abandon_key_rotation(&self, new: &RecoverySecret) -> Result<()> {
        let recovery = self.recovery()?;
        let key = recovery.key_to_abandon(new).await?;
        self.resume_after_key_rotation().await?;
        match key {
            Some(key) => recovery.abandon_key(&key).await,
            None => Ok(()),
        }
    }

    async fn set_default_recovery_key(&self, new: &RecoverySecret) -> Result<()> {
        self.recovery()?.set_default(new).await
    }

    async fn create_default_recovery_key(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        self.recovery()?.create_default(secret).await
    }

    async fn start_cross_signing_reset(&self) -> Result<MasterKey> {
        let new = PendingReset::new(self.own_user()?);
        let master_key = new.master_key();
        let store = self.crypto_store.as_ref();
        let mut pending = self.pending_reset.lock().await;
        PendingReset::forget(store).await?;
        self.pause.note_reset(store, &master_key).await?;
        *pending = Some(new);
        Ok(master_key)
    }

    async fn submit_cross_signing_reset(&self) -> Result<CrossSigningReset> {
        self.own_user()?;
        let _stopped = self.verifier.stop().await;
        let mut pending = self.pending_reset.lock().await;
        if pending.is_none() {
            *pending = self.unanswered_reset().await?;
        }
        let new = pending.as_mut().ok_or_else(reset::not_started)?;
        let outcome = new.submit(&self.client, self.crypto_store.as_ref()).await?;
        if outcome == CrossSigningReset::Done {
            self.take_reset_keys(&mut pending).await?;
        }
        Ok(outcome)
    }

    async fn finish_cross_signing_reset(&self, credential: &ReauthCredential) -> Result<()> {
        self.own_user()?;
        let _stopped = self.verifier.stop().await;
        let mut pending = self.pending_reset.lock().await;
        let new = pending.as_ref().ok_or_else(reset::not_started)?;
        new.finish(&self.client, self.crypto_store.as_ref(), credential).await?;
        self.take_reset_keys(&mut pending).await
    }

    async fn store_cross_signing_keys(&self, recovery: &RecoverySecret, master_key: &MasterKey) -> Result<()> {
        self.recovery()?.store_cross_signing_keys(recovery, master_key).await
    }

    async fn discard_outbound_room_keys(&self) -> Result<()> {
        self.own_user()?;
        room_keys::discard_outbound(&self.client).await
    }

    async fn finish_key_rotation(&self, recovery: &RecoverySecret) -> Result<OldKeyBackups> {
        let synced = self.sync_token().await?.is_some();
        self.recovery()?.finish_rotation(recovery, synced).await
    }

    async fn request_verification(&self) -> Result<Arc<dyn DeviceVerification>> {
        self.verifier.request().await
    }

    fn verification_requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        self.verifier.requests()
    }

    async fn accept_verification(&self, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        self.verifier.accept(id).await
    }

    async fn decline_verification(&self, id: &str) -> Result<()> {
        self.verifier.decline(id).await
    }
}

#[async_trait]
impl Pushers for MatrixClient {
    async fn pushers(&self) -> Result<Vec<Pusher>> {
        self.own_user()?;
        pushers::list(&self.client).await
    }

    async fn set_pusher(&self, pusher: &Pusher) -> Result<()> {
        self.own_user()?;
        pushers::set(&self.client, pusher).await
    }

    async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()> {
        self.own_user()?;
        pushers::remove(&self.client, app_id, pushkey).await
    }
}

#[async_trait]
impl PushRules for MatrixClient {
    async fn push_rule(&self, kind: PushRuleKind, id: &str) -> Result<Option<PushRule>> {
        self.own_user()?;
        push_rules::get(&self.client, kind, id).await
    }

    async fn set_push_rule(&self, rule: &PushRule) -> Result<()> {
        self.own_user()?;
        push_rules::set(&self.client, rule).await
    }

    async fn remove_push_rule(&self, kind: PushRuleKind, id: &str) -> Result<()> {
        self.own_user()?;
        push_rules::remove(&self.client, kind, id).await
    }

    async fn synced_push_rules(&self) -> Result<Option<Vec<PushRule>>> {
        self.own_user()?;
        push_rules::synced(&self.client).await
    }
}

/// The answer of `wanted`, while `other` goes on beside it for as long as that
/// takes.
async fn beside<T>(wanted: impl Future<Output = T>, other: impl Future<Output = ()>) -> T {
    let other = async {
        other.await;
        future::pending::<Infallible>().await
    };
    tokio::select! {
        biased;
        answer = wanted => answer,
        never = other => match never {},
    }
}

/// The Megolm session and message index of the encrypted event `json`.
pub(crate) fn megolm_position(json: &Value) -> Result<(String, u32)> {
    let content = &json["content"];
    let megolm = json["type"] == "m.room.encrypted" && content["algorithm"] == "m.megolm.v1.aes-sha2";
    let (true, Some(session_id), Some(ciphertext)) =
        (megolm, content["session_id"].as_str(), content["ciphertext"].as_str())
    else {
        return Err(UsirError::invalid_input("the event is not encrypted with Megolm"));
    };
    let message = MegolmMessage::from_base64(ciphertext)
        .map_err(|_| UsirError::invalid_input("the event's ciphertext is not a Megolm message"))?;
    Ok((session_id.to_owned(), message.message_index()))
}

/// The room an alert is about.
fn alert_room(alert: &KeyRuleAlert) -> &RoomId {
    match alert {
        KeyRuleAlert::CreatorDevice { room_id, .. }
        | KeyRuleAlert::OutsideCommunity { room_id, .. }
        | KeyRuleAlert::ExtraMember { room_id, .. }
        | KeyRuleAlert::PeerKeyChanged { room_id, .. } => room_id,
    }
}

/// Whether the `answer` to a question for the keys of `user` tells anything
/// of them. It names every server that did not answer the account's own, but
/// that one can have what was asked for all the same, from another try: then
/// it gives the devices, and both public keys of the identity or neither.
fn tells_of(answer: &get_keys::v3::Response, user: &OwnedUserId) -> bool {
    let has_answered = !answer.failures.contains_key(user.server_name().as_str());
    let has_identity = answer.master_keys.contains_key(user);
    let has_all = answer.device_keys.contains_key(user) && has_identity == answer.self_signing_keys.contains_key(user);
    has_answered || has_all
}

/// The master key of `identity` if that identity signed `device`.
fn signer(identity: Option<&UserIdentityData>, device: &DeviceData) -> Option<MasterKey> {
    let identity = identity.filter(|identity| vouches_for(identity, device.as_device_keys()))?;
    master_key_of(identity)
}

fn is_direct(rule: &KeyRule) -> bool {
    matches!(rule, KeyRule::Direct { .. })
}

fn master_key(identity: &UserIdentity) -> Option<MasterKey> {
    identity
        .master_key()
        .get_first_key()
        .map(|key| MasterKey::new(key.to_base64()))
}

pub(crate) fn parse_room(room: &RoomId) -> Result<OwnedRoomId> {
    room.as_str()
        .try_into()
        .map_err(|_| UsirError::invalid_input("not a Matrix room ID"))
}

fn servers(via: &[String]) -> Result<Vec<OwnedServerName>> {
    via.iter()
        .map(|server| {
            OwnedServerName::try_from(server.as_str()).map_err(|_| UsirError::invalid_input("not a server name"))
        })
        .collect()
}

fn profile_field_name(field: &str) -> Result<ProfileFieldName> {
    if field.is_empty() {
        return Err(UsirError::invalid_input("a profile field needs a name"));
    }
    Ok(ProfileFieldName::from(field))
}

/// Events in a page of `/messages` when paging back through a gap: the
/// most Synapse gives (`MAX_LIMIT`).
const PAGE_SIZE: u32 = 1000;

/// Pages of `/messages` one history invite reads at most, 100,000
/// encrypted messages; the next invite goes on from there.
const MAX_PAGES: usize = 100;

/// What a sync is to bring: of each room up to `limit` events, and of the
/// members that this device has not heard of only those who wrote them.
/// Nobody shows who is online, who is typing and who has read what.
fn what_syncs_bring(limit: u16) -> sync_events::v3::Filter {
    let mut filter = FilterDefinition::default();
    filter.presence = Filter::ignore_all();
    filter.room.ephemeral = RoomEventFilter::ignore_all();
    filter.room.timeline.limit = Some(limit.into());
    filter.room.state.lazy_load_options = LazyLoadOptions::Enabled {
        include_redundant_members: false,
    };
    filter.into()
}

/// Only encrypted messages, without the member events of their senders.
fn encrypted_messages() -> RoomEventFilter {
    let mut filter = RoomEventFilter::default();
    filter.types = Some(vec!["m.room.encrypted".to_owned()]);
    filter.lazy_load_options = LazyLoadOptions::Enabled {
        include_redundant_members: false,
    };
    filter
}

/// The server refuses to page from a token (HTTP 400), for example one it
/// no longer takes: asking again would not help.
fn token_refused(err: &HttpError) -> bool {
    err.as_client_api_error()
        .is_some_and(|api| api.status_code.as_u16() == 400)
}

fn gap_store_error(err: CryptoStoreError) -> UsirError {
    stores_error("keep the gaps in the timeline", &err)
}

/// The `origin_server_ts` of a timeline event.
fn event_time(event: &TimelineEvent) -> Option<Timestamp> {
    let ts: MilliSecondsSinceUnixEpoch = event.raw().get_field("origin_server_ts").ok().flatten()?;
    Some(Timestamp::from_millis(i64::from(ts.get())))
}

pub(crate) fn parse_event(event: &EventId) -> Result<OwnedEventId> {
    event
        .as_str()
        .try_into()
        .map_err(|_| UsirError::invalid_input("not a Matrix event ID"))
}

pub(crate) fn parse_user(user: &UserId) -> Result<OwnedUserId> {
    user.as_str()
        .try_into()
        .map_err(|_| UsirError::invalid_input("not a Matrix user ID"))
}
