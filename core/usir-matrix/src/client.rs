// SPDX-License-Identifier: AGPL-3.0-only

//! [`MatrixClient`]: one device on a Matrix homeserver, built on matrix-sdk.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::channel::mpsc;
use futures::lock::Mutex as AsyncMutex;
use futures::stream::BoxStream;
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::SyncSettings;
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState;
use matrix_sdk::encryption::identities::UserIdentity;
use matrix_sdk::ruma::api::client::config::{get_room_account_data, set_room_account_data};
use matrix_sdk::ruma::api::client::room::create_room;
use matrix_sdk::ruma::events::room::encryption::RoomEncryptionEventContent;
use matrix_sdk::ruma::events::{
    AnyInitialStateEvent, AnyToDeviceEventContent, InitialStateEvent, RoomAccountDataEventType, StateEventType,
};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedDeviceId, OwnedRoomId, OwnedUserId};
use matrix_sdk::{Client, Room, SessionMeta, SessionTokens, SqliteStoreConfig};
use matrix_sdk_base::crypto::CollectStrategy;
use serde_json::{Value, json};
use usir_types::crypto::{MasterKey, OwnCrossSigning, PeerCrossSigning};
use usir_types::error::codes;
use usir_types::matrix::{CreateRoom, DeviceInfo, DeviceTarget, Session, StateEvent, SyncItem, ToDeviceReport};
use usir_types::{CryptoGateway, DeviceId, ErrorKind, EventId, MatrixGateway, Result, RoomId, UserId, UsirError};

use crate::convert;
use crate::error::{http_error, sdk};

/// Which devices get the keys of encrypted messages: the room keys of room
/// messages, and every to-device message.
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixConfig {
    /// The homeserver's client API, for example `https://matrix.example.org`.
    pub homeserver_url: String,
    /// The directory of the SDK's SQLite stores, one per device.
    pub store_dir: PathBuf,
    /// Who gets the keys of encrypted messages.
    pub key_recipients: KeyRecipients,
    /// The name a new device gives itself at login.
    pub device_display_name: Option<String>,
}

impl MatrixConfig {
    /// A configuration with the default key recipients and no device name.
    pub fn new(homeserver_url: impl Into<String>, store_dir: impl Into<PathBuf>) -> Self {
        Self {
            homeserver_url: homeserver_url.into(),
            store_dir: store_dir.into(),
            key_recipients: KeyRecipients::default(),
            device_display_name: None,
        }
    }
}

/// One device on a Matrix homeserver: the real [`MatrixGateway`] and
/// [`CryptoGateway`].
///
/// Each client owns its store directory; use one client per device and
/// directory. Syncs run one at a time.
pub struct MatrixClient {
    client: Client,
    key_recipients: KeyRecipients,
    device_display_name: Option<String>,
    sync_lock: AsyncMutex<()>,
    subscribers: Mutex<Vec<mpsc::UnboundedSender<SyncItem>>>,
}

impl MatrixClient {
    /// Opens the SDK's stores in `config.store_dir`, encrypted with
    /// `store_key`, which must be 32 random bytes kept in the
    /// [`usir_types::SecretStore`]. Makes no request; call
    /// [`MatrixGateway::login_with_token`] or
    /// [`MatrixGateway::restore_session`] next.
    pub async fn new(config: MatrixConfig, store_key: &[u8; 32]) -> Result<Self> {
        let store = SqliteStoreConfig::new(&config.store_dir).key(Some(store_key));
        let client = Client::builder()
            .homeserver_url(&config.homeserver_url)
            .sqlite_store_with_config_and_cache_path(store, None::<PathBuf>)
            .with_room_key_recipient_strategy(config.key_recipients.strategy())
            // Inviting must not hand over the keys of earlier messages unless
            // the caller asks for it (WP3 adds that choice).
            .with_enable_share_history_on_invite(false)
            .build()
            .await
            .map_err(|e| UsirError::internal(format!("open the matrix client: {e}")))?;
        Ok(Self {
            client,
            key_recipients: config.key_recipients,
            device_display_name: config.device_display_name,
            sync_lock: AsyncMutex::new(()),
            subscribers: Mutex::new(Vec::new()),
        })
    }

    fn own_user(&self) -> Result<OwnedUserId> {
        self.client
            .user_id()
            .map(ToOwned::to_owned)
            .ok_or_else(UsirError::no_session)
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

    /// Whether this device keeps the device list of `user` up to date:
    /// accounts that share an encrypted room with it.
    async fn tracks(&self, user: &OwnedUserId) -> Result<bool> {
        let tracked = self
            .client
            .encryption()
            .tracked_users()
            .await
            .map_err(|e| UsirError::internal(format!("read tracked users: {e}")))?;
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
                .map_err(|e| UsirError::internal(format!("read identity: {e}")));
        }
        encryption
            .request_user_identity(user)
            .await
            .map_err(|e| sdk("query identity", e))
    }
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
        login.send().await.map_err(|e| sdk("log in", e))?;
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
            meta: SessionMeta { user_id, device_id },
            tokens: SessionTokens {
                access_token: session.access_token,
                refresh_token: session.refresh_token,
            },
        };
        self.client
            .restore_session(session)
            .await
            .map_err(|e| sdk("restore session", e))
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

    async fn sync_once(&self, timeout: Duration) -> Result<Vec<SyncItem>> {
        let own_user = self.own_user()?;
        let _one_at_a_time = self.sync_lock.lock().await;
        let response = self
            .client
            .sync_once(SyncSettings::default().timeout(timeout))
            .await
            .map_err(|e| sdk("sync", e))?;
        let items = convert::sync_items(own_user.as_str(), &response);
        self.subscribers()
            .retain(|subscriber| items.iter().all(|item| subscriber.unbounded_send(item.clone()).is_ok()));
        Ok(items)
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        let (sender, receiver) = mpsc::unbounded();
        self.subscribers().push(sender);
        receiver.boxed()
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
        let room = self
            .client
            .create_room(sdk_request)
            .await
            .map_err(|e| sdk("create room", e))?;
        Ok(RoomId::new(room.room_id().as_str()))
    }

    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let user = parse_user(user)?;
        self.room(room)?
            .invite_user_by_id(&user)
            .await
            .map_err(|e| sdk("invite", e))
    }

    async fn join(&self, room: &RoomId) -> Result<()> {
        let room_id = parse_room(room)?;
        self.client
            .join_room_by_id(&room_id)
            .await
            .map_err(|e| sdk("join", e))?;
        Ok(())
    }

    async fn leave(&self, room: &RoomId) -> Result<()> {
        self.room(room)?.leave().await.map_err(|e| sdk("leave", e))
    }

    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        let raw = self
            .room(room)?
            .get_state_event(StateEventType::from(event_type), state_key)
            .await
            .map_err(|e| sdk("read state", e))?;
        let event: Option<Value> = match raw {
            None => None,
            Some(RawAnySyncOrStrippedState::Sync(raw)) => raw.deserialize_as_unchecked().ok(),
            Some(RawAnySyncOrStrippedState::Stripped(raw)) => raw.deserialize_as_unchecked().ok(),
        };
        Ok(event.and_then(|mut event| event.get_mut("content").map(Value::take)))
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
        let response = self
            .room(room)?
            .send_raw(event_type, content)
            .await
            .map_err(|e| sdk("send message", e))?;
        Ok(EventId::new(response.response.event_id.as_str()))
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        let user_id = parse_user(user)?;
        if !self.tracks(&user_id).await? {
            // One query for the devices and the identity of an account this
            // device does not follow yet.
            self.identity(&user_id).await?;
        }
        let devices = self
            .client
            .encryption()
            .get_user_devices(&user_id)
            .await
            .map_err(|e| sdk("read devices", e))?;
        Ok(devices
            .devices()
            .map(|device| DeviceInfo {
                user_id: user.clone(),
                device_id: DeviceId::new(device.device_id().as_str()),
                display_name: device.display_name().map(ToOwned::to_owned),
                cross_signed: device.is_cross_signed_by_owner(),
            })
            .collect())
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        content: Value,
    ) -> Result<ToDeviceReport> {
        self.own_user()?;
        let encryption = self.client.encryption();
        let mut report = ToDeviceReport::default();
        let mut devices = Vec::new();
        let mut queried: Vec<OwnedUserId> = Vec::new();
        for target in targets {
            let user_id = parse_user(&target.user_id)?;
            let device_id: OwnedDeviceId = target.device_id.as_str().into();
            let mut device = encryption
                .get_device(&user_id, &device_id)
                .await
                .map_err(|e| UsirError::internal(format!("read device: {e}")))?;
            if device.is_none() && !queried.contains(&user_id) {
                // A device this device has not seen yet: ask the server once
                // per account.
                encryption
                    .request_user_identity(&user_id)
                    .await
                    .map_err(|e| sdk("query devices", e))?;
                queried.push(user_id.clone());
                device = encryption
                    .get_device(&user_id, &device_id)
                    .await
                    .map_err(|e| UsirError::internal(format!("read device: {e}")))?;
            }
            match device {
                Some(device) => devices.push((target.clone(), device)),
                None => report.failed.push(target.clone()),
            }
        }
        if devices.is_empty() {
            return Ok(report);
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
                .map_err(|e| UsirError::internal(format!("read account data: {e}")))?,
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
}

#[async_trait]
impl CryptoGateway for MatrixClient {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        self.own_user()?;
        // Never resets an existing identity, which would revoke the trust of
        // every other device of the account.
        self.client
            .encryption()
            .bootstrap_cross_signing_if_needed(None)
            .await
            .map_err(|e| sdk("set up cross-signing", e))
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        let own_user = self.own_user()?;
        let encryption = self.client.encryption();
        // The server has the truth: another device may have set it up.
        let identity = encryption
            .request_user_identity(&own_user)
            .await
            .map_err(|e| sdk("query own identity", e))?;
        let status = encryption.cross_signing_status().await;
        let device = encryption
            .get_own_device()
            .await
            .map_err(|e| UsirError::internal(format!("read own device: {e}")))?;
        Ok(OwnCrossSigning {
            master_key: identity.as_ref().and_then(master_key),
            has_private_keys: status.is_some_and(|s| s.is_complete()),
            device_signed: device.is_some_and(|d| d.is_cross_signed_by_owner()),
        })
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.own_user()?;
        let identity = self.identity(&parse_user(user)?).await?;
        Ok(PeerCrossSigning {
            master_key: identity.as_ref().and_then(master_key),
            verified: identity.is_some_and(|i| i.is_verified()),
        })
    }
}

fn master_key(identity: &UserIdentity) -> Option<MasterKey> {
    identity
        .master_key()
        .get_first_key()
        .map(|key| MasterKey::new(key.to_base64()))
}

fn parse_room(room: &RoomId) -> Result<OwnedRoomId> {
    room.as_str()
        .try_into()
        .map_err(|_| UsirError::invalid_input("not a Matrix room ID"))
}

fn parse_user(user: &UserId) -> Result<OwnedUserId> {
    user.as_str()
        .try_into()
        .map_err(|_| UsirError::invalid_input("not a Matrix user ID"))
}
