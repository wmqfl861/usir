// SPDX-License-Identifier: AGPL-3.0-only

//! The steps of the engine that need the network. Each runs apart from the
//! engine's state, on copies of what it needs, and may be cut off anywhere:
//! doing it again is safe.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value;
use usir_types::identity::IdentityCheck;
use usir_types::matrix::{DeviceInfo, DeviceTarget, MatrixGateway};
use usir_types::{DeviceKey, ErrorKind, IdentityProvider, MasterKey, Result, RoomId, UserId, UsirError};

use super::StartChat;
use super::incoming::Waiting;
use super::peers::UPDATE_TIME;
use super::tasks::Run;
use crate::chat::{Registration, Standing};
use crate::codes;
use crate::events::{self, PEER_RECORD, PEER_RECORD_CTX, REQUEST, Request};

/// A step that ended.
pub(super) enum Done {
    /// The room of a new chat was created, or not.
    Opened(StartChat, Outcome<RoomId>),
    /// A task ran.
    Task(Run, Outcome<Finding>),
}

/// How a step ended.
pub(super) struct Outcome<T> {
    /// What the step found when it checked the identity of the peer first;
    /// `None` for a step that does not, or when the check failed.
    pub check: Option<IdentityCheck>,
    pub result: Result<T>,
}

/// What a task found or did.
pub(super) enum Finding {
    /// `Task::SendRequest`: these devices got the request; none when all
    /// have it, when the peer has no phone, or when its identity stands
    /// against it.
    Request(BTreeSet<DeviceKey>),
    /// `Task::CheckRequest`: the identity of the sender vouches for the
    /// device that sent this request.
    Requester(Box<Waiting>),
    /// `Task::Accept`: this account is in the room.
    Joined(RoomId),
    /// `Task::CheckPeer`.
    Peer,
    /// `Task::WriteRecord`: the record of this registration is written. The
    /// number is `Core::record_keys` from before it was sealed.
    Record(Registration, u64),
    /// `Task::Leave`: this account is out of the room.
    Left,
}

/// The gateways of the network steps.
#[derive(Clone)]
pub(super) struct Remote {
    pub matrix: Arc<dyn MatrixGateway>,
    pub identity: Arc<dyn IdentityProvider>,
}

impl Remote {
    /// Checks `peer` and does `step` with what the check found.
    async fn checked<T>(&self, peer: &UserId, step: impl AsyncFnOnce(&IdentityCheck) -> Result<T>) -> Outcome<T> {
        match self.identity.check_contact(peer).await {
            Ok(check) => Outcome {
                result: step(&check).await,
                check: Some(check),
            },
            Err(error) => {
                let unknown = error.kind == ErrorKind::NotFound;
                Outcome {
                    check: None,
                    result: Err(if unknown { unavailable() } else { error }),
                }
            }
        }
    }

    /// Creates the room of a new chat with `peer`, unless its identity
    /// stands against it.
    pub async fn open(self, peer: UserId, registered: Option<MasterKey>, overdue: bool) -> Outcome<RoomId> {
        self.checked(&peer, async |check| {
            may_go_on(Standing::of(check, registered.as_ref(), overdue), check)?;
            self.matrix.create_room(events::chat_room(&peer)).await
        })
        .await
    }

    /// Joins the room of the request of `peer`, unless its identity stands
    /// against it.
    pub async fn accept(self, room: RoomId, peer: UserId, registered: MasterKey, overdue: bool) -> Outcome<Finding> {
        self.checked(&peer, async |check| {
            may_go_on(Standing::of(check, Some(&registered), overdue), check)?;
            self.matrix.join(&room).await?;
            Ok(Finding::Joined(room.clone()))
        })
        .await
    }

    /// Sends `request` to the devices of `peer` that are not in `have`.
    ///
    /// Checking the peer first also makes this phone ask the server for the
    /// peer's devices: it shares no room with the peer yet, so no sync tells
    /// it when the peer changes phones.
    pub async fn send_request(
        self,
        request: Request,
        peer: UserId,
        registered: MasterKey,
        have: BTreeSet<DeviceKey>,
    ) -> Outcome<Finding> {
        self.checked(&peer, async |check| {
            if Standing::of(check, Some(&registered), false) != Standing::Proceed {
                return Ok(Finding::Request(BTreeSet::new()));
            }
            let mut devices = self.devices_of(&peer, &registered).await?;
            devices.retain(|key, _| !have.contains(key));
            if devices.is_empty() {
                return Ok(Finding::Request(BTreeSet::new()));
            }
            let targets: Vec<_> = devices.values().cloned().collect();
            let report = self
                .matrix
                .send_to_device(REQUEST, &targets, &registered, request.to_content())
                .await?;
            devices.retain(|_, target| !report.failed.contains(target));
            let sent: BTreeSet<_> = devices.into_keys().collect();
            if sent.is_empty() {
                return Err(UsirError::new(
                    ErrorKind::NotFound,
                    codes::PEER_UNAVAILABLE,
                    "no device of the peer took the request",
                ));
            }
            Ok(Finding::Request(sent))
        })
        .await
    }

    /// Checks that the identity of the sender of `waiting` vouches for the
    /// device that sent it.
    pub async fn check_requester(self, waiting: Waiting) -> Outcome<Finding> {
        let sender = waiting.sender.clone();
        self.checked(&sender, async |check| {
            let vouched_for = match &check.master_key {
                // The device may be gone by now.
                Some(master_key) if waiting.signed_by.as_ref() == Some(master_key) => true,
                Some(master_key) => {
                    let devices = self.devices_of(&sender, master_key).await?;
                    devices.contains_key(&waiting.device)
                }
                None => false,
            };
            if !vouched_for {
                return Err(UsirError::new(
                    ErrorKind::Forbidden,
                    codes::PEER_UNAVAILABLE,
                    "the identity of the sender does not vouch for the device",
                ));
            }
            Ok(Finding::Requester(Box::new(waiting.clone())))
        })
        .await
    }

    /// Checks `peer` again.
    pub async fn check_peer(self, peer: UserId) -> Outcome<Finding> {
        self.checked(&peer, async |_| Ok(Finding::Peer)).await
    }

    /// Writes `record`, the peer record of `registration`, to the server.
    pub async fn write_record(
        self,
        room: RoomId,
        registration: Registration,
        record: Value,
        record_keys: u64,
    ) -> Outcome<Finding> {
        unchecked(async {
            let sealed = self.identity.seal(PEER_RECORD_CTX, &room, &record).await?;
            self.matrix.set_room_account_data(&room, PEER_RECORD, sealed).await?;
            Ok(Finding::Record(registration, record_keys))
        })
        .await
    }

    /// Leaves `room`, after taking back the invitation of `invited`.
    pub async fn leave(self, room: RoomId, invited: Option<UserId>) -> Outcome<Finding> {
        unchecked(async {
            if let Some(invited) = invited {
                settled(self.matrix.kick(&room, &invited, None).await)?;
            }
            settled(self.matrix.leave(&room).await)?;
            Ok(Finding::Left)
        })
        .await
    }

    /// The devices of `user` that the identity with `master_key` vouches
    /// for. The server may have replaced that identity since it was checked.
    async fn devices_of(&self, user: &UserId, master_key: &MasterKey) -> Result<BTreeMap<DeviceKey, DeviceTarget>> {
        let devices = self.matrix.devices(user).await?;
        let signed = |device: &DeviceInfo| device.signed_by.as_ref() == Some(master_key);
        Ok(devices
            .into_iter()
            .filter(signed)
            .filter_map(|device| {
                let target = DeviceTarget {
                    user_id: device.user_id,
                    device_id: device.device_id,
                };
                Some((device.key?, target))
            })
            .collect())
    }
}

/// A step that needs no check of the peer.
async fn unchecked<T>(step: impl Future<Output = Result<T>>) -> Outcome<T> {
    Outcome {
        check: None,
        result: step.await,
    }
}

/// Fails unless a chat with the account that `check` is about can go on.
fn may_go_on(standing: Standing, check: &IdentityCheck) -> Result<()> {
    if check.master_key.is_none() {
        return Err(unavailable());
    }
    match standing {
        Standing::Proceed => Ok(()),
        Standing::Ask => Err(UsirError::new(
            ErrorKind::Conflict,
            codes::IDENTITY_UNCONFIRMED,
            "the peer's identity changed and the user has not confirmed it",
        )),
        Standing::Updating => Err(UsirError::new(
            ErrorKind::Unavailable,
            codes::IDENTITY_UPDATING,
            "the peer's declaration does not name its new master key yet",
        )
        .with_retry_after_ms(UPDATE_TIME.as_millis() as u64)),
        Standing::Refuse => Err(UsirError::new(
            ErrorKind::Forbidden,
            codes::IDENTITY_REFUSED,
            "the peer's identity fails its check",
        )),
    }
}

fn unavailable() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::PEER_UNAVAILABLE,
        "the account does not exist or has no encryption identity",
    )
}

/// A refusal means there is nothing left to do: this account, or the one it
/// invited, is not in the room any more.
fn settled(result: Result<()>) -> Result<()> {
    match result {
        Err(error) if matches!(error.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => Ok(()),
        other => other,
    }
}
