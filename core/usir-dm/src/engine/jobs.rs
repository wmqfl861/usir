// SPDX-License-Identifier: AGPL-3.0-only

//! The steps of the engine that need the network. Each runs apart from the
//! engine's state, on copies of what it needs, and may be cut off anywhere:
//! doing it again is safe.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{Value, json};
use usir_types::error::codes::CANCELLED;
use usir_types::identity::{self, IdentityCheck, ROTATION_NOTICE, Unsealed, codes as identity_codes};
use usir_types::matrix::{
    DeviceInfo, DeviceTarget, GapPage, KeyRule, MatrixGateway, Member, Membership, RoomEvent, TimelineGap,
    ToDeviceReport, codes as matrix_codes,
};
use usir_types::signaling::{SignalBody, Signaling};
use usir_types::{
    CommunityRef, ConversationId, DeviceKey, ErrorKind, EventId, IdentityProvider, MasterKey, MessageId, PushRules,
    Result, RoomId, Timestamp, Uploads, UserId, UsirError,
};

use super::files::Key;
use super::gaps::PAGE;
use super::incoming::Waiting;
use super::lost::not_back_yet;
use super::messages::Phones;
use super::nudges::{Nudge, nudge_rule};
use super::peers::UPDATE_TIME;
use super::tasks::Run;
use super::{Registered, Reply, StartChat};
use crate::chat::{Registration, Standing, Watcher};
use crate::codes;
use crate::delivery::{MSG, Post};
use crate::events::{
    self, MARKER, PEER_RECORD, PEER_RECORD_CTX, POLICY, PeerRecord, PolicyMessage, RECALL, RECEIPT, REQUEST, Request,
};

/// A step that ended.
pub(super) enum Done {
    /// The room of a new chat was created, or not.
    Opened(StartChat, Outcome<RoomId>),
    /// A task ran.
    Task(Run, Outcome<Finding>),
    /// The server took a nudge, or not.
    Nudged(Nudge, Result<InRoom>),
    /// The file of a message came from the server, or not; which attempt this
    /// was.
    Downloaded(Key, u64, Result<()>),
    /// The account that the user chose as the peer of a chat was checked, or
    /// not.
    Chosen(ConversationId, UserId, Outcome<Finding>, Reply<()>),
}

/// How a step ended.
pub(super) struct Outcome<T> {
    /// What the step found when it checked the identity of the peer first;
    /// `None` for a step that does not, or when the check failed.
    pub check: Option<IdentityCheck>,
    pub result: Result<T>,
}

impl<T> Outcome<T> {
    /// Nobody wanted what it was for any more.
    pub fn stopped() -> Self {
        let error = UsirError::new(ErrorKind::Cancelled, CANCELLED, "it was stopped");
        Self {
            check: None,
            result: Err(error),
        }
    }
}

/// What a task found or did.
pub(super) enum Finding {
    /// `Task::SendRequest`: these devices got the request, and with it the
    /// settings of the version `policy`. None did when all have it, when the
    /// peer has no phone, or when its identity stands against it.
    Request {
        sent: BTreeSet<DeviceKey>,
        policy: Option<Timestamp>,
    },
    /// `Task::CheckRequest`: the identity of the sender vouches for the
    /// device that sent this request.
    Requester {
        request: Box<Waiting>,
        /// The sender in the community that the request names, when both
        /// accounts are in it.
        member: Option<Member>,
    },
    /// `Task::Accept`: this account is in the room.
    Joined(RoomId),
    /// `Task::Rejoin`, and `Task::Leave` before anything else.
    Room(InRoom),
    /// `Task::CheckPeer`.
    Peer,
    /// `Task::WriteRecord`: the server has the record of this registration,
    /// or one that this phone leaves there. The number is that of the record
    /// key.
    Record(Registration, String),
    /// `Task::ReadRecord`.
    OnServer(OnServer),
    /// `Task::FindRecordKey`: the number of the account's record key; `None`
    /// when it has none.
    RecordKey(Option<String>),
    /// `Task::LookInto`: the chat in the room, if it is one.
    Chat(Option<Box<FoundChat>>),
    /// `Task::Leave`: this account is out of the room.
    Left,
    /// `Task::FindPhones`.
    Phones(Phones),
    /// `Task::Upload`: the server has the files of the message, whose content
    /// this is with where they are.
    Uploaded(Value),
    /// `Task::Post`: the server has this message, as this event.
    Posted { message: MessageId, event: EventId },
    /// `Task::SendRecall`, and `Task::Leave` before the room is left: the
    /// server has the recall for the peer's phone, or there is none.
    Recalled,
    /// `Task::Redact`, and `Task::Leave` before the room is left: this copy
    /// is not on the server any more.
    Redacted(EventId),
    /// `Task::SendReceipt`: this receipt went.
    Receipt(Value),
    /// `Task::SendPolicy`: this version of the settings went to this device.
    Policy(DeviceKey, Timestamp),
    /// `Task::SendWatch`: this device has the watch.
    Watched(DeviceKey),
    /// `Task::SendOnline`: this watch is answered.
    Online(Watcher),
    /// `Task::SendRotation`: the peer has the notice of so many replacements
    /// of this account's key.
    Rotation(u32),
    /// `Task::Fetch`: the event as this phone can read it now.
    Message(Box<RoomEvent>),
    /// `Task::FillGap`: a part of what was missing.
    Page(GapPage),
    /// `Task::KeepNudgeRule`.
    NudgeRule,
    /// `Task::KeepIgnoreList`: the server has this list.
    IgnoreList(BTreeSet<UserId>),
}

/// How the server of this account has the room of a chat in which both are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InRoom {
    /// It knows how the account came there.
    Known,
    /// It has lost the room.
    Lost,
    /// It has the room again, and the account is in there.
    Back,
    /// It has not, and the peer's server does not let the account in.
    Out,
}

/// What the server has as the peer record of a chat.
pub(super) enum OnServer {
    /// Nothing that says who the peer is. This phone may write its own.
    Nothing,
    Record(Box<PeerRecord>),
    /// A record that another record key sealed. That one may be later than
    /// the key of this phone.
    OtherKey,
    /// A record of a later version of the app.
    Newer,
    /// A record that this phone has no record key for.
    Sealed,
}

/// A direct chat that this phone found on the server.
pub(super) struct FoundChat {
    /// The account that started it: this one, or the peer.
    pub creator: UserId,
    pub members: Vec<Member>,
    /// `None` when nothing on the server says for sure who the peer is.
    pub record: Option<PeerRecord>,
    /// There is one that this phone has no record key for.
    pub is_sealed: bool,
}

/// The gateways of the network steps.
#[derive(Clone)]
pub(super) struct Remote {
    pub matrix: Arc<dyn MatrixGateway>,
    pub identity: Arc<dyn IdentityProvider>,
    pub signaling: Arc<dyn Signaling>,
    pub push_rules: Arc<dyn PushRules>,
    pub uploads: Arc<dyn Uploads>,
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
    pub async fn open(self, peer: UserId, registered: Registered, overdue: bool) -> Outcome<RoomId> {
        self.checked(&peer, async |check| {
            may_go_on(Standing::of(check, registered.as_registration(), overdue), check)?;
            self.matrix.create_room(events::chat_room(&peer)).await
        })
        .await
    }

    /// Joins the room of the request of `peer`, unless its identity stands
    /// against it. If this account's server has lost the invitation, the
    /// peer's still has it.
    pub async fn accept(self, room: RoomId, peer: UserId, registered: Registered, overdue: bool) -> Outcome<Finding> {
        self.checked(&peer, async |check| {
            may_go_on(Standing::of(check, registered.as_registration(), overdue), check)?;
            let theirs: Vec<_> = peer.server_name().map(str::to_owned).into_iter().collect();
            self.matrix.join_via(&room, &theirs).await?;
            Ok(Finding::Joined(room.clone()))
        })
        .await
    }

    /// Finds out whether the server has lost `room`, in which `me`, this
    /// account, is.
    pub async fn look_for_room(self, room: RoomId, me: UserId) -> Outcome<Finding> {
        unchecked(async {
            let is_lost = self.has_lost(&room, &me).await?;
            Ok(Finding::Room(if is_lost { InRoom::Lost } else { InRoom::Known }))
        })
        .await
    }

    /// Whether the server has lost `room`: it does not know how `me`, this
    /// account, came there. An account that was removed since hears that it
    /// does. While this device cannot tell, `true`: it does no harm to come
    /// back into a room that is not lost.
    async fn has_lost(&self, room: &RoomId, me: &UserId) -> Result<bool> {
        let mut members = match self.matrix.state_events(room, "m.room.member").await {
            // No sync has brought it since this device logged in.
            Err(error) if error.kind == ErrorKind::NotFound => return Ok(true),
            members => members?.into_iter(),
        };
        // Right after the account came there no sync has brought this either.
        let Some(own) = members.find(|event| event.state_key.as_deref() == Some(me.as_str())) else {
            return Ok(true);
        };
        match self.matrix.event(room, &own.event_id).await {
            Err(error) if error.kind == ErrorKind::NotFound => Ok(true),
            found => found.map(|_| false),
        }
    }

    /// The same when the server refused something in `room`, as `result` says.
    /// Not without `me`.
    async fn has_lost_after(&self, result: &Result<()>, room: &RoomId, me: Option<UserId>) -> Result<bool> {
        match (result, me) {
            (Err(error), Some(me)) if is_refusal(error) => self.has_lost(room, &me).await,
            _ => Ok(false),
        }
    }

    /// Has this account come back into `room`, which its server has lost, by
    /// way of `server`, that of the peer. Fails with [`not_back_yet`] when that
    /// one does not answer.
    pub async fn rejoin(self, room: RoomId, server: String) -> Outcome<Finding> {
        unchecked(async {
            let Err(error) = self.matrix.join_via(&room, &[server]).await else {
                return Ok(Finding::Room(InRoom::Back));
            };
            if is_refusal(&error) || error.kind == ErrorKind::InvalidInput {
                return Ok(Finding::Room(InRoom::Out));
            }
            if error.kind != ErrorKind::Unavailable {
                return Err(error);
            }
            // It may as well be the account's own that does not.
            self.matrix.room_account_data(&room, PEER_RECORD).await?;
            Err(not_back_yet())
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
        let policy = request.policy.as_ref().map(|policy| policy.clock);
        let to = |sent: BTreeSet<DeviceKey>| Finding::Request { sent, policy };
        self.checked(&peer, async |check| {
            if Standing::of(check, identity::Registration::Key(&registered), false) != Standing::Proceed {
                return Ok(to(BTreeSet::new()));
            }
            let mut devices = self.devices_of(&peer, &registered).await?;
            devices.retain(|key, _| !have.contains(key));
            if devices.is_empty() {
                return Ok(to(BTreeSet::new()));
            }
            let targets: Vec<_> = devices.values().cloned().collect();
            let report = self
                .matrix
                .send_to_device(REQUEST, &targets, &registered, request.to_content())
                .await?;
            devices.retain(|_, target| !report.failed.contains(target));
            let sent: BTreeSet<_> = devices.into_keys().collect();
            if sent.is_empty() {
                return Err(untaken("no device of the peer took the request"));
            }
            Ok(to(sent))
        })
        .await
    }

    /// Checks that the identity of the sender of `waiting` vouches for the
    /// device that sent it, and then whether the sender and this account
    /// share the community that it names.
    pub async fn check_requester(self, waiting: Waiting, me: UserId) -> Outcome<Finding> {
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
            let member = match &waiting.request.source {
                Some(community) => match self.member_beside(&me, community, &sender).await {
                    // This account is not in it, for example.
                    Err(error) if !error.is_retryable() => None,
                    found => found?,
                },
                None => None,
            };
            Ok(Finding::Requester {
                request: Box::new(waiting.clone()),
                member,
            })
        })
        .await
    }

    /// `user` as a member of `community`, a space that an account of the named
    /// server created, when `me`, this account, is in it as well. Can also
    /// fail when this one is not. Nobody but the server of this account is
    /// asked, and it only when it left something out of the member list.
    async fn member_beside(&self, me: &UserId, community: &CommunityRef, user: &UserId) -> Result<Option<Member>> {
        let space = &community.space_id;
        let created = self.matrix.room_creation(space).await?.is_some_and(|creation| {
            let server = creation.creator.server_name();
            server == Some(&community.server_name) && creation.content["type"] == "m.space"
        });
        if !created {
            return Ok(None);
        }
        let mut members = self.matrix.complete_members(space).await?;
        members.retain(|member| member.membership == Membership::Join);
        if !members.iter().any(|member| member.user_id == *me) {
            return Ok(None);
        }
        Ok(members.into_iter().find(|member| member.user_id == *user))
    }

    /// Checks `peer` again.
    pub async fn check_peer(self, peer: UserId) -> Outcome<Finding> {
        self.checked(&peer, async |_| Ok(Finding::Peer)).await
    }

    /// Has the server keep `record`, the peer record of `registration`, but
    /// leaves a later one there. One that another record key sealed gives way
    /// only when `reseal` says so.
    pub async fn write_record(
        self,
        room: RoomId,
        registration: Registration,
        record: PeerRecord,
        reseal: bool,
    ) -> Outcome<Finding> {
        unchecked(async {
            let sealed = self.identity.seal(PEER_RECORD_CTX, &room, &record.to_value()).await?;
            let key = number_of_key(&sealed);
            let gives_way = match self.peer_record(&room).await? {
                OnServer::Nothing | OnServer::Sealed => true,
                OnServer::Record(theirs) => theirs.gives_way_to(&record),
                OnServer::OtherKey => reseal,
                OnServer::Newer => false,
            };
            if gives_way {
                self.matrix.set_room_account_data(&room, PEER_RECORD, sealed).await?;
            }
            Ok(Finding::Record(registration, key))
        })
        .await
    }

    /// Reads the peer record of the chat in `room`.
    pub async fn read_record(self, room: RoomId) -> Outcome<Finding> {
        unchecked(async {
            let on_server = self.peer_record(&room).await?;
            if let OnServer::Record(record) = &on_server {
                self.remember(record).await?;
            }
            Ok(Finding::OnServer(on_server))
        })
        .await
    }

    async fn peer_record(&self, room: &RoomId) -> Result<OnServer> {
        let Some(sealed) = self.matrix.room_account_data(room, PEER_RECORD).await? else {
            return Ok(OnServer::Nothing);
        };
        let unsealed = match self.identity.unseal(PEER_RECORD_CTX, room, &sealed).await {
            Err(error) if error.code == identity_codes::NO_RECORD_KEY => return Ok(OnServer::Sealed),
            unsealed => unsealed?,
        };
        Ok(match unsealed {
            Unsealed::Record(record) if PeerRecord::is_newer(&record) => OnServer::Newer,
            Unsealed::Record(record) => match PeerRecord::from_value(room, &record) {
                Some(record) => OnServer::Record(Box::new(record)),
                None => OnServer::Nothing,
            },
            Unsealed::Unreadable => OnServer::Nothing,
            Unsealed::OtherRecordKey => OnServer::OtherKey,
            Unsealed::NewerFormat => OnServer::Newer,
        })
    }

    /// Has the other modules go by what `record` says about a key identity.
    async fn remember(&self, record: &PeerRecord) -> Result<()> {
        let Some(recorded) = record.recorded_identity() else {
            return Ok(());
        };
        match self.identity.remember_peer_record(record.peer(), &recorded).await {
            // The peer is no key identity. Its master key counts all the same.
            Err(error) if error.kind == ErrorKind::InvalidInput => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// Finds out which record key this phone seals with.
    pub async fn find_record_key(self) -> Outcome<Finding> {
        unchecked(async {
            // What this seals goes nowhere.
            let room = RoomId::new("!");
            let nothing = json!({ "room_id": room });
            match self.identity.seal(PEER_RECORD_CTX, &room, &nothing).await {
                Err(error) if error.code == identity_codes::NO_RECORD_KEY => Ok(Finding::RecordKey(None)),
                sealed => Ok(Finding::RecordKey(Some(number_of_key(&sealed?)))),
            }
        })
        .await
    }

    /// Finds out whether `me`, this account, has a direct chat in `room`, and
    /// what the peer record says.
    pub async fn look_into(self, room: RoomId, me: UserId) -> Outcome<Finding> {
        unchecked(async { Ok(Finding::Chat(self.chat_in(&room, &me).await?.map(Box::new))) }).await
    }

    async fn chat_in(&self, room: &RoomId, me: &UserId) -> Result<Option<FoundChat>> {
        let rule = self.matrix.key_rule(room);
        if matches!(rule, Some(KeyRule::Community { .. } | KeyRule::Unencrypted)) {
            return Ok(None);
        }
        let members = match self.matrix.complete_members(room).await {
            // This account is not in it, or not any more.
            Err(error) if matches!(error.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => return Ok(None),
            members => members?,
        };
        let creation = match self.matrix.room_creation(room).await {
            // The server made something up about the room.
            Err(error) if error.code == matrix_codes::ROOM_CREATION_UNPROVEN => return Ok(None),
            creation => creation?.ok_or_else(|| UsirError::not_found("who created the room is not here yet"))?,
        };
        if events::is_of_community(&creation.content) {
            return Ok(None);
        }
        let creator = creation.creator;
        let on_server = self.peer_record(room).await?;
        let is_sealed = matches!(on_server, OnServer::Sealed);
        let record = match on_server {
            // Whoever started the chat is in it.
            OnServer::Record(record) if record.peer() != me && [me, record.peer()].contains(&&creator) => Some(*record),
            _ => None,
        };
        match &record {
            Some(record) => self.remember(record).await?,
            None if self.matrix.state(room, MARKER, "").await?.is_none() => return Ok(None),
            None => {}
        }
        Ok(Some(FoundChat {
            creator,
            members,
            record,
            is_sealed,
        }))
    }

    /// Has the peer hear that `me`, this account, leaves `room`: if its server
    /// has lost the room, it comes back by way of `server` first. Once is
    /// enough, as the peer may have left as well, but not without a network,
    /// nor while the account is suspended: its server lets it in nowhere.
    pub async fn come_back_to_leave(self, room: RoomId, me: UserId, server: String) -> Outcome<Finding> {
        unchecked(async {
            if !self.has_lost(&room, &me).await? {
                return Ok(Finding::Room(InRoom::Known));
            }
            match self.matrix.join_via(&room, &[server]).await {
                Err(error) if error.kind == ErrorKind::Network || error.is_suspended() => Err(error),
                Err(_) => Ok(Finding::Room(InRoom::Out)),
                Ok(()) => Ok(Finding::Room(InRoom::Back)),
            }
        })
        .await
    }

    /// Leaves `room`, after taking back the invitation of `invited`.
    pub async fn leave(self, room: RoomId, invited: Option<UserId>) -> Outcome<Finding> {
        unchecked(async {
            if let Some(invited) = invited {
                match settled(self.matrix.kick(&room, &invited, None).await) {
                    // A server that has lost the room only sees that the
                    // account is none of its own.
                    Err(error) if error.kind == ErrorKind::InvalidInput => {}
                    result => result?,
                }
            }
            settled(self.matrix.leave(&room).await)?;
            Ok(Finding::Left)
        })
        .await
    }

    /// The devices of `peer` that its registered identity vouches for.
    pub async fn find_phones(self, peer: UserId, registered: MasterKey) -> Outcome<Finding> {
        unchecked(async {
            let devices = self.devices_of(&peer, &registered).await?;
            Ok(Finding::Phones(Phones {
                identity: registered,
                devices,
            }))
        })
        .await
    }

    /// Has the files of a message on the server.
    pub async fn upload(self, chat: ConversationId, message: MessageId) -> Outcome<Finding> {
        unchecked(async { Ok(Finding::Uploaded(self.uploads.upload(&chat, &message).await?)) }).await
    }

    /// Gives a message to the server. The gateway encrypts it for the
    /// registered peer alone.
    pub async fn post(self, room: RoomId, post: Post) -> Outcome<Finding> {
        unchecked(async {
            let event = self.matrix.send_message(&room, MSG, post.content).await?;
            let message = post.id;
            Ok(Finding::Posted { message, event })
        })
        .await
    }

    /// Tells `phone` that the user took a message back.
    pub async fn send_recall(self, phone: DeviceTarget, registered: MasterKey, recall: Value) -> Outcome<Finding> {
        unchecked(async {
            self.tell(&phone, &registered, RECALL, recall).await?;
            Ok(Finding::Recalled)
        })
        .await
    }

    /// The same for a chat that is gone: tells every phone of the peer.
    pub async fn send_last_recall(self, peer: UserId, registered: MasterKey, recall: Value) -> Outcome<Finding> {
        unchecked(async {
            let phones: Vec<_> = self.devices_of(&peer, &registered).await?.into_values().collect();
            if !phones.is_empty() {
                self.matrix.send_to_device(RECALL, &phones, &registered, recall).await?;
            }
            Ok(Finding::Recalled)
        })
        .await
    }

    /// Deletes `event`, a copy of a message that the user took back, from the
    /// server. `me` is this account if it has a way back into `room`: when
    /// its server has lost that, the peer's still has the copy.
    pub async fn redact(self, room: RoomId, event: EventId, me: Option<UserId>) -> Outcome<Finding> {
        unchecked(async {
            let deleted = self.matrix.redact(&room, &event).await;
            if self.has_lost_after(&deleted, &room, me).await? {
                return deleted.map(|()| Finding::Redacted(event));
            }
            settled(deleted)?;
            Ok(Finding::Redacted(event))
        })
        .await
    }

    pub async fn send_receipt(self, phone: DeviceTarget, registered: MasterKey, receipt: Value) -> Outcome<Finding> {
        unchecked(async {
            self.tell(&phone, &registered, RECEIPT, receipt.clone()).await?;
            Ok(Finding::Receipt(receipt))
        })
        .await
    }

    pub async fn send_policy(
        self,
        (key, phone): (DeviceKey, DeviceTarget),
        registered: MasterKey,
        message: PolicyMessage,
    ) -> Outcome<Finding> {
        unchecked(async {
            self.tell(&phone, &registered, POLICY, message.to_content()).await?;
            Ok(Finding::Policy(key, message.policy.clock))
        })
        .await
    }

    pub async fn send_watch(
        self,
        (key, phone): (DeviceKey, DeviceTarget),
        registered: MasterKey,
        room: RoomId,
    ) -> Outcome<Finding> {
        unchecked(async {
            self.signal(&phone, &registered, &room, SignalBody::Watch).await?;
            Ok(Finding::Watched(key))
        })
        .await
    }

    /// Answers `watcher`, which is `phone`.
    pub async fn send_online(
        self,
        watcher: Watcher,
        phone: DeviceTarget,
        registered: MasterKey,
        room: RoomId,
    ) -> Outcome<Finding> {
        unchecked(async {
            self.signal(&phone, &registered, &room, SignalBody::Online).await?;
            Ok(Finding::Online(watcher))
        })
        .await
    }

    /// Tells the phones of `peer` that this account has replaced its key. One
    /// that has it is enough: while the peer moves to another phone, the one
    /// before may not take anything any more.
    pub async fn send_rotation(self, peer: UserId, registered: MasterKey) -> Outcome<Finding> {
        unchecked(async {
            let notice = self.identity.rotation_notice().await?;
            // While the key is replaced once more there is none.
            let notice = notice.ok_or_else(|| UsirError::not_found("there is no notice now"))?;
            let mut phones: Vec<_> = self.devices_of(&peer, &registered).await?.into_values().collect();
            if !phones.is_empty() {
                let sent = self
                    .matrix
                    .send_to_device(ROTATION_NOTICE, &phones, &registered, notice.content);
                let report = sent.await?;
                phones.retain(|phone| !report.failed.contains(phone));
            }
            if phones.is_empty() {
                return Err(untaken("no phone of the peer took the notice"));
            }
            Ok(Finding::Rotation(notice.rotations))
        })
        .await
    }

    /// Gets the latest part of what a sync left out of a chat.
    pub async fn fill_gap(self, room: RoomId, gap: TimelineGap) -> Outcome<Finding> {
        unchecked(async { Ok(Finding::Page(self.matrix.fill_gap(&room, &gap, PAGE).await?)) }).await
    }

    /// Gets a message of the peer from the server again.
    pub async fn fetch(self, room: RoomId, event: EventId) -> Outcome<Finding> {
        unchecked(async { Ok(Finding::Message(Box::new(self.matrix.event(&room, &event).await?))) }).await
    }

    /// Asks the peer in `room` to come online. Says whether the server has
    /// lost the room, with `me` as for [`Self::redact`].
    pub async fn nudge(self, room: RoomId, me: Option<UserId>) -> Result<InRoom> {
        let nudged = self.matrix.nudge(&room).await;
        if self.has_lost_after(&nudged, &room, me).await? {
            return Ok(InRoom::Lost);
        }
        nudged.map(|()| InRoom::Known)
    }

    /// Has the server's push rule for nudges be there, or be gone.
    pub async fn keep_nudge_rule(self, wanted: bool) -> Outcome<Finding> {
        unchecked(async {
            let rule = nudge_rule();
            if !wanted {
                self.push_rules.remove_push_rule(rule.kind, &rule.id).await?;
            } else if self.push_rules.push_rule(rule.kind, &rule.id).await?.as_ref() != Some(&rule) {
                self.push_rules.set_push_rule(&rule).await?;
            }
            Ok(Finding::NudgeRule)
        })
        .await
    }

    /// Gives the server the account's ignore list.
    pub async fn keep_ignore_list(self, list: BTreeSet<UserId>) -> Outcome<Finding> {
        unchecked(async {
            self.matrix.set_ignore_list(&list).await?;
            Ok(Finding::IgnoreList(list))
        })
        .await
    }

    /// Sends `phone`, a device of the registered peer, an encrypted
    /// message.
    async fn tell(&self, phone: &DeviceTarget, registered: &MasterKey, event_type: &str, content: Value) -> Result<()> {
        let phones = std::slice::from_ref(phone);
        let sent = self.matrix.send_to_device(event_type, phones, registered, content);
        arrived(&sent.await?)
    }

    /// The same for a signal about the chat in `room`.
    async fn signal(
        &self,
        phone: &DeviceTarget,
        registered: &MasterKey,
        room: &RoomId,
        body: SignalBody,
    ) -> Result<()> {
        let phones = std::slice::from_ref(phone);
        arrived(&self.signaling.send(phones, registered, room, body).await?.report)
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

/// The number of the record key that sealed `sealed`.
fn number_of_key(sealed: &Value) -> String {
    sealed["kid"].as_str().unwrap_or_default().to_owned()
}

/// Fails when a message went to no device.
fn arrived(report: &ToDeviceReport) -> Result<()> {
    if report.failed.is_empty() {
        return Ok(());
    }
    Err(untaken("the peer has another phone now"))
}

/// The peer has no phone that takes something.
fn untaken(message: &str) -> UsirError {
    UsirError::new(ErrorKind::NotFound, codes::PEER_UNAVAILABLE, message)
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
    in_good_standing(standing)
}

/// Fails unless a peer whose identity has this standing can get something.
pub(super) fn in_good_standing(standing: Standing) -> Result<()> {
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

pub(super) fn unavailable() -> UsirError {
    untaken("the account does not exist or has no encryption identity")
}

/// Whether the server may have a message all the same that did not go to it
/// for `error`: unless the gateway refused it, or found no connection, before
/// anything left the phone.
pub(super) fn may_have_arrived(error: &UsirError) -> bool {
    let on_this_phone = [
        matrix_codes::NOT_SENT,
        matrix_codes::KEY_RULE_MISSING,
        matrix_codes::ROOM_NOT_ENCRYPTED,
        matrix_codes::PEER_KEY_CHANGED,
        matrix_codes::OTHER_SERVER_UNREACHABLE,
        matrix_codes::KEY_ROTATION_UNDER_WAY,
    ];
    error.kind != ErrorKind::InvalidInput && !on_this_phone.contains(&error.code.as_str())
}

/// Whether the server refused something because of the room that it is about.
/// Not while the account is suspended: that says nothing about the room.
pub(super) fn is_refusal(error: &UsirError) -> bool {
    matches!(error.kind, ErrorKind::Forbidden | ErrorKind::NotFound) && !error.is_suspended()
}

/// A refusal means there is nothing left to do: this account, or the one it
/// invited, is not in the room any more, or the server has let go of the
/// message. What the server refuses while the account is suspended is still to
/// be done.
fn settled(result: Result<()>) -> Result<()> {
    match result {
        Err(error) if is_refusal(&error) => Ok(()),
        other => other,
    }
}
