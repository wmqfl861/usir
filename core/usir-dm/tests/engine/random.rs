// SPDX-License-Identifier: AGPL-3.0-only

//! Property tests: three phones start, answer, end and block chats, write to
//! each other and take back what they wrote, ask each other to come online,
//! change their delivery settings and make exceptions from them in any order
//! while calls fail before or after the server did what they asked, or hang,
//! phones lose the network or
//! change it, disks are full, messages come before their keys or are gone
//! before they come, some phones do not reach each other but through relays
//! or not at all, or have no relay, users put the app away, replace the key of
//! their account or move to new phones, the server's operator suspends
//! accounts, servers lose rooms, as when they go back to a backup, and apps end
//! in the middle of whatever they do. Some messages have files; [`files`] says
//! what holds of those.
//!
//! Along the way:
//!
//! - no chat is active that the invited user did not accept, and no request
//!   of a blocked account shows;
//! - a request names a community only if both accounts are in it. One that
//!   says so does not show while the user wants no such requests, and nothing
//!   but such a request of a member is declined before the user saw it;
//! - no message goes to the server that either side keeps off it, as far as
//!   the app shows, but one that its writer made an exception for while only
//!   its own side does;
//! - no phone says that it is online to an account whose chat its user did
//!   not accept or that it blocked, nor what its address is in a chat where
//!   its user hides that; no channel goes past the relays then, and an app
//!   that is not open has none;
//! - a nudge goes only to the peer of an active chat whom the user did not
//!   block and whose identity it has no doubt about;
//! - that an account has replaced its key its phone tells nobody but those who
//!   the user asked or accepted and did not block, and whose identity it has
//!   no doubt about;
//! - a phone that knows that its account is suspended sends nothing that the
//!   user says, and has no channels;
//! - a phone shows only what one of the two wrote, keeps everything its user
//!   wrote, says that a message was delivered only when the peer's phone
//!   keeps it, and says of all others how far they are, right after every
//!   change;
//! - what its writer took back is nowhere on that phone any more, nor on the
//!   peer's once it says so, and does not go out again. It goes away without
//!   a trace only if nobody else ever had it, and nobody but its writer can
//!   take a message back.
//!
//! Once everything works again:
//!
//! - what still waits on a phone does so because of what the two sides chose,
//!   as the app says;
//! - every message arrives while both apps are open, whatever may not go
//!   through the server;
//! - every call has ended;
//! - everybody whom the user still wants to hear from was told of the last
//!   time that the account replaced its key, or was asked after it, and nobody
//!   is told again;
//! - the server wakes a phone for nudges if its user wants them;
//! - both phones agree on every chat, and with the server on who is in its
//!   room; a request that shows on one side only is one that its receiver
//!   blocked, or that a server has lost: then nobody can accept or withdraw
//!   it;
//! - a chat goes on whose room one of the two servers has lost, and the account
//!   is back in there;
//! - both know the settings of the other, and have the same messages in the
//!   same order, all of them delivered, or taken back on both sides, even if
//!   the writer deleted the chat right after;
//! - the server has no copy of what was taken back that the phone of its
//!   writer could know of;
//! - nothing is left to be done: no room to leave, no half of a request
//!   whose other half is there, no message to fetch, and every chat has its
//!   key rule and its peer record.
//!
//! In the second property the server also puts its own identities and
//! devices in the place of the genuine ones, writes with them, and deletes
//! messages. Nothing that a phone sends can be read by an identity other than
//! the one of the first chat with the account and those that the user
//! confirmed since, and no phone shows what another one wrote or believes it
//! that a message was taken back.

mod files;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use proptest::prelude::*;
use proptest::sample::Index;
use proptest::strategy::Union;
use serde_json::{Value, json};
use usir_dm::delivery::{DeliveryConfig, MSG, OutgoingState, OutgoingStatus};
use usir_dm::engine::{
    ACCEPT_NUDGES, COMMUNITY_REQUESTS, ChatAlert, ChatState, HIDE_IP, NEVER_SERVER, OpenChat, Progress, StartChat,
    WaitsFor,
};
use usir_dm::events::{Note, POLICY, RECALL, RECEIPT, REQUEST};
use usir_dm::view::ChatView;
use usir_dm::{Engine, codes};
use usir_p2p::MatrixSignaling;
use usir_testkit::matrix::{FakeMatrixClient, TIMELINE_LIMIT};
use usir_testkit::transport::{FakeP2pConfig, FakeRoute};
use usir_types::archive::{ArchiveRow, ImportSource, MessageRecord, TimelineNote};
use usir_types::identity::IdentityProvider;
use usir_types::matrix::{EventEncryption, KeyRule, MatrixGateway, Membership, RoomEvent, SyncItem};
use usir_types::signaling::{SignalBody, SignalingConfig};
use usir_types::{
    Archive, Clock, CommunityRef, ConnectionKind, ConversationId, CryptoGateway, ErrorKind, EventId, MasterKey,
    MessageId, Result, RoomId, Signaling, Timestamp, UserId, UsirError,
};

use self::files::{FileOp, Known};
use crate::backup::{room_keys, take_room_keys};
use crate::communities::Service;
use crate::network::{Call, Disk, Fault, Gate, Notice};
use crate::world::{
    Begun, FollowingMessages, Lets, Phone, World, body_of, peer_of, raw_offer, room_of, start_with, status_of,
    through_server, written,
};

/// Bob's account is on another server than those of the other two.
const PEOPLE: [&str; 3] = ["alice", "bob:hs2.usir.test", "carol"];
/// How many of them, from the first on, are in the community.
const MEMBERS: usize = 2;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Something that happens. A phone is its place in [`PEOPLE`], a chat one of
/// those that the phone shows.
#[derive(Clone, Debug)]
enum Op {
    /// Start a chat, maybe through the community.
    Start(usize, usize, bool),
    /// Accept, with "hide IP" for the chat or without.
    Accept(usize, Index, bool),
    Decline(usize, Index),
    Delete(usize, Index),
    /// The user opens a chat and leaves the one that was open.
    Open(usize, Index),
    Leave(usize),
    Send(usize, Index),
    /// So many messages that a sync does not bring all of them.
    SendMany(usize, Index, usize),
    /// The user takes back one of the messages they wrote, the last one or
    /// any.
    Recall(usize, Index, Option<Index>),
    MarkRead(usize, Index),
    Nudge(usize, Index),
    /// The user says whether a message that has not arrived may go through
    /// the server.
    Allow(usize, Index, Index, bool),
    SendNow(usize, Index, Index),
    SetNeverServer(usize, Index, Option<bool>),
    SetHideIp(usize, Index, Option<bool>),
    /// The same for the chats without a choice of their own.
    SetDefault(usize, bool),
    HideIp(usize, bool),
    /// Whether the user wants requests through communities.
    FromCommunities(usize, bool),
    /// Whether the user wants to be asked to come online.
    AcceptNudges(usize, bool),
    Block(usize, usize),
    Unblock(usize, usize),
    /// The user replaces the key of the account.
    ReplaceKey(usize),
    Sync(usize),
    SyncAll,
    Pass(Duration),
    /// The user sets the clock of the phone to so many minutes ahead of the
    /// right time, or behind it.
    SetClock(usize, i64),
    Restart(usize),
    SetOnline(usize, bool),
    ChangeNetwork(usize),
    /// The user brings the app to the front, or puts it away.
    ShowApp(usize, bool),
    /// Which paths there are between two phones from now on.
    Route(usize, usize, FakeRoute),
    /// Whether the server of a phone has a relay from now on.
    Relay(usize, bool),
    /// The operator of the server suspends an account, or lifts that, and the
    /// app hears of it or does not.
    Suspend(usize, bool, bool),
    /// How long a direct path takes from now on until it is there, and each
    /// frame on the channels that come.
    Slow(Duration, Duration),
    /// Whether nothing arrives of what a phone sends on the channels that it
    /// has now, while nobody notices: the network is bad, or its address new.
    Stall(usize, bool),
    /// The user writes in a chat while both have the app open, and maybe a
    /// channel: nothing arrives there of what the phone sends, or the one of
    /// the peer, for so long.
    Falter(usize, Index, bool, Duration),
    SetFull(usize, bool),
    /// The next such call goes wrong.
    Break(usize, Call, Failure),
    /// What hangs goes on.
    Release,
    /// From now on messages come before their keys, or the keys are there.
    HoldKeys(usize, bool),
    /// From now on the server deletes messages before the phone gets them,
    /// or it does so no longer.
    Expire(usize, bool),
    /// It does not give what earlier syncs left out any more.
    RefuseGaps,
    /// The server of a phone loses the room of a chat, as when it goes back to
    /// a backup from before that began.
    LoseRoom(usize, Index),
    BackUp(usize),
    /// The user moves to a new phone.
    NewPhone(usize, Move),
    /// The user enters the recovery key on a phone where it was missing.
    Unlock(usize),
    /// The phone takes in its own last backup, under the same condition.
    Import(usize, Option<Index>),
    /// The phone gets the room keys that are in the key backup of its account.
    Keys(usize),
    /// The server shows its own identity and device for the account.
    Swap(usize),
    /// It writes with them in the chats of the account.
    Forge(usize),
    /// The user confirms the identity that the phone last found.
    Confirm(usize, usize),
    Files(FileOp),
}

/// What a new phone gets. A backup is the last one, if that has the same chats.
#[derive(Clone, Copy, Debug)]
enum Move {
    /// The whole archive.
    Archive,
    /// The app takes in the rows of a backup.
    Backup(Import),
    /// Only what the server has. It may take a while until the account's
    /// record key comes.
    Server { locked: bool },
}

/// How a phone takes in a backup.
#[derive(Clone, Copy, Debug)]
struct Import {
    from: ImportSource,
    /// The phone synced before that.
    synced: bool,
    /// The account's record key had not come to it by then.
    locked: bool,
    /// The first go ends after so many of the rows, and the app opens.
    ended: Option<Index>,
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Down,
    AnswerLost,
    Held,
    AnswerHeld,
}

fn failure() -> impl Strategy<Value = Failure> {
    prop::sample::select(vec![
        Failure::Down,
        Failure::AnswerLost,
        Failure::Held,
        Failure::AnswerHeld,
    ])
}

/// A phone. Most happens between the first two, so that it happens to the
/// same chats.
fn phone() -> impl Strategy<Value = usize> {
    prop_oneof![4 => Just(0), 4 => Just(1), 1 => Just(2)]
}

/// A phone and the account of another one.
fn pair() -> impl Strategy<Value = (usize, usize)> {
    (phone(), phone()).prop_map(|(a, b)| if a == b { (a, (a + 1) % PEOPLE.len()) } else { (a, b) })
}

fn op(swaps: bool) -> impl Strategy<Value = Op> {
    let call = prop::sample::select(vec![
        Call::CheckContact,
        Call::CompleteMembers,
        Call::ConfirmFile,
        Call::CreateRoom,
        Call::DeclareFile,
        Call::Devices,
        Call::Event,
        Call::FillGap,
        Call::Join,
        Call::Kick,
        Call::Leave,
        Call::Nudge,
        Call::ReadPushRule,
        Call::ReadRecord,
        Call::Redact,
        Call::ReleaseFile,
        Call::RemovePushRule,
        Call::SendMessage,
        Call::SendToDevice,
        Call::UploadFile,
        Call::WriteIgnoreList,
        Call::WritePushRule,
        Call::WriteRecord,
    ]);
    let route = prop::sample::select(vec![FakeRoute::Open, FakeRoute::RelayOnly, FakeRoute::Blocked]);
    let chat = || (phone(), any::<Index>());
    let mut ops: Vec<(u32, BoxedStrategy<Op>)> = vec![
        (
            8,
            (pair(), prop::bool::weighted(0.4))
                .prop_map(|((i, j), through)| Op::Start(i, j, through))
                .boxed(),
        ),
        (
            8,
            (chat(), prop::bool::weighted(0.2))
                .prop_map(|((i, chat), hides)| Op::Accept(i, chat, hides))
                .boxed(),
        ),
        (2, chat().prop_map(|(i, chat)| Op::Decline(i, chat)).boxed()),
        (4, chat().prop_map(|(i, chat)| Op::Delete(i, chat)).boxed()),
        (6, chat().prop_map(|(i, chat)| Op::Open(i, chat)).boxed()),
        (2, phone().prop_map(Op::Leave).boxed()),
        (12, chat().prop_map(|(i, chat)| Op::Send(i, chat)).boxed()),
        (
            2,
            (chat(), TIMELINE_LIMIT..2 * TIMELINE_LIMIT)
                .prop_map(|((i, chat), many)| Op::SendMany(i, chat, many))
                .boxed(),
        ),
        (
            8,
            (chat(), prop::option::of(any::<Index>()))
                .prop_map(|((i, chat), message)| Op::Recall(i, chat, message))
                .boxed(),
        ),
        (1, Just(Op::RefuseGaps).boxed()),
        (3, chat().prop_map(|(i, chat)| Op::LoseRoom(i, chat)).boxed()),
        (2, chat().prop_map(|(i, chat)| Op::MarkRead(i, chat)).boxed()),
        (3, chat().prop_map(|(i, chat)| Op::Nudge(i, chat)).boxed()),
        (
            1,
            (phone(), any::<bool>())
                .prop_map(|(i, on)| Op::AcceptNudges(i, on))
                .boxed(),
        ),
        (
            4,
            (chat(), any::<Index>(), prop::bool::weighted(0.7))
                .prop_map(|((i, chat), message, allow)| Op::Allow(i, chat, message, allow))
                .boxed(),
        ),
        (
            1,
            (chat(), any::<Index>())
                .prop_map(|((i, chat), message)| Op::SendNow(i, chat, message))
                .boxed(),
        ),
        (
            3,
            (chat(), prop::option::of(any::<bool>()))
                .prop_map(|((i, chat), choice)| Op::SetNeverServer(i, chat, choice))
                .boxed(),
        ),
        (
            2,
            (chat(), prop::option::of(any::<bool>()))
                .prop_map(|((i, chat), choice)| Op::SetHideIp(i, chat, choice))
                .boxed(),
        ),
        (
            1,
            (phone(), prop::bool::weighted(0.3))
                .prop_map(|(i, on)| Op::SetDefault(i, on))
                .boxed(),
        ),
        (
            1,
            (phone(), any::<bool>()).prop_map(|(i, on)| Op::HideIp(i, on)).boxed(),
        ),
        (
            3,
            (phone(), prop::bool::weighted(0.4))
                .prop_map(|(i, on)| Op::FromCommunities(i, on))
                .boxed(),
        ),
        (
            1,
            (phone(), prop::bool::weighted(0.4))
                .prop_map(|(i, has)| Op::Relay(i, has))
                .boxed(),
        ),
        (
            2,
            (phone(), any::<bool>(), prop::bool::weighted(0.8))
                .prop_map(|(i, on, hears)| Op::Suspend(i, on, hears))
                .boxed(),
        ),
        (1, pair().prop_map(|(i, j)| Op::Block(i, j)).boxed()),
        (1, pair().prop_map(|(i, j)| Op::Unblock(i, j)).boxed()),
        (3, phone().prop_map(Op::ReplaceKey).boxed()),
        (8, phone().prop_map(Op::Sync).boxed()),
        (4, Just(Op::SyncAll).boxed()),
        // Not so long that a request waits for a week and is dropped.
        (
            6,
            prop_oneof![1..60u64, 60..7_200u64]
                .prop_map(|secs| Op::Pass(Duration::from_secs(secs)))
                .boxed(),
        ),
        (
            3,
            (phone(), minutes_ahead())
                .prop_map(|(i, minutes)| Op::SetClock(i, minutes))
                .boxed(),
        ),
        (3, phone().prop_map(Op::Restart).boxed()),
        (
            3,
            (phone(), prop::bool::weighted(0.6))
                .prop_map(|(i, online)| Op::SetOnline(i, online))
                .boxed(),
        ),
        (2, phone().prop_map(Op::ChangeNetwork).boxed()),
        (2, stall().boxed()),
        (3, falter().boxed()),
        (
            4,
            (phone(), prop::bool::weighted(0.6))
                .prop_map(|(i, shown)| Op::ShowApp(i, shown))
                .boxed(),
        ),
        (
            1,
            (pair(), route)
                .prop_map(|((i, j), route)| Op::Route(i, j, route))
                .boxed(),
        ),
        (
            1,
            (0..6u64, way())
                .prop_map(|(secs, way)| Op::Slow(Duration::from_secs(secs), way))
                .boxed(),
        ),
        (
            2,
            (phone(), prop::bool::weighted(0.4))
                .prop_map(|(i, full)| Op::SetFull(i, full))
                .boxed(),
        ),
        (
            12,
            (phone(), call, failure())
                .prop_map(|(i, call, failure)| Op::Break(i, call, failure))
                .boxed(),
        ),
        (4, Just(Op::Release).boxed()),
        (
            2,
            (phone(), prop::bool::weighted(0.4))
                .prop_map(|(i, hold)| Op::HoldKeys(i, hold))
                .boxed(),
        ),
        (
            2,
            (phone(), prop::bool::weighted(0.4))
                .prop_map(|(i, expire)| Op::Expire(i, expire))
                .boxed(),
        ),
    ];
    ops.push((6, new_phones().boxed()));
    ops.push((12, files::op().prop_map(Op::Files).boxed()));
    if swaps {
        ops.push((3, phone().prop_map(Op::Swap).boxed()));
        ops.push((4, phone().prop_map(Op::Forge).boxed()));
        ops.push((3, pair().prop_map(|(i, j)| Op::Confirm(i, j)).boxed()));
    }
    Union::new_weighted(ops)
}

/// How far off the clock of a phone is: little, by a wrong time zone, or by
/// days.
fn minutes_ahead() -> impl Strategy<Value = i64> {
    prop_oneof![2 => Just(0), 2 => -10..10i64, 2 => (-12..12i64).prop_map(|hours| hours * 60), 1 => -5_000..5_000i64]
}

/// More often than not, what stalls goes on only once it is noticed.
fn stall() -> impl Strategy<Value = Op> {
    (phone(), prop::bool::weighted(0.7)).prop_map(|(i, stalled)| Op::Stall(i, stalled))
}

/// The channel goes on before anybody notices, or nobody can any more.
fn falter() -> impl Strategy<Value = Op> {
    (phone(), any::<Index>(), any::<bool>(), 1..20u64)
        .prop_map(|(i, chat, own, secs)| Op::Falter(i, chat, own, Duration::from_secs(secs)))
}

/// How long a frame is on its way.
fn way() -> impl Strategy<Value = Duration> {
    prop_oneof![Just(0), 1..2_000u64].prop_map(Duration::from_millis)
}

/// The first two send each other files, over channels that break or do not
/// come, and through the server.
fn talk_and_files() -> impl Strategy<Value = Op> {
    let chat = || (phone(), any::<Index>());
    let pass = prop_oneof![
        4 => 1..2_000u64,
        4 => 2_000..60_000u64,
        1 => 60_000..7_200_000u64,
    ];
    let pass = pass.prop_map(Duration::from_millis);
    let route = prop_oneof![
        2 => Just(FakeRoute::Open),
        1 => Just(FakeRoute::RelayOnly),
        1 => Just(FakeRoute::Blocked),
    ];
    let call = prop::sample::select(vec![
        Call::ConfirmFile,
        Call::DeclareFile,
        Call::DownloadFile,
        Call::Redact,
        Call::ReleaseFile,
        Call::ReserveFile,
        Call::SendMessage,
        Call::UploadFile,
    ]);
    prop_oneof![
        36 => files::op().prop_map(Op::Files),
        1 => chat().prop_map(|(i, chat)| Op::LoseRoom(i, chat)),
        3 => chat().prop_map(|(i, chat)| Op::Send(i, chat)),
        4 => (chat(), prop::option::of(any::<Index>()))
            .prop_map(|((i, chat), message)| Op::Recall(i, chat, message)),
        8 => Just(Op::SyncAll),
        12 => pass.prop_map(Op::Pass),
        3 => way().prop_map(|way| Op::Slow(Duration::ZERO, way)),
        2 => stall(),
        3 => falter(),
        3 => route.prop_map(|route| Op::Route(0, 1, route)),
        6 => (phone(), call, failure()).prop_map(|(i, call, failure)| Op::Break(i, call, failure)),
        3 => Just(Op::Release),
        2 => (chat(), prop::option::of(any::<bool>()))
            .prop_map(|((i, chat), choice)| Op::SetNeverServer(i, chat, choice)),
        2 => (chat(), any::<Index>(), prop::bool::weighted(0.7))
            .prop_map(|((i, chat), message, allow)| Op::Allow(i, chat, message, allow)),
        2 => phone().prop_map(Op::Restart),
        5 => (phone(), prop::bool::weighted(0.7)).prop_map(|(i, shown)| Op::ShowApp(i, shown)),
        1 => (phone(), any::<bool>()).prop_map(|(i, online)| Op::SetOnline(i, online)),
        2 => (phone(), any::<bool>()).prop_map(|(i, full)| Op::SetFull(i, full)),
        1 => chat().prop_map(|(i, chat)| Op::Open(i, chat)),
        1 => pair().prop_map(|(i, j)| Op::Block(i, j)),
        1 => pair().prop_map(|(i, j)| Op::Unblock(i, j)),
        2 => new_phones(),
    ]
}

/// The users move to new phones, which learn what the ones before knew.
fn new_phones() -> impl Strategy<Value = Op> {
    let ended = || prop::option::weighted(0.3, any::<Index>());
    let from = prop_oneof![Just(ImportSource::File), Just(ImportSource::OldPhone)];
    let import = (from, any::<bool>(), any::<bool>(), ended());
    let import = import.prop_map(|(from, synced, locked, ended)| Import {
        from,
        synced,
        locked,
        ended,
    });
    let to = prop_oneof![
        1 => Just(Move::Archive),
        4 => import.prop_map(Move::Backup),
        3 => prop::bool::weighted(0.3).prop_map(|locked| Move::Server { locked }),
    ];
    prop_oneof![
        1 => phone().prop_map(Op::BackUp),
        2 => (phone(), to).prop_map(|(i, to)| Op::NewPhone(i, to)),
        1 => phone().prop_map(Op::Unlock),
        1 => phone().prop_map(Op::Keys),
        1 => (phone(), ended()).prop_map(|(i, ended)| Op::Import(i, ended)),
    ]
}

/// The first two talk, and little else happens but that they move.
fn talk_and_moves() -> impl Strategy<Value = Op> {
    let chat = || (phone(), any::<Index>());
    let call = prop::sample::select(vec![
        Call::Devices,
        Call::Event,
        Call::FillGap,
        Call::ReadRecord,
        Call::Redact,
        Call::SendMessage,
        Call::SendToDevice,
    ]);
    prop_oneof![
        8 => chat().prop_map(|(i, chat)| Op::Send(i, chat)),
        3 => (chat(), prop::option::of(any::<Index>()))
            .prop_map(|((i, chat), message)| Op::Recall(i, chat, message)),
        5 => chat().prop_map(|(i, chat)| Op::MarkRead(i, chat)),
        2 => phone().prop_map(Op::ReplaceKey),
        8 => phone().prop_map(Op::Sync),
        3 => Just(Op::SyncAll),
        3 => (1..7_200u64).prop_map(|secs| Op::Pass(Duration::from_secs(secs))),
        2 => (phone(), minutes_ahead()).prop_map(|(i, minutes)| Op::SetClock(i, minutes)),
        2 => phone().prop_map(Op::Restart),
        4 => (phone(), any::<bool>()).prop_map(|(i, online)| Op::SetOnline(i, online)),
        2 => (phone(), any::<bool>()).prop_map(|(i, hold)| Op::HoldKeys(i, hold)),
        3 => (phone(), call, failure()).prop_map(|(i, call, failure)| Op::Break(i, call, failure)),
        2 => Just(Op::Release),
        2 => chat().prop_map(|(i, chat)| Op::LoseRoom(i, chat)),
        2 => falter(),
        2 => phone().prop_map(|i| Op::ShowApp(i, false)),
        10 => new_phones(),
    ]
}

/// An identity and a device that the server made up for an account.
struct Impostor {
    user: UserId,
    master_key: MasterKey,
    device: Arc<FakeMatrixClient>,
}

/// A message of a user.
struct Sent {
    by: usize,
    chat: ConversationId,
    id: MessageId,
}

/// Where the archive has a message.
type Place = (Timestamp, MessageId);

fn place_of(message: &MessageRecord) -> Place {
    (message.timestamp, message.id.clone())
}

/// The archive of a phone at some time.
struct Backup {
    disk: Disk,
    /// What a backup of it has.
    rows: Vec<ArchiveRow>,
    room_keys: Vec<Value>,
    /// Its chats, with their states, and what else it keeps about chats.
    chats: Vec<(ConversationId, Value)>,
    around: Vec<String>,
    read: BTreeMap<ConversationId, Option<BTreeSet<MessageId>>>,
    read_to: BTreeMap<ConversationId, Place>,
    unsure_to: BTreeMap<ConversationId, Place>,
    before_import: BTreeSet<MessageId>,
    allowed: BTreeMap<MessageId, bool>,
}

/// A copy of a message that the server took from a phone.
#[derive(Clone)]
struct Copy {
    room: RoomId,
    message: MessageId,
    event: EventId,
}

/// The world and what the test knows about it.
struct Run {
    world: World,
    phones: Vec<Phone>,
    community: CommunityRef,
    /// The chat on the screen of each phone.
    open: [Option<OpenChat>; 3],
    /// The one that its app follows the messages of.
    followed: [Option<(ConversationId, FollowingMessages)>; 3],
    shown: [bool; 3],
    /// The chats with accounts that each phone's user had blocked at the
    /// last check.
    were_blocked: [BTreeSet<ConversationId>; 3],
    full: [bool; 3],
    was_full: [bool; 3],
    /// Whether the server has the account of each phone suspended.
    suspended: [bool; 3],
    gates: Vec<Gate>,
    calls: Vec<Begun<Result<()>>>,
    /// Who sent the request of a chat, and how often that account had
    /// replaced its key by then.
    asked: BTreeMap<ConversationId, usize>,
    asked_after: BTreeMap<ConversationId, u32>,
    /// What tells others that the account of each phone replaced its key.
    notices: [Vec<Notice>; 3],
    /// Whom each user wanted to hear from, without a doubt, at the last check
    /// or since something hangs, and whether the phone told nobody of a new key
    /// since the check before.
    were_wanted: [BTreeSet<UserId>; 3],
    told_nobody: [bool; 3],
    /// The requests that name the community.
    through: BTreeSet<ConversationId>,
    /// Whether each user ever wanted no such requests.
    unwanted: [bool; 3],
    /// Rooms that the phone knew nothing of after a restart, because a full
    /// disk had kept it from saving anything about them.
    lost: BTreeSet<ConversationId>,
    /// The rooms that the server of each phone has lost at any time.
    lost_there: [BTreeSet<ConversationId>; 3],
    /// The chats that the invited user accepted, whether or not the call
    /// went through.
    accepted: BTreeSet<ConversationId>,
    /// Who blocked whom at any time.
    blocked: BTreeSet<(usize, usize)>,
    /// Whom the server kept away from each user when they came to the phone
    /// that they have, but for those whom they have unblocked there.
    still_blocked: [BTreeSet<UserId>; 3],
    /// The incoming requests that each phone has shown.
    incoming: [BTreeSet<ConversationId>; 3],
    /// The chats that each phone found on the server: it has only that of what
    /// was in them before.
    found: [BTreeSet<ConversationId>; 3],
    /// Since when each user has another phone than at first, and whether the
    /// record key is still missing on it.
    moved_on: [Option<Timestamp>; 3],
    locked: [bool; 3],
    /// Whether the server has refused each phone what it left out since.
    refused: [bool; 3],
    /// How many messages were written. Each says which one it is.
    written: usize,
    /// The messages that a phone took from its user, by their text, and the
    /// notes of the requests.
    sent: BTreeMap<String, Sent>,
    /// The same the other way round.
    texts: BTreeMap<MessageId, String>,
    /// Those that are notes. They are messages once the chat is active, and
    /// the peer has read them by then.
    notes: BTreeSet<MessageId>,
    /// What impostors wrote: which one it was.
    forged: BTreeMap<String, usize>,
    /// The messages of others that impostors said were taken back.
    forged_recalls: BTreeSet<(MessageId, usize)>,
    /// The messages that each phone had when its user last read a chat;
    /// `None` when the phone could not keep that.
    read: [BTreeMap<ConversationId, Option<BTreeSet<MessageId>>>; 3],
    /// The last one of them.
    read_to: [BTreeMap<ConversationId, Place>; 3],
    /// The same by a backup that has that one from the server, as the phone
    /// may, too. Then the phone cannot say whether all before it came along,
    /// and takes what comes there later for read.
    unsure_to: [BTreeMap<ConversationId, Place>; 3],
    /// The messages that each phone had already when it took in the rest of a
    /// backup. It takes them for read when the user had read further by the
    /// time of the backup.
    before_import: [BTreeSet<MessageId>; 3],
    /// The messages of each phone that its user made an exception for, and
    /// whether the phone could keep that.
    allowed: [BTreeMap<MessageId, bool>; 3],
    /// The messages that each phone had at the last check.
    had: [BTreeSet<MessageId>; 3],
    /// What its writer took back.
    taken_back: BTreeSet<MessageId>,
    /// Those of them that went away without a trace.
    traceless: BTreeSet<MessageId>,
    /// What each phone must not have any more: what its user took back, and
    /// what it knows that the peer took back.
    unsaid: [BTreeSet<MessageId>; 3],
    /// The same of the phone before, as far as the one that the user has now
    /// did not find any of it, and whether the server still had it then.
    unsaid_before: [BTreeMap<MessageId, bool>; 3],
    backups: [Option<Backup>; 3],
    /// The messages of each phone that came with a backup file and wait for
    /// the user: whether nobody but this phone has them.
    held: [BTreeMap<MessageId, bool>; 3],
    /// Messages that a user lost with a phone. The server may still have
    /// them, but nobody sends them again.
    gone: BTreeSet<MessageId>,
    /// Messages that came back with an old backup after they were taken
    /// back. Nobody tells that phone again.
    revived: BTreeSet<MessageId>,
    /// Messages that a backup of the peer had while they were taken back.
    /// That phone hears of it as long as the writer has the chat.
    moved: BTreeSet<MessageId>,
    /// Messages that were taken back on a phone which went before the peer
    /// heard of it, while the next one knows nothing of them.
    untold: BTreeSet<MessageId>,
    /// The copies that the server took from the phones that the users had
    /// before.
    old_copies: [Vec<Copy>; 3],
    /// Those of all phones that the phone knows of, or once did.
    known_copies: BTreeSet<EventId>,
    /// Those that the phone may never hear of.
    missed_copies: BTreeSet<EventId>,
    /// Those that its server knows nothing of any more, but the peer's does.
    copies_elsewhere: BTreeSet<EventId>,
    expires: [bool; 3],
    impostors: Vec<Impostor>,
    /// By which identities a phone may take an account: that of their first
    /// chat and those the user confirmed.
    trusted: BTreeMap<(usize, UserId), BTreeSet<MasterKey>>,
    known: Known,
}

impl Run {
    fn new(shown: bool) -> Self {
        let mut world = World::new();
        let phones: Vec<_> = PEOPLE.iter().map(|name| world.phone(name)).collect();
        let members: Vec<_> = phones[..MEMBERS].iter().collect();
        let community = Service::new(&mut world).community(&mut world, &members);
        for phone in &phones {
            world.back_up_keys(phone);
            world.show_app(phone, shown);
            // A chat that comes with the first sync of a phone is taken for
            // one from before it.
            world.sync(phone);
        }
        let mut run = Self {
            world,
            phones,
            community,
            open: Default::default(),
            followed: Default::default(),
            shown: [shown; 3],
            were_blocked: Default::default(),
            full: [false; 3],
            was_full: [false; 3],
            suspended: [false; 3],
            gates: Vec::new(),
            calls: Vec::new(),
            asked: BTreeMap::new(),
            asked_after: BTreeMap::new(),
            notices: Default::default(),
            were_wanted: Default::default(),
            told_nobody: [true; 3],
            through: BTreeSet::new(),
            unwanted: [false; 3],
            lost: BTreeSet::new(),
            lost_there: Default::default(),
            accepted: BTreeSet::new(),
            blocked: BTreeSet::new(),
            still_blocked: Default::default(),
            incoming: Default::default(),
            found: Default::default(),
            moved_on: [None; 3],
            locked: [false; 3],
            refused: [false; 3],
            written: 0,
            sent: BTreeMap::new(),
            texts: BTreeMap::new(),
            notes: BTreeSet::new(),
            forged: BTreeMap::new(),
            forged_recalls: BTreeSet::new(),
            read: Default::default(),
            read_to: Default::default(),
            unsure_to: Default::default(),
            before_import: Default::default(),
            allowed: Default::default(),
            had: Default::default(),
            taken_back: BTreeSet::new(),
            traceless: BTreeSet::new(),
            unsaid: Default::default(),
            unsaid_before: Default::default(),
            backups: Default::default(),
            held: Default::default(),
            gone: BTreeSet::new(),
            revived: BTreeSet::new(),
            moved: BTreeSet::new(),
            untold: BTreeSet::new(),
            old_copies: Default::default(),
            known_copies: BTreeSet::new(),
            missed_copies: BTreeSet::new(),
            copies_elsewhere: BTreeSet::new(),
            expires: [false; 3],
            impostors: Vec::new(),
            trusted: BTreeMap::new(),
            known: Known::default(),
        };
        run.set_relay_limits();
        run
    }

    /// The first two have a chat.
    fn talk(&mut self) {
        self.step(Op::Start(0, 1, false));
        self.sync_all();
        self.check();
        let chat = self.phones[1].chats().pop().expect("the request came").id;
        self.accepted.insert(chat.clone());
        self.world.accept(&self.phones[1], &chat).unwrap();
        self.sync_all();
        self.check();
    }

    fn user(&self, i: usize) -> UserId {
        self.phones[i].user.clone()
    }

    /// Which phone is that of `user`.
    fn place(&self, user: &UserId) -> usize {
        self.phones.iter().position(|phone| phone.user == *user).unwrap()
    }

    /// Begins a call of the app on phone `i`.
    fn call(&mut self, i: usize, call: impl AsyncFnOnce(Engine) -> Result<()> + 'static) {
        let engine = self.phones[i].engine();
        let begun = self.world.begin(async move { call(engine).await });
        self.calls.push(begun);
    }

    /// The chat that phone `i` shows at `index`, if it shows any.
    fn pick(&self, i: usize, index: Index) -> Option<ChatView> {
        let chats = self.phones[i].chats();
        (!chats.is_empty()).then(|| index.get(&chats).clone())
    }

    /// The same among the active ones.
    fn pick_active(&self, i: usize, index: Index) -> Option<ChatView> {
        let chats = self.active_chats(i);
        (!chats.is_empty()).then(|| index.get(&chats).clone())
    }

    fn active_chats(&self, i: usize) -> Vec<ChatView> {
        let mut chats = self.phones[i].chats();
        chats.retain(|chat| chat.state == ChatState::Active);
        chats
    }

    /// A message of phone `i` in an active chat that has not arrived yet, as
    /// far as the phone knows.
    fn pick_message(&mut self, i: usize, chat: Index, message: Index) -> Option<(ChatView, MessageId)> {
        let chat = self.pick_active(i, chat)?;
        let mut followed = self.world.follow(&self.phones[i], &chat.id);
        let messages = followed.messages();
        let id = (!messages.is_empty()).then(|| message.get(messages).id.clone())?;
        Some((chat, id))
    }

    fn step(&mut self, op: Op) {
        match op {
            Op::Start(i, j, through) => {
                self.written += 1;
                let start = StartChat {
                    source: through.then(|| self.community.clone()),
                    note_via_server_confirmed: true,
                    ..start_with(&self.user(j), &format!("Hello {}", self.written))
                };
                self.call(i, async move |engine| engine.start_chat(start).await.map(drop));
                // What comes next is later than the note. A phone that finds
                // the chat on the server does not know when that was.
                self.world.pass(Duration::from_millis(1));
            }
            Op::Accept(i, index, hides) => {
                if let Some(chat) = self.pick(i, index) {
                    let can = !hides || self.phones[i].has_relay();
                    let (id, peer) = (chat.id.clone(), peer_of(&chat).clone());
                    if can && chat.state == ChatState::Incoming {
                        self.accepted.insert(id.clone());
                    }
                    self.call(i, async move |engine| engine.accept(&chat.id, hides).await);
                    // When that goes on, the chat can begin and be over before
                    // the next look.
                    if self.accepted.contains(&id) && self.phones[i].state(&id) == Some(ChatState::Incoming) {
                        self.were_wanted[i].insert(peer);
                    }
                }
            }
            Op::Decline(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.decline(&chat.id).await);
                }
            }
            Op::Delete(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.delete(&chat.id).await);
                }
            }
            Op::Open(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    let (engine, id) = (self.phones[i].engine(), chat.id.clone());
                    match self.world.call(async move { engine.open(&id).await }) {
                        Ok(open) => {
                            self.open[i] = Some(open);
                            let followed = self.world.follow(&self.phones[i], &chat.id);
                            self.follow_files_of(i, &chat.id);
                            self.followed[i] = Some((chat.id, followed));
                        }
                        // The list still has a chat that is gone when there is
                        // no room to write that down.
                        Err(error) => assert!(self.was_full[i], "{error}"),
                    }
                }
            }
            Op::Leave(i) => {
                self.open[i] = None;
                self.world.run();
            }
            Op::Send(i, index) => {
                if let Some(chat) = self.pick_active(i, index) {
                    self.write(i, &chat);
                }
            }
            Op::SendMany(i, index, many) => {
                if let Some(chat) = self.pick_active(i, index) {
                    (0..many).for_each(|_| self.write(i, &chat));
                }
            }
            Op::Recall(i, index, which) => {
                if let Some(chat) = self.pick(i, index) {
                    self.take_back(i, &chat, which);
                }
            }
            Op::MarkRead(i, index) => {
                if let Some(chat) = self.pick_active(i, index) {
                    let read = self.world.mark_read(&self.phones[i], &chat.id);
                    let read = read
                        .is_ok()
                        .then(|| self.kept_messages(i, std::slice::from_ref(&chat.id)));
                    if let Some(last) = self.world.archived(&self.phones[i], &chat.id).last() {
                        let place = self.read_to[i].entry(chat.id.clone()).or_insert(place_of(last));
                        *place = place_of(last).max(place.clone());
                    }
                    self.read[i].insert(chat.id, read);
                }
            }
            Op::Nudge(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.nudge(i, chat);
                }
            }
            Op::Allow(i, index, message, allow) => {
                if let Some((chat, id)) = self.pick_message(i, index, message) {
                    self.allow(i, &chat, id, allow);
                }
            }
            Op::SendNow(i, index, message) => {
                if let Some((chat, id)) = self.pick_message(i, index, message) {
                    self.held[i].remove(&id);
                    self.call(i, async move |engine| engine.send_now(&chat.id, &id).await);
                }
            }
            Op::SetHideIp(i, index, choice) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.set_hide_ip(&chat.id, choice).await);
                }
            }
            Op::Relay(i, has) => self.world.set_relay(&self.phones[i], has),
            Op::Suspend(i, on, hears) => self.suspend(i, on, hears),
            Op::SetNeverServer(i, index, choice) => {
                if let Some(chat) = self.pick(i, index) {
                    self.call(i, async move |engine| engine.set_never_server(&chat.id, choice).await);
                }
            }
            // The app says that it cannot be changed.
            Op::SetDefault(i, _) | Op::HideIp(i, _) | Op::FromCommunities(i, _) | Op::AcceptNudges(i, _)
                if self.full[i] => {}
            Op::AcceptNudges(i, on) => self.world.set_default(&self.phones[i], ACCEPT_NUDGES, on),
            Op::SetDefault(i, on) => self.world.set_default(&self.phones[i], NEVER_SERVER, on),
            Op::HideIp(i, on) => self.world.set_default(&self.phones[i], HIDE_IP, on),
            Op::FromCommunities(i, on) => {
                self.unwanted[i] |= !on;
                self.world.set_default(&self.phones[i], COMMUNITY_REQUESTS, on);
            }
            Op::Block(i, j) => {
                let user = self.user(j);
                self.blocked.insert((i, j));
                self.call(i, async move |engine| engine.block(user, None, true).await);
            }
            Op::Unblock(i, j) => {
                let user = self.user(j);
                self.still_blocked[i].remove(&user);
                self.call(i, async move |engine| engine.unblock(user).await);
            }
            Op::ReplaceKey(i) => self.phones[i].network.replace_key(),
            // The Matrix client cannot keep what it gets either.
            Op::Sync(i) if self.full[i] => {}
            Op::Sync(i) => {
                self.world.sync(&self.phones[i]);
            }
            Op::SyncAll => self.sync_all(),
            Op::Pass(duration) => self.world.pass(duration),
            Op::SetClock(i, minutes) => {
                self.world.set_clock(&self.phones[i], minutes);
                // Back from the settings, the user does something in the app.
                let me = self.user(i);
                self.call(i, async move |engine| engine.unblock(me).await);
            }
            Op::Restart(i) => self.restart(i),
            Op::SetOnline(i, online) => self.world.set_online(&self.phones[i], online),
            Op::ChangeNetwork(i) => self.world.change_network(&self.phones[i]),
            Op::ShowApp(i, shown) => {
                self.shown[i] = shown;
                self.world.show_app(&self.phones[i], shown);
            }
            Op::Route(i, j, route) => {
                let [a, b] = [i, j].map(|i| self.phones[i].target());
                self.world.p2p.set_route(&a, &b, route);
            }
            Op::Slow(direct_time, delay) => self.world.p2p.set_config(FakeP2pConfig {
                direct_time,
                delay,
                ..FakeP2pConfig::default()
            }),
            Op::Stall(i, true) => self.world.stall(&self.phones[i]),
            Op::Stall(i, false) => self.world.resume(&self.phones[i]),
            Op::Falter(i, index, own, after) => {
                if let Some(chat) = self.pick_active(i, index) {
                    let peer = self.place(peer_of(&chat));
                    for i in [i, peer] {
                        self.shown[i] = true;
                        self.world.show_app(&self.phones[i], true);
                    }
                    // The first message has the two look for a channel.
                    self.write(i, &chat);
                    self.sync_all();
                    self.world.stall(&self.phones[if own { i } else { peer }]);
                    // It may have turned out to be over.
                    if self.active_chats(i).iter().any(|active| active.id == chat.id) {
                        self.write(i, &chat);
                    }
                    self.world.pass(after);
                }
            }
            Op::SetFull(i, full) => {
                self.full[i] = full;
                self.was_full[i] |= full;
                self.phones[i].disk.set_full(full);
                match full {
                    true => self.phones[i].disk.archive.fill_up(),
                    false => self.phones[i].disk.archive.make_room(),
                }
                // Whatever happens next, the app first writes down what it
                // knows.
                self.world.progress(&self.phones[i], &ConversationId::new("dm/nothing"));
            }
            Op::Break(i, call, failure) => {
                let network = &self.phones[i].network;
                match failure {
                    Failure::Down => network.fault(call, Fault::Refused(UsirError::network("down"))),
                    Failure::AnswerLost => network.fault(call, Fault::AnswerLost),
                    Failure::Held => self.gates.push(network.hold(call)),
                    Failure::AnswerHeld => self.gates.push(network.hold_answer(call)),
                }
            }
            Op::Release => self.release(),
            Op::HoldKeys(i, true) => self.phones[i].network.hold_keys(),
            Op::HoldKeys(i, false) => self.phones[i].network.bring_keys(),
            Op::Expire(i, expire) => {
                self.expires[i] = expire;
                self.phones[i].network.expire_messages(expire);
            }
            Op::RefuseGaps => {
                (0..PEOPLE.len()).for_each(|i| self.miss_copies(i));
                self.world.server.refuse_gaps();
                self.refused = [true; 3];
            }
            Op::LoseRoom(i, index) => {
                if let Some(chat) = self.pick(i, index) {
                    self.lose_room(i, &chat.id);
                }
            }
            Op::BackUp(i) => self.backups[i] = Some(self.back_up(i)),
            // The server says that the account has another identity, and a new
            // phone cannot join that one.
            Op::NewPhone(i, _) if self.impostors.iter().any(|impostor| impostor.user == self.user(i)) => {}
            Op::NewPhone(i, to) => self.replace(i, to),
            Op::Unlock(i) => self.unlock(i),
            Op::Import(i, _) if self.full[i] => {}
            Op::Import(i, ended) => self.import_again(i, ended),
            Op::Keys(i) => self.restore_keys(i),
            Op::Swap(i) => {
                let user = self.user(i);
                let device = Arc::new(self.world.server.replace_identity(&user).unwrap());
                let master_key = self.world.master_key(&user);
                self.impostors.push(Impostor {
                    user,
                    master_key,
                    device,
                });
            }
            Op::Forge(i) => self.forge(i),
            Op::Confirm(i, j) => self.confirm(i, j),
            Op::Files(op) => self.step_files(op),
        }
    }

    /// The user of phone `i` asks the peer of `chat` to come online.
    fn nudge(&mut self, i: usize, chat: ChatView) {
        let room = room_of(&chat.id);
        let phone = &self.phones[i];
        assert_eq!(phone.network.take_nudges(), [], "{} nudges by itself", phone.user);
        let id = chat.id.clone();
        self.call(i, async move |engine| engine.nudge(&id).await);
        let phone = &self.phones[i];
        let nudges = phone.network.take_nudges();
        if nudges.is_empty() {
            return;
        }
        assert_eq!(nudges, [room]);
        assert!(!phone.suspended, "{} nudges while suspended", phone.user);
        assert!(
            self.accepted.contains(&chat.id),
            "{} nudges for {}",
            phone.user,
            chat.id
        );
        // An app shows less than its engine knows when there was no room to
        // write it down.
        let doubtful = chat.alerts.iter().any(|alert| *alert != ChatAlert::ExtraAccount);
        let may = chat.state == ChatState::Active && !chat.blocked && !doubtful;
        assert!(
            may || self.was_full[i],
            "{} nudges the peer of a chat that is {:?}",
            phone.user,
            chat.state
        );
    }

    /// The user of phone `i` writes a message in an active chat.
    fn write(&mut self, i: usize, chat: &ChatView) {
        self.written += 1;
        let text = format!("message {}", self.written);
        match self.world.send(&self.phones[i], &chat.id, &text) {
            Ok(id) => {
                let (by, chat) = (i, chat.id.clone());
                self.texts.insert(id.clone(), text.clone());
                self.sent.insert(text, Sent { by, chat, id });
            }
            // It must not show up anywhere.
            Err(error) => {
                let may_fail = chat.blocked || self.full[i] || self.phones[i].suspended;
                assert!(may_fail, "{error}");
            }
        }
    }

    /// The user of phone `i` takes back a message that they wrote: the last
    /// one, or another.
    fn take_back(&mut self, i: usize, chat: &ChatView, which: Option<Index>) {
        let mut own = self.world.archived(&self.phones[i], &chat.id);
        own.retain(|message| message.sender == self.phones[i].user);
        let place = which.map_or(own.len().saturating_sub(1), |which| which.index(own.len().max(1)));
        let Some(id) = own.get(place).map(|message| message.id.clone()) else {
            return;
        };
        if let Err(error) = self.world.recall(&self.phones[i], &chat.id, &id) {
            assert!(self.full[i], "{error}");
            return;
        }
        self.taken_back.insert(id.clone());
        self.unsaid[i].insert(id.clone());
        self.held[i].remove(&id);
        let left = self.world.archived(&self.phones[i], &chat.id);
        if !left.iter().any(|message| message.id == id) {
            self.known.is_gone(&id);
            self.traceless.insert(id);
        }
    }

    /// The user of phone `i` says whether a message may go through the
    /// server.
    fn allow(&mut self, i: usize, chat: &ChatView, id: MessageId, allow: bool) {
        let answer = self.world.allow(&self.phones[i], &chat.id, &id, allow);
        let allowed = &mut self.allowed[i];
        match answer {
            Ok(()) if allow => drop(allowed.insert(id, true)),
            Ok(()) => drop(allowed.remove(&id)),
            // What the disk has no room for goes along with the next thing
            // that it has.
            Err(_) if self.full[i] && allow => drop(allowed.entry(id).or_insert(false)),
            Err(_) if self.full[i] => drop(allowed.entry(id).and_modify(|kept| *kept = false)),
            Err(error) => {
                let may = !chat.blocked && chat.settings.peer_never_server != Some(true);
                assert!(allow && (!may || self.phones[i].suspended), "{error}");
            }
        }
    }

    /// The account of phone `i` is suspended or it is not, and the app hears
    /// of it or does not.
    fn suspend(&mut self, i: usize, on: bool, hears: bool) {
        self.suspended[i] = on;
        self.world.server.set_suspended(&self.phones[i].user, on);
        if hears && self.phones[i].suspended != on {
            self.phones[i].suspended = on;
            self.restart(i);
        }
    }

    fn restart(&mut self, i: usize) {
        self.open[i] = None;
        self.followed[i] = None;
        self.known.restarted(i);
        let asked = self.asked.iter().filter(|(_, asker)| **asker == i);
        let asked: Vec<_> = asked.map(|(id, _)| id.clone()).collect();
        // Which rooms there are a new phone learns with its first sync. It
        // leaves none that the server has lost.
        let is_known = |id: &ConversationId| match self.lacks_room(i, id) {
            true => self.phones[i].state(id).is_some(),
            false => self.knows_of(i, id),
        };
        let known: Vec<_> = asked.iter().map(is_known).collect();
        let was_new = !self.world.has_synced(&self.phones[i]);
        self.world.restart(&mut self.phones[i]);
        for (id, was_known) in asked.into_iter().zip(known) {
            let [mine, _] = memberships(&mut self.world, &self.phones[i], &room_of(&id), None);
            let need_not = was_new || self.lacks_room(i, &id);
            if self.knows_of(i, &id) || (need_not && !was_known) || mine != Some(Membership::Join) {
                continue;
            }
            if self.lost.insert(id.clone()) {
                assert!(self.was_full[i], "the restart lost {id}");
                // The phone may know the peer no longer.
                self.trusted.retain(|(phone, _), _| *phone != i);
            }
        }
    }

    /// Whether phone `i` has a chat, leaves it, or found its room.
    fn knows_of(&mut self, i: usize, id: &ConversationId) -> bool {
        let (phone, room) = (&self.phones[i], room_of(id));
        let mut ways = ["leaving", "found"].iter().map(|kind| format!("{kind}/{room}"));
        let kept = self.world.kept(phone, "");
        phone.view(id).is_some() || ways.any(|key| kept.contains(&key))
    }

    fn back_up(&mut self, i: usize) -> Backup {
        let disk = self.phones[i].disk.copy();
        let rows = self.world.backup(&self.phones[i]);
        let room_keys = room_keys(&mut self.world, &self.phones[i]);
        let (chats, keys) = self.world.call({
            let disk = self.phones[i].disk.clone();
            async move {
                (
                    disk.conversations().await.unwrap(),
                    disk.records("dm", "").await.unwrap(),
                )
            }
        });
        let of_messages = |key: &str| {
            ["delivery/", "files/", "in/", "later/", "out/"]
                .iter()
                .any(|kind| key.starts_with(kind))
        };
        let mut chats: Vec<_> = chats
            .into_iter()
            .map(|chat| (chat.id, chat.data["state"].clone()))
            .collect();
        chats.sort_by(|(a, _), (b, _)| a.cmp(b));
        Backup {
            disk,
            rows,
            room_keys,
            chats,
            around: keys
                .into_iter()
                .map(|(key, _)| key)
                .filter(|key| !of_messages(key))
                .collect(),
            read: self.read[i].clone(),
            read_to: self.read_to[i].clone(),
            unsure_to: self.unsure_to[i].clone(),
            before_import: self.before_import[i].clone(),
            allowed: self.allowed[i].clone(),
        }
    }

    /// The last backup of phone `i`, if there is one that has the chats of
    /// `now`.
    fn last_backup(&self, i: usize, now: &Backup) -> Option<Backup> {
        let fits = |backup: &&Backup| (&backup.chats, &backup.around) == (&now.chats, &now.around);
        let backup = self.backups[i].as_ref().filter(fits)?;
        Some(Backup {
            disk: backup.disk.copy(),
            rows: backup.rows.clone(),
            room_keys: backup.room_keys.clone(),
            chats: backup.chats.clone(),
            around: backup.around.clone(),
            read: backup.read.clone(),
            read_to: backup.read_to.clone(),
            unsure_to: backup.unsure_to.clone(),
            before_import: backup.before_import.clone(),
            allowed: backup.allowed.clone(),
        })
    }

    /// The server of phone `i` loses the room of the chat `id`, and so do all
    /// its accounts.
    fn lose_room(&mut self, i: usize, id: &ConversationId) {
        let (room, of) = (room_of(id), self.user(i));
        for j in 0..PEOPLE.len() {
            let user = self.user(j);
            if user.server_name() != of.server_name() {
                continue;
            }
            self.world.server.lose_room(&room, &user).unwrap();
            self.lost_there[j].insert(id.clone());
            let copies = self.copies_of(j).into_iter().filter(|copy| copy.room == room);
            self.copies_elsewhere.extend(copies.map(|copy| copy.event));
        }
    }

    /// Whether the server of phone `i` has lost the room of `id`, and the
    /// account is not back in there.
    fn lacks_room(&self, i: usize, id: &ConversationId) -> bool {
        self.world.server.has_lost(&room_of(id), &self.phones[i].user)
    }

    /// The user of phone `i` moves to a new one.
    fn replace(&mut self, i: usize, to: Move) {
        // Of a room that the server has lost only the old phone knows.
        let lacks_any = self.lost_there[i].iter().any(|id| self.lacks_room(i, id));
        if matches!(to, Move::Server { .. }) && lacks_any {
            return;
        }
        // What the phone could not keep does not move along.
        self.restart(i);
        self.check_posted_files(i);
        let now = self.back_up(i);
        let mut backup = self.last_backup(i, &now).unwrap_or(now);
        let ids: Vec<_> = backup.chats.iter().map(|(id, _)| id.clone()).collect();
        let before = self.kept_messages(i, &ids);
        let recorded = self.recorded(i, &ids);
        // The new phone finds out itself what the server has from the old one.
        self.old_copies[i] = self.copies_of(i);
        for copy in &self.old_copies[i] {
            self.known_copies.remove(&copy.event);
        }
        let old = self.phones.remove(i);
        let others: Vec<_> = self.phones.iter().collect();
        let locked = match to {
            Move::Archive => false,
            Move::Backup(Import { locked, .. }) | Move::Server { locked } => locked,
        };
        let new = match to {
            Move::Archive => {
                let disk = std::mem::take(&mut backup.disk);
                self.world.replace_phone(old, disk, &others)
            }
            _ if locked => self.world.locked_phone(old, &others),
            _ => self.world.blank_phone(old, &others),
        };
        self.world.show_app(&new, self.shown[i]);
        self.still_blocked[i] = self.world.ignore_list(&new).unwrap_or_default();
        self.phones.insert(i, new);
        self.moved_on[i] = Some(self.world.clock.now());
        let own = self.sent.values().filter(|sent| sent.by == i);
        self.known.moved(i, own.map(|sent| &sent.id));
        self.locked[i] = locked;
        self.refused[i] = false;
        let on_server = self.on_server();
        let unsaid = self.unsaid[i].iter();
        self.unsaid_before[i] = unsaid.map(|id| (id.clone(), on_server.contains(id))).collect();
        self.read[i].clear();
        self.read_to[i].clear();
        self.unsure_to[i].clear();
        self.before_import[i].clear();
        self.allowed[i].clear();
        match to {
            Move::Archive => {
                self.before_import[i] = backup.before_import.clone();
                self.unsure_to[i] = backup.unsure_to.clone();
                self.hold(i);
            }
            Move::Backup(import) => self.take_in(i, &backup, import),
            Move::Server { .. } => {
                self.start_from_server(i);
                self.check_restored(i, if locked { Vec::new() } else { recorded });
            }
        }
        // What only the server says is there nobody sends again.
        let after = self.known_messages(i, &ids);
        self.gone.extend(before.difference(&after).cloned());
        self.lose_recalls(i);
        self.come_back(i, &ids);
        self.had[i] = self.kept_messages(i, &ids);
        if !matches!(to, Move::Server { .. }) {
            self.read_until(i, &backup);
            self.allowed[i] = backup.allowed;
        }
        self.full[i] = false;
        self.expires[i] = false;
    }

    /// Phone `i` knows from `backup` what its user had read by then.
    fn read_until(&mut self, i: usize, backup: &Backup) {
        for (chat, theirs) in &backup.read {
            let ours = self.read[i].entry(chat.clone()).or_insert(Some(BTreeSet::new()));
            *ours = match (ours.take(), theirs) {
                (Some(ours), Some(theirs)) => Some(&ours | theirs),
                _ => None,
            };
        }
        for (chat, theirs) in &backup.read_to {
            let ours = self.read_to[i].entry(chat.clone()).or_insert(theirs.clone());
            *ours = theirs.clone().max(ours.clone());
            let there = self.world.archived(&self.phones[i], chat);
            let last = there.iter().find(|message| message.id == theirs.1);
            if last.is_some_and(|last| last.marks().doubt.is_some()) {
                let ours = self.unsure_to[i].entry(chat.clone()).or_insert(theirs.clone());
                *ours = theirs.clone().max(ours.clone());
            }
        }
    }

    /// The app of phone `i` gets the room keys that the key backup of the
    /// account has. It cannot before the first sync, but does it later.
    fn restore_keys(&mut self, i: usize) {
        let phone = &self.phones[i];
        if phone.network.is_online() {
            let client = phone.client();
            let _ = self
                .world
                .call(async move { client.restore_room_keys_from_backup().await });
        }
    }

    /// The chats of phone `i` that the server has a peer record of, with the
    /// identity that both have for the peer. Only a phone with the record key
    /// can tell.
    fn recorded(&mut self, i: usize, chats: &[ConversationId]) -> Vec<(ConversationId, UserId, MasterKey)> {
        let mut recorded = Vec::new();
        if self.locked[i] {
            return recorded;
        }
        for id in chats {
            let phone = &self.phones[i];
            let (Some(peer), Some(registered)) = (
                phone.view(id).and_then(|chat| chat.peer),
                self.world.registered(phone, id),
            ) else {
                continue;
            };
            let [mine, _] = memberships(&mut self.world, phone, &room_of(id), None);
            let record = self.world.peer_record(phone, id);
            let is_same = |record: Value| record["peer_master_key"] == written(&registered);
            if mine == Some(Membership::Join) && record.is_some_and(is_same) {
                recorded.push((id.clone(), peer, registered));
            }
        }
        recorded
    }

    /// Phone `i` has the chats that are `recorded` again, and knows whom each
    /// one is with.
    fn check_restored(&mut self, i: usize, recorded: Vec<(ConversationId, UserId, MasterKey)>) {
        for (id, peer, registered) in recorded {
            let chat = self.phones[i].view(&id).expect("the server has the chat");
            assert_eq!(chat.peer, Some(peer), "{id}");
            assert_eq!(self.world.registered(&self.phones[i], &id), Some(registered), "{id}");
        }
    }

    /// The new phone of user `i` has only what the server has.
    fn start_from_server(&mut self, i: usize) {
        self.world.sync(&self.phones[i]);
        self.hold(i);
        // Nobody sends its own messages again, whether or not the old one
        // still had the chat.
        let own = self.sent.values().filter(|sent| sent.by == i);
        self.gone.extend(own.map(|sent| sent.id.clone()));
        // Nor does it know the peers of the chats that are gone.
        let phone = &self.phones[i];
        let mut peers = BTreeSet::new();
        for room in self.asked.keys().map(room_of) {
            for other in self.phones.iter().filter(|other| other.user != phone.user) {
                let there = memberships(&mut self.world, phone, &room, Some(&other.user));
                if let [Some(Membership::Join), Some(_)] = there {
                    peers.insert(other.user.clone());
                }
            }
        }
        self.trusted
            .retain(|(phone, user), _| *phone != i || peers.contains(user));
    }

    /// Notes which recalls of user `i` went with the phone before.
    fn lose_recalls(&mut self, i: usize) {
        let own = self.sent.values().filter(|sent| sent.by == i);
        for Sent { chat, id, .. } in own.filter(|sent| self.gone.contains(&sent.id)) {
            let mut others = self.phones.iter().filter(|phone| phone.user != self.phones[i].user);
            let is_told = others.any(|phone| {
                let messages = self.world.archived(phone, chat);
                messages
                    .iter()
                    .any(|message| message.id == *id && message.recalled_by().is_some())
            });
            if self.taken_back.contains(id) && !is_told {
                self.untold.insert(id.clone());
            }
        }
    }

    /// The account's record key comes to phone `i`, unless the server shows
    /// another identity for the account than the one that the key goes with.
    fn unlock(&mut self, i: usize) {
        let user = self.user(i);
        let is_swapped = self.impostors.iter().any(|impostor| impostor.user == user);
        if !is_swapped && std::mem::take(&mut self.locked[i]) {
            self.world.give_record_key(&self.phones[i]);
        }
    }

    /// Phone `i` takes in its last backup, although it has gone on since.
    fn import_again(&mut self, i: usize, ended: Option<Index>) {
        self.restart(i);
        let now = self.back_up(i);
        let Some(backup) = self.last_backup(i, &now) else {
            return;
        };
        let import = Import {
            from: ImportSource::File,
            synced: false,
            locked: self.locked[i],
            ended,
        };
        self.take_in(i, &backup, import);
        self.read_until(i, &backup);
        let ids: Vec<_> = backup.chats.iter().map(|(id, _)| id.clone()).collect();
        for message in self.come_back(i, &ids) {
            if let Some(kept) = backup.allowed.get(&message) {
                self.allowed[i].insert(message, *kept);
            }
        }
    }

    /// Phone `i` takes in a backup, the room keys first.
    fn take_in(&mut self, i: usize, backup: &Backup, import: Import) {
        let Import {
            from, synced, ended, ..
        } = import;
        let rows = &backup.rows;
        if synced {
            self.world.sync(&self.phones[i]);
            // Until the backup is in, the phone may not know whom the user
            // blocked, nor that they want no requests through communities.
            self.were_wanted[i].extend(wanted_peers(&self.phones[i]));
            self.incoming[i].extend(self.phones[i].chats().into_iter().map(|chat| chat.id));
        }
        take_room_keys(&mut self.world, &self.phones[i], backup.room_keys.clone());
        if let Some(ended) = ended {
            let first = &rows[..ended.index(rows.len() + 1)];
            self.world.import(&mut self.phones[i], first, from);
        }
        let ids: Vec<_> = backup.chats.iter().map(|(id, _)| id.clone()).collect();
        let there = self.kept_messages(i, &ids);
        self.before_import[i].extend(there);
        self.before_import[i].extend(backup.before_import.iter().cloned());
        // Then it looks at once what the server has of these chats.
        let looks = self.world.has_synced(&self.phones[i]);
        let imported = self.world.import(&mut self.phones[i], rows, from);
        assert_eq!(imported.skipped, 0);
        self.hold(i);
        let (counted, held, user) = (imported.unsent, self.held[i].len() as u64, &self.phones[i].user);
        // The import counts those of a chat that ended since the backup, too,
        // and those that turn out to be on the server.
        assert!(
            if looks { counted >= held } else { counted == held },
            "{user}: {counted}, not {held}"
        );
    }

    /// Notes which messages of phone `i` wait for the user.
    fn hold(&mut self, i: usize) {
        self.held[i].clear();
        let copied: BTreeSet<_> = self.copies_of(i).into_iter().map(|copy| copy.message).collect();
        for chat in self.phones[i].chats() {
            let peer = self.place(peer_of(&chat));
            for message in self.world.archived(&self.phones[i], &chat.id) {
                if message.sender == *peer_of(&chat) || message.recalled_by().is_some() {
                    continue;
                }
                let status = self.world.outgoing(&self.phones[i], &chat.id, &message.id);
                if status.state == OutgoingState::FromBackup && chat.state == ChatState::Active {
                    let had = self.had[peer].contains(&message.id);
                    let is_here = status.paths.is_empty() && !copied.contains(&message.id) && !had;
                    self.held[i].insert(message.id, is_here);
                }
            }
        }
    }

    /// Some of what was taken back in `chats` is there again, as phone `i`
    /// has an old backup. Gives those that its own user took back.
    fn come_back(&mut self, i: usize, chats: &[ConversationId]) -> Vec<MessageId> {
        let phone = &self.phones[i];
        let mut own = Vec::new();
        for message in chats.iter().flat_map(|id| self.world.archived(phone, id)) {
            if message.recalled_by().is_some() {
                continue;
            }
            self.unsaid_before[i].remove(&message.id);
            if self.unsaid[i].remove(&message.id) {
                self.traceless.remove(&message.id);
                self.revived.insert(message.id.clone());
                own.push(message.id);
            } else if self.taken_back.contains(&message.id) {
                self.moved.insert(message.id);
            }
        }
        own
    }

    /// The server still had some of what was taken back before the user of
    /// phone `i` came to it, or the peer has it again and sent it once more.
    /// The phone shows that.
    fn find_again(&mut self, i: usize) {
        for chat in self.phones[i].chats() {
            for message in self.world.archived(&self.phones[i], &chat.id) {
                let was_there = self.unsaid_before[i].get(&message.id) == Some(&true);
                // There is no doubt about one whose key the peer's phone sent
                // with a later one.
                let is_again = was_there || message.marks().doubt.is_some() || self.revived.contains(&message.id);
                if message.recalled_by().is_some() || !is_again {
                    continue;
                }
                if self.unsaid_before[i].remove(&message.id).is_some() {
                    self.unsaid[i].remove(&message.id);
                    self.revived.insert(message.id);
                } else if self.taken_back.contains(&message.id) && !self.unsaid[i].contains(&message.id) {
                    self.moved.insert(message.id);
                }
            }
        }
    }

    /// Those that phone `i` has not only from the server.
    fn known_messages(&mut self, i: usize, chats: &[ConversationId]) -> BTreeSet<MessageId> {
        let mut kept = self.kept_messages(i, chats);
        for message in chats.iter().flat_map(|id| self.world.archived(&self.phones[i], id)) {
            if message.marks().doubt.is_some() {
                kept.remove(&message.id);
            }
        }
        kept
    }

    /// The messages that phone `i` has in `chats`, and the notes of requests:
    /// they are messages as soon as the phone knows that both joined.
    fn kept_messages(&mut self, i: usize, chats: &[ConversationId]) -> BTreeSet<MessageId> {
        let phone = &self.phones[i];
        let shown = phone.chats().into_iter().filter(|chat| chats.contains(&chat.id));
        let notes = shown.filter_map(|chat| chat.request?.note).map(|note| note.id);
        let messages = chats.iter().flat_map(|id| self.world.archived(phone, id));
        notes.chain(messages.map(|message| message.id)).collect()
    }

    /// The copies that the server ever took from the phones of user `i`.
    fn copies_of(&self, i: usize) -> Vec<Copy> {
        let mut copies = self.old_copies[i].clone();
        for room in self.asked.keys().map(room_of) {
            let taken = self.phones[i].network.copies_in(&room).into_iter();
            copies.extend(taken.map(|(message, event)| Copy {
                room: room.clone(),
                message,
                event,
            }));
        }
        copies
    }

    /// The messages of which the server still has a copy that says something.
    fn on_server(&mut self) -> BTreeSet<MessageId> {
        let copies: Vec<_> = (0..PEOPLE.len()).flat_map(|i| self.copies_of(i)).collect();
        let clients: Vec<_> = self.phones.iter().map(Phone::client).collect();
        self.world.call(async move {
            let mut there = BTreeSet::new();
            for Copy { room, message, event } in copies {
                for client in &clients {
                    if client.event(&room, &event).await.is_ok() {
                        there.insert(message.clone());
                    }
                }
            }
            there
        })
    }

    /// What phone `i` has not heard of by now, it may never hear of.
    fn miss_copies(&mut self, i: usize) {
        let unknown = self.copies_of(i).into_iter().map(|copy| copy.event);
        let unknown = unknown.filter(|event| !self.known_copies.contains(event));
        self.missed_copies.extend(unknown);
    }

    /// The last impostor of account `i` writes to everyone that it has a
    /// chat with, says that it got everything, that the last message of the
    /// account was taken back and what its settings are, wants a channel, asks
    /// when the app opens and nudges. The server deletes what it has of the account.
    fn forge(&mut self, i: usize) {
        let user = self.user(i);
        let Some(which) = self.impostors.iter().rposition(|impostor| impostor.user == user) else {
            return;
        };
        for chat in self.phones[i].chats() {
            self.written += 1;
            let text = format!("forged {}", self.written);
            self.forged.insert(text.clone(), which);
            let of_user = self.sent.values().filter(|sent| sent.by == i && sent.chat == chat.id);
            let last = of_user.map(|sent| sent.id.clone()).max();
            self.forged_recalls.extend(last.iter().map(|id| (id.clone(), which)));
            let copies = self.phones[i].network.copies_in(&room_of(&chat.id));
            let (to, number) = (&self.phones[self.place(peer_of(&chat))], self.written);
            let (offer, clock) = (
                raw_offer(&self.world, number as u64),
                Arc::new(self.world.clock.clone()),
            );
            let (master_key, phone) = (self.world.master_key(peer_of(&chat)), to.target());
            let (device, room, peer) = (
                self.impostors[which].device.clone(),
                room_of(&chat.id),
                peer_of(&chat).clone(),
            );
            self.world.call(async move {
                let rule = KeyRule::Direct {
                    peer,
                    master_key: master_key.clone(),
                };
                // The server lets it do what the account may do.
                if device.set_key_rule(&room, rule).await.is_err() {
                    return;
                }
                let far = 1_u64 << 50;
                let dm = json!({
                    "v": 1,
                    "id": format!("0193c6b8-5c00-7000-8000-{number:012}"),
                    "seq": 1,
                    "epoch": far,
                    "clock": 1,
                });
                let message = json!({ "msgtype": "m.text", "body": text, "org.usir.dm": dm });
                let _ = device.send_message(&room, MSG, message).await;
                let _ = device.nudge(&room).await;
                let receipt = json!({
                    "v": 1, "room_id": room, "epoch": far, "acked_seq": 1, "gaps": [], "max_seq": 1,
                });
                let policy = json!({
                    "v": 1, "room_id": room, "never_server": false, "hide_ip": false, "clock": 1_u64 << 41,
                });
                let recall = last.map(|message| {
                    let recall = json!({
                        "v": 1, "room_id": room, "message_id": message, "seq": 2, "epoch": far, "clock": 1,
                    });
                    (RECALL, recall)
                });
                let phone = [phone];
                for (kind, content) in [(RECEIPT, receipt), (POLICY, policy)].into_iter().chain(recall) {
                    let _ = device.send_to_device(kind, &phone, &master_key, content).await;
                }
                for (_, event) in copies {
                    let _ = device.redact(&room, &event).await;
                }
                let signaling = MatrixSignaling::new(device, clock, SignalingConfig::default());
                for body in [offer, SignalBody::Watch, SignalBody::Online] {
                    let _ = signaling.send(&phone, &master_key, &room, body).await;
                }
            });
        }
    }

    fn release(&mut self) {
        for gate in std::mem::take(&mut self.gates) {
            gate.open();
        }
        self.world.run();
    }

    fn sync_all(&mut self) {
        let phones: Vec<_> = self.phones.iter().zip(self.full).collect();
        let phones: Vec<_> = phones.into_iter().filter(|(_, full)| !full).map(|(p, _)| p).collect();
        self.world.sync_all(&phones);
    }

    fn confirm(&mut self, i: usize, j: usize) {
        let user = self.user(j);
        let (identity, of) = (self.phones[i].identity.clone(), user.clone());
        let check = self.world.call(async move { identity.last_check(&of).await.unwrap() });
        let Some(master_key) = check.and_then(|check| check.master_key) else {
            return;
        };
        if let Some(trusted) = self.trusted.get_mut(&(i, user.clone())) {
            trusted.insert(master_key);
        }
        self.world.confirm(&self.phones[i], &user);
    }

    /// What holds at any time.
    fn check(&mut self) {
        for i in 0..PEOPLE.len() {
            let found = self.world.found(&self.phones[i]);
            let before = std::mem::replace(&mut self.found[i], found);
            // The user may have wanted to hear from the peer until the answer
            // came, which was there already.
            let new = |chat: &ChatView| self.found[i].contains(&chat.id) && !before.contains(&chat.id);
            let wanted = self.phones[i]
                .chats()
                .into_iter()
                .filter(|chat| new(chat) && !is_doubtful(chat));
            self.were_wanted[i].extend(wanted.filter_map(|chat| chat.peer));
            assert!(
                self.found[i].is_empty() || self.moved_on[i].is_some(),
                "{} had its chats",
                self.user(i)
            );
            self.find_again(i);
        }
        self.check_requests();
        for (i, phone) in self.phones.iter().enumerate() {
            self.world.check_list(phone);
            let chats = phone.chats();
            for chat in &chats {
                match chat.state {
                    ChatState::Requested => {
                        let asked = *self.asked.entry(chat.id.clone()).or_insert(i);
                        assert_eq!(asked, i, "{} asked and was asked", phone.user);
                        let replaced = phone.network.replacements();
                        self.asked_after.entry(chat.id.clone()).or_insert(replaced);
                        let request = chat.request.as_ref().expect("it waits");
                        let Some(Note { id, text, .. }) = request.note.clone() else {
                            assert!(self.found[i].contains(&chat.id), "each has a note");
                            continue;
                        };
                        self.texts.insert(id.clone(), text.clone());
                        self.notes.insert(id.clone());
                        let chat = chat.id.clone();
                        self.sent.insert(text, Sent { by: i, chat, id });
                    }
                    ChatState::Active => assert!(self.accepted.contains(&chat.id), "nobody accepted {}", chat.id),
                    ChatState::Incoming => {
                        let new = !self.incoming[i].contains(&chat.id);
                        assert!(!(new && chat.blocked), "{} asked although blocked", peer_of(chat));
                    }
                    ChatState::Declined | ChatState::PeerLeft => {}
                }
            }
            let incoming = chats.into_iter().filter(|chat| chat.state == ChatState::Incoming);
            self.incoming[i].extend(incoming.map(|chat| chat.id));
        }
        (0..PEOPLE.len()).for_each(|i| self.check_posted_files(i));
        (0..PEOPLE.len()).for_each(|i| self.check_file_contents(i));
        for i in 0..PEOPLE.len() {
            self.check_posts(i);
            self.check_signals(i);
            self.check_notices(i);
            self.check_choices(i);
            for chat in self.phones[i].chats() {
                self.check_messages(i, &chat);
                self.check_file_states(i, &chat);
            }
            self.check_followed(i);
            self.check_followed_files(i);
            self.check_unsaid(i);
        }
        self.check_traceless();
    }

    /// What the users see of requests through the community, and what the
    /// phones answer by themselves.
    fn check_requests(&mut self) {
        for chat in self.phones.iter().flat_map(Phone::chats) {
            let names = chat.request.is_some_and(|request| request.source.is_some());
            if chat.state == ChatState::Requested && names {
                self.through.insert(chat.id);
            }
        }
        for i in 0..PEOPLE.len() {
            let wanted = self.setting(i, COMMUNITY_REQUESTS).unwrap_or(true);
            for chat in self.phones[i].chats() {
                let peer = self.place(peer_of(&chat));
                let through = self.through.contains(&chat.id);
                let are_members = i.max(peer) < MEMBERS;
                match chat.state {
                    ChatState::Incoming => {
                        let named = chat.request.expect("the request").source;
                        let expected = (through && are_members).then(|| self.community.clone());
                        assert_eq!(named, expected, "{}", chat.id);
                        let new = !self.incoming[i].contains(&chat.id);
                        assert!(!(new && through) || wanted, "{} is not to show", chat.id);
                    }
                    ChatState::Declined if self.lost_there[i].contains(&chat.id) => {}
                    ChatState::Declined if !self.incoming[peer].contains(&chat.id) => {
                        assert!(
                            through && are_members && self.unwanted[peer],
                            "nobody declined {}",
                            chat.id
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    /// What phone `i` has for a setting.
    fn setting(&mut self, i: usize, key: &'static str) -> Option<bool> {
        let disk = self.phones[i].disk.clone();
        let setting = self.world.call(async move { disk.setting(key).await.unwrap() });
        setting.map(|value| value == true)
    }

    /// Nothing went to the server since the last time that was to stay off
    /// it.
    fn check_posts(&self, i: usize) {
        let phone = &self.phones[i];
        let let_through = phone.disk.take_let_through();
        for (room, message) in phone.network.take_posts() {
            let id = ConversationId::new(format!("dm/{room}"));
            let may = match let_through.get(&id) {
                Some(Lets::Everything) => true,
                Some(Lets::Exceptions) => self.allowed[i].contains_key(&message),
                Some(Lets::Nothing) | None => false,
            };
            assert!(may, "{} posts {message} in {room}", phone.user);
            assert!(!phone.suspended, "{} posts {message} while suspended", phone.user);
            let taken_back = self.unsaid[i].contains(&message);
            assert!(!taken_back, "{} posts {message}, which was taken back", phone.user);
        }
    }

    /// Nothing is left on phone `i` of what was taken back. Notes which
    /// copies of its messages the phone knows of.
    fn check_unsaid(&mut self, i: usize) {
        let mut unknown = self.copies_of(i);
        unknown.retain(|copy| !self.known_copies.contains(&copy.event));
        if unknown.is_empty() && self.unsaid[i].is_empty() {
            return;
        }
        let kept = self.world.everything(&self.phones[i]);
        for id in &self.unsaid[i] {
            let text = &self.texts[id];
            let kept = kept.contains(&format!("\"{text}\""));
            assert!(!kept, "{} still has {text:?}", self.phones[i].user);
        }
        let known = unknown.into_iter().map(|copy| copy.event);
        self.known_copies
            .extend(known.filter(|event| kept.contains(event.as_str())));
        if self.expires[i] {
            self.miss_copies(i);
        }
    }

    /// What went away without a trace went nowhere, and does not later.
    fn check_traceless(&self) {
        for id in &self.traceless {
            let writer = self.sent[&self.texts[id]].by;
            let copied = self.copies_of(writer).iter().any(|copy| copy.message == *id);
            let others = (0..PEOPLE.len()).filter(|i| *i != writer);
            let known = others.into_iter().any(|i| self.had[i].contains(id));
            assert!(!copied && !known, "{id} left the phone of its writer");
        }
    }

    /// The server keeps away from each user whom the phone blocks, and nobody
    /// else. Whom they blocked on the phone before, this one blocks as well if
    /// the server knew.
    fn check_blocks(&mut self) {
        for i in 0..PEOPLE.len() {
            let blocked = self.world.blocked(&self.phones[i]);
            let kept_away = self.world.ignore_list(&self.phones[i]).unwrap_or_default();
            assert_eq!(kept_away, blocked, "{}", self.phones[i].user);
            let before = &self.still_blocked[i];
            assert!(before.is_subset(&blocked), "{before:?} are not all in {blocked:?}");
            let known = blocked.iter().all(|user| self.blocked.contains(&(i, self.place(user))));
            assert!(known, "{} did not block all of {blocked:?}", self.phones[i].user);
        }
    }

    /// Every chat of a phone goes by its own choice or by the default.
    fn check_choices(&mut self, i: usize) {
        let [never_server, hide_ip] = [NEVER_SERVER, HIDE_IP].map(|key| self.setting(i, key) == Some(true));
        for chat in self.phones[i].chats() {
            let settings = &chat.settings;
            let on = [settings.never_server_on, settings.hide_ip_on];
            let chosen = [
                settings.never_server.unwrap_or(never_server),
                settings.hide_ip.unwrap_or(hide_ip),
            ];
            assert_eq!(on, chosen, "{} in {}", self.phones[i].user, chat.id);
        }
    }

    /// The app heard of every change of the messages that it follows.
    fn check_followed(&mut self, i: usize) {
        let Some((id, followed)) = self.followed[i].as_mut() else {
            return;
        };
        let mut now = self.world.follow(&self.phones[i], id);
        assert_eq!(followed.is_over(), now.is_over(), "{id}");
        if !now.is_over() {
            assert_eq!(followed.messages(), now.messages(), "{id}");
        }
    }

    /// Nobody heard of this phone since the last time who was not to, nor its
    /// address.
    fn check_signals(&mut self, i: usize) {
        let phone = &self.phones[i];
        let chats = phone.chats();
        let hidden = |chat: &&ChatView| chat.settings.hide_ip_on;
        let hidden: BTreeSet<_> = chats.iter().filter(hidden).map(|chat| chat.id.clone()).collect();
        let blocked = chats.into_iter().filter(|chat| chat.blocked);
        let blocked = blocked.map(|chat| chat.id).collect();
        let were_blocked = std::mem::replace(&mut self.were_blocked[i], blocked);
        for (kind, content) in phone.network.take_to_devices() {
            let speaks = kind == REQUEST || kind.starts_with("org.usir.p2p.");
            assert!(
                !(speaks && phone.suspended),
                "{} sends {kind} while suspended",
                phone.user
            );
            if kind == RECALL {
                let id = MessageId::new(content["message_id"].as_str().unwrap());
                let sent = &self.sent[&self.texts[&id]];
                assert_eq!(
                    (sent.by, room_of(&sent.chat).as_str()),
                    (i, content["room_id"].as_str().unwrap())
                );
                assert!(self.taken_back.contains(&id) && !self.traceless.contains(&id));
            }
            let Some(kind) = kind.strip_prefix("org.usir.p2p.") else {
                continue;
            };
            let id = ConversationId::new(format!("dm/{}", content["room_id"].as_str().unwrap()));
            assert!(self.accepted.contains(&id), "{} sends {kind} for {id}", phone.user);
            // The one that says goodbye goes when the user blocks the account.
            let still_blocked = were_blocked.contains(&id) && self.were_blocked[i].contains(&id);
            assert!(!still_blocked, "{} sends {kind} to a blocked account", phone.user);
            let candidates = content["candidates"].as_array().into_iter().flatten();
            for candidate in candidates.filter(|_| hidden.contains(&id)) {
                let candidate = candidate.as_str().unwrap();
                assert!(candidate.contains(" typ relay "), "{} shows its address", phone.user);
            }
        }
    }

    /// Nobody heard since the last time that the account of phone `i` has
    /// another key who was not to.
    fn check_notices(&mut self, i: usize) {
        let phone = &self.phones[i];
        let mut wanted = wanted_peers(phone);
        let were_wanted = std::mem::take(&mut self.were_wanted[i]);
        let notices = phone.network.take_notices();
        for Notice { to, .. } in &notices {
            // An app shows less than its engine knows when there was no room
            // to write it down.
            let may = were_wanted.contains(to) || wanted.contains(to) || self.was_full[i];
            assert!(may, "{} tells {to} of its new key", phone.user);
        }
        if !self.gates.is_empty() {
            // One of them may be on its way to its peer, and hang.
            wanted.extend(were_wanted);
        }
        self.were_wanted[i] = wanted;
        self.told_nobody[i] = notices.is_empty();
        self.notices[i].extend(notices);
    }

    /// Everybody whom the user of phone `i` wants to hear from knows that the
    /// account has another key, and is not told again.
    fn check_told(&self, i: usize) {
        let phone = &self.phones[i];
        let replaced = phone.network.replacements();
        for chat in phone.chats() {
            if !matches!(chat.state, ChatState::Requested | ChatState::Active) {
                continue;
            }
            let peer = peer_of(&chat);
            let has_asked = self.asked[&chat.id] == i && self.asked_after[&chat.id] == replaced;
            let mut last = self.notices[i].iter().filter(|notice| notice.rotations == replaced);
            let is_told = last.any(|notice| notice.to == *peer && notice.is_taken());
            assert!(
                replaced == 0 || has_asked || is_told,
                "{} did not tell {peer} of its new key",
                phone.user
            );
        }
        assert!(self.told_nobody[i], "{} tells of its new key again", phone.user);
    }

    /// What holds of the channels when nothing has happened for a moment.
    fn check_channels(&self) {
        for (i, phone) in self.phones.iter().enumerate() {
            let open = !self.world.channels(phone).is_empty();
            assert!(!open || self.shown[i], "the app of {} is not open", phone.user);
            assert!(!open || !phone.suspended, "{} is suspended", phone.user);
            let chats = phone.chats().into_iter();
            // Who hides the address does so in every chat with that person.
            for chat in chats.filter(|chat| chat.state == ChatState::Active && chat.settings.hide_ip_on) {
                let peer = &self.phones[self.place(peer_of(&chat))];
                for channel in self.world.channels_between(phone, peer) {
                    let kind = channel.connection_kind();
                    assert_eq!(kind, ConnectionKind::Relayed, "{} shows its address", phone.user);
                }
            }
        }
    }

    /// Once nothing has happened for days, only what the two sides chose
    /// keeps a message on its phone.
    fn check_waiting(&mut self) {
        for i in 0..PEOPLE.len() {
            for chat in self.phones[i].chats() {
                let mut followed = self.world.follow(&self.phones[i], &chat.id);
                let (own, peer) = (chat.settings.never_server_on, chat.settings.peer_never_server);
                for message in followed.messages() {
                    let allowed = self.allowed[i].get(&message.id) == Some(&true);
                    let fits = match &message.progress {
                        Progress::Sent | Progress::NotReceived => true,
                        Progress::Waits(WaitsFor::PeerToAsk) => self.is_for_the_peer_to_ask(i, &chat, &message.id),
                        // The server takes every file again.
                        Progress::Leaving | Progress::Waits(WaitsFor::LargeFile) => false,
                        Progress::AsksForServer | Progress::Waits(WaitsFor::MyChoice) => {
                            own && peer == Some(false) && !allowed
                        }
                        Progress::Waits(WaitsFor::PeerChoice) => !own && peer == Some(true),
                        Progress::Waits(WaitsFor::BothChoices) => own && peer == Some(true),
                        Progress::Waits(WaitsFor::PeerChoiceUnknown) => peer.is_none(),
                        Progress::Waits(WaitsFor::FromBackup) => self.held[i].contains_key(&message.id),
                        // The user has not confirmed the peer yet.
                        Progress::Waits(WaitsFor::PeerIdentity) => chat.alerts.contains(&ChatAlert::PeerUnconfirmed),
                        Progress::Waits(WaitsFor::Network) => false,
                        Progress::Failed(error) => match &*error.code {
                            codes::PEER_BLOCKED => chat.blocked,
                            codes::WRONG_STATE => chat.state != ChatState::Active,
                            codes::FILE_TOO_LARGE => self.has_too_large_a_file(i, &chat, &message.id),
                            // Its file is not here.
                            _ => error.kind == ErrorKind::NotFound && self.known.is_left_behind(&message.id),
                        },
                    };
                    assert!(fits, "{message:?} of {} in {chat:?}", self.phones[i].user);
                }
            }
        }
    }

    /// Whether a message may be from before the user of phone `i` came to it:
    /// for a server whose clock is ahead, of a phone with one that is, too.
    fn is_from_before(&self, i: usize, message: &MessageRecord) -> bool {
        let lead = DeliveryConfig::default().max_clock_lead;
        self.moved_on[i].is_some_and(|at| message.timestamp <= at.saturating_add(2 * lead))
    }

    /// What holds of the messages of a chat at any time.
    fn check_messages(&mut self, i: usize, chat: &ChatView) {
        let peer = self.place(peer_of(chat));
        let phone = &self.phones[i];
        let messages = self.world.archived(phone, &chat.id);
        let read = self.read[i].get(&chat.id).cloned();
        if let Some(read) = read.unwrap_or(Some(BTreeSet::new())) {
            // What the peer took back does not count, nor what nobody vouches
            // for.
            let counts = |message: &MessageRecord| {
                let stands = message.recalled_by().is_none() && message.marks().doubt.is_none();
                stands && message.sender == *peer_of(chat)
            };
            let is_new = |message: &MessageRecord| !read.contains(&message.id) && !self.notes.contains(&message.id);
            let new = messages.iter().filter(|message| counts(message) && is_new(message));
            let new: Vec<_> = new.collect();
            // The user wrote the note of the request, or saw it before they
            // answered.
            let note = messages.iter().filter(|message| self.notes.contains(&message.id));
            let read_to = self.read_to[i].get(&chat.id).cloned().max(note.map(place_of).max());
            let unsure_to = self.unsure_to[i].get(&chat.id);
            let is_passed = |message: &&&MessageRecord| {
                let (is_from_before, place) = (self.before_import[i].contains(&message.id), place_of(message));
                unsure_to >= Some(&place) || (is_from_before && read_to >= Some(place))
            };
            let least = new.iter().filter(|message| !is_passed(message)).count();
            let (unread, most) = (self.world.unread(phone, &chat.id) as usize, new.len());
            assert!(
                (least..=most).contains(&unread),
                "{} in {}: {unread} unread instead of {least} to {most}",
                phone.user,
                chat.id
            );
        }
        self.had[i].extend(messages.iter().map(|message| message.id.clone()));
        let there = self.kept_messages(peer, std::slice::from_ref(&chat.id));
        let there_at_all = self.phones[peer].state(&chat.id).is_some();
        let phone = &self.phones[i];
        let trusted = self.trusted.get(&(i, peer_of(chat).clone()));
        let trusts = |which: &Impostor| trusted.is_some_and(|trusted| trusted.contains(&which.master_key));
        let mut own = BTreeSet::new();
        let mut on_their_way = Vec::new();
        for message in &messages {
            let is_from_server = message.marks().doubt.is_some();
            assert!(
                !is_from_server || self.is_from_before(i, message),
                "{} takes a message for one from before",
                self.phones[i].user
            );
            if message.recalled_by().is_some() {
                body_of(message);
                let sent = &self.sent[&self.texts[&message.id]];
                assert_eq!((&sent.chat, &self.phones[sent.by].user), (&chat.id, &message.sender));
                let mut forged = self.forged_recalls.iter().filter(|(id, _)| *id == message.id);
                let by_impostor = sent.by != i && forged.any(|(_, which)| trusts(&self.impostors[*which]));
                assert!(
                    self.taken_back.contains(&message.id) || by_impostor,
                    "{} believes that {} was taken back",
                    phone.user,
                    message.id
                );
                own.extend((sent.by == i).then_some(&message.id));
                self.unsaid[i].insert(message.id.clone());
                continue;
            }
            let text = body_of(message);
            if let Some(which) = self.forged.get(&text) {
                let impostor = &self.impostors[*which];
                assert!(
                    is_from_server || trusts(impostor),
                    "{} shows what an impostor wrote",
                    phone.user
                );
                assert_eq!(message.sender, impostor.user);
                continue;
            }
            let sent = self.sent.get(&text).expect("somebody wrote it");
            assert_eq!((&sent.chat, &sent.id), (&chat.id, &message.id), "{text}");
            assert_eq!(self.phones[sent.by].user, message.sender, "{text}");
            if sent.by == i {
                own.insert(&message.id);
                let status = self.world.outgoing(phone, &chat.id, &message.id);
                if self.held[i].get(&message.id) == Some(&true) {
                    // The peer can hear that it was taken back on the phone
                    // before this one.
                    let theirs = self.world.archived(&self.phones[peer], &chat.id).into_iter();
                    let mut theirs = theirs.filter(|theirs| theirs.recalled_by().is_none());
                    let waits =
                        status.state == OutgoingState::FromBackup && !theirs.any(|theirs| theirs.id == message.id);
                    assert!(waits, "{} sends {text:?} without being asked", phone.user);
                }
                if is_from_server {
                    // Whether the peer has it, nobody can say.
                    assert_eq!(status, through_server(OutgoingState::Sent), "{text}");
                } else if status.state != OutgoingState::Delivered {
                    on_their_way.push((message.id.clone(), status.clone()));
                }
                let kept = there.contains(&message.id) && self.known.can_be_confirmed(peer, &message.id);
                let kept = kept || !there_at_all || self.gone.contains(&message.id);
                assert!(
                    status.state != OutgoingState::Delivered || kept || self.impostors.iter().any(trusts),
                    "{} takes {text:?} for delivered",
                    phone.user
                );
            }
        }
        let has_begun = matches!(chat.state, ChatState::Active | ChatState::PeerLeft);
        for sent in self.sent.values().filter(|sent| sent.by == i && sent.chat == chat.id) {
            if !has_begun {
                assert!(self.notes.contains(&sent.id) && messages.is_empty());
                continue;
            }
            let lost = [&self.gone, &self.traceless].iter().any(|lost| lost.contains(&sent.id));
            assert!(
                own.contains(&sent.id) || lost,
                "{} lost a message of its own",
                phone.user
            );
        }
        self.check_lines(i, chat);
        let own = self.phones[i].user.clone();
        let own = messages.iter().filter(|message| message.sender == own);
        for message in own.filter(|message| message.recalled_by().is_none()) {
            let status = self.world.outgoing(&self.phones[i], &chat.id, &message.id);
            self.check_own_files(i, chat, &message.id, &status);
        }
        if !self.was_full[i] {
            self.check_progress(i, chat, on_their_way);
        }
    }

    /// A chat that began says so before everything but the note of the
    /// request, and one that is over says so behind everything. A new phone
    /// that does not know the note yet puts a message where the clock of its
    /// writer has it, and leaves it there when a backup brings the note.
    fn check_lines(&mut self, i: usize, chat: &ChatView) {
        let timeline = self.world.timeline(&self.phones[i], &chat.id);
        let places = |note: TimelineNote| -> Vec<usize> {
            let lines = timeline.iter().enumerate();
            lines
                .filter_map(|(place, record)| (record.note().as_ref() == Some(&note)).then_some(place))
                .collect()
        };
        let (started, over) = (places(TimelineNote::ChatStarted), places(TimelineNote::PeerLeft));
        // A phone that found the chat may have come after that.
        let is_found = self.found[i].contains(&chat.id);
        let has_begun = started.len() == 1 || (is_found && started.is_empty());
        let fits = match chat.state {
            ChatState::Active => has_begun && over.is_empty(),
            ChatState::PeerLeft if is_found && over.is_empty() => has_begun,
            ChatState::PeerLeft => has_begun && over == [timeline.len() - 1],
            _ => timeline.is_empty(),
        };
        let mut before = timeline.iter().take(started.first().copied().unwrap_or_default());
        let came_first = |record: &MessageRecord| self.before_import[i].contains(&record.id);
        assert!(
            fits && before.all(|record| self.notes.contains(&record.id) || came_first(record)),
            "{} shows of {chat:?}: {timeline:?}",
            self.phones[i].user
        );
        assert!(places(TimelineNote::ServerBlocked).is_empty());
    }

    /// What the app says of the messages that have not arrived is what the
    /// archive says.
    fn check_progress(&mut self, i: usize, chat: &ChatView, mut expected: Vec<(MessageId, OutgoingStatus)>) {
        let mut followed = self.world.follow(&self.phones[i], &chat.id);
        let is = |id: &MessageId, state: OutgoingState| {
            let status = expected.iter().find(|(message, _)| message == id);
            status.is_some_and(|(_, status)| status.state == state)
        };
        let states = followed.messages().iter().map(|message| {
            let state = match message.progress {
                Progress::Sent => OutgoingState::Sent,
                Progress::NotReceived => OutgoingState::NotReceived,
                Progress::Waits(WaitsFor::FromBackup) => OutgoingState::FromBackup,
                Progress::Failed(_) if is(&message.id, OutgoingState::FromBackup) => OutgoingState::FromBackup,
                Progress::Leaving if is(&message.id, OutgoingState::Transferring) => OutgoingState::Transferring,
                Progress::Waits(WaitsFor::PeerToAsk) => {
                    let fits = self.is_for_the_peer_to_ask(i, chat, &message.id);
                    assert!(fits, "{message:?} of {}", self.phones[i].user);
                    OutgoingState::Transferring
                }
                _ => OutgoingState::Pending,
            };
            (message.id.clone(), status_of(state, message.paths.clone()))
        });
        let mut states: Vec<_> = states.collect();
        // Those of an older epoch come first here.
        for list in [&mut states, &mut expected] {
            list.sort_by(|(a, _), (b, _)| a.cmp(b));
        }
        assert_eq!(states, expected, "{} in {}", self.phones[i].user, chat.id);
    }

    /// What holds at any time however the server lies about identities.
    fn check_identities(&mut self) {
        for (i, phone) in self.phones.iter().enumerate() {
            // An account that only asked has no hold on the user yet.
            let chats = phone.chats().into_iter();
            for chat in chats.filter(|chat| chat.state != ChatState::Incoming) {
                let Some(registered) = self.world.registered(phone, &chat.id) else {
                    continue;
                };
                let first = || [registered.clone()].into();
                let trusted = self.trusted.entry((i, peer_of(&chat).clone())).or_insert_with(first);
                assert!(trusted.contains(&registered), "{} belongs to an impostor", chat.id);
                if let Some(KeyRule::Direct { master_key, .. }) = phone.network.key_rule(&room_of(&chat.id)) {
                    assert!(
                        trusted.contains(&master_key),
                        "the keys of {} go to an impostor",
                        chat.id
                    );
                }
            }
        }
        for impostor in &self.impostors {
            let device = impostor.device.clone();
            let items = self
                .world
                .call(async move { device.sync_once(Duration::ZERO).await.unwrap() });
            for item in items {
                let (what, sender) = match item {
                    SyncItem::ToDevice(event) => (event.event_type, event.sender),
                    SyncItem::Timeline(event) => {
                        let reads = matches!(event.encryption, EventEncryption::Decrypted { .. });
                        let own = event.content["body"]
                            .as_str()
                            .is_some_and(|text| self.forged.contains_key(text));
                        if !reads || own {
                            continue;
                        }
                        (event.event_type, event.sender)
                    }
                    _ => continue,
                };
                if sender == impostor.user {
                    // Whom an account trusts as its own devices is not up to
                    // the engine.
                    continue;
                }
                let from = self.phones.iter().position(|phone| phone.user == sender).unwrap();
                let trusted = self.trusted.get(&(from, impostor.user.clone()));
                assert!(
                    trusted.is_some_and(|trusted| trusted.contains(&impostor.master_key)),
                    "an impostor of {} reads {what} of {sender}",
                    impostor.user
                );
            }
        }
    }

    /// Everything works again, and the users do again what failed.
    fn heal(&mut self) {
        self.release();
        self.heal_files();
        for i in 0..PEOPLE.len() {
            self.suspend(i, false, true);
            self.full[i] = false;
            let phone = &self.phones[i];
            phone.disk.set_full(false);
            phone.disk.archive.make_room();
            phone.network.clear_faults();
            phone.network.bring_keys();
            phone.network.expire_messages(false);
            self.expires[i] = false;
            self.world.set_online(phone, true);
            // Those that wait for an answer show now.
            self.world.set_default(phone, COMMUNITY_REQUESTS, true);
            self.unlock(i);
        }
        self.look_back();
        self.rest();
        self.check_blocks();
        for i in 0..PEOPLE.len() {
            for user in self.phones.iter().map(|phone| phone.user.clone()).collect::<Vec<_>>() {
                self.still_blocked[i].remove(&user);
                self.world.unblock(&self.phones[i], &user).unwrap();
            }
        }
        // They hear of a new key now, also when the chat turns out to be over.
        self.check();
        self.rest();
        self.check_blocks();
        self.check_past();
        // A phone finds nothing out about an account that is blocked.
        for i in 0..PEOPLE.len() {
            for chat in self.phones[i].chats() {
                if chat.alerts.contains(&ChatAlert::PeerUnconfirmed) {
                    // The page where the user confirms an account checks it.
                    self.world.check_elsewhere(&self.phones[i], peer_of(&chat));
                    self.confirm(i, self.place(peer_of(&chat)));
                }
            }
        }
        self.rest();
        for i in 0..PEOPLE.len() {
            for chat in self.phones[i].chats() {
                if chat.state == ChatState::Incoming && self.accepted.contains(&chat.id) {
                    // The user may be in already, when only the answer to
                    // that got lost.
                    let [mine, _] = memberships(&mut self.world, &self.phones[i], &room_of(&chat.id), None);
                    let is_in = mine == Some(Membership::Join);
                    let accepted = self.world.accept(&self.phones[i], &chat.id);
                    // The account that asked lets nobody in any more.
                    let asker = self.place(peer_of(&chat));
                    let [there, _] = memberships(&mut self.world, &self.phones[asker], &room_of(&chat.id), None);
                    let is_gone = self.lacks_room(asker, &chat.id) || there != Some(Membership::Join);
                    assert_eq!(accepted.is_err(), is_gone && !is_in, "{}: {accepted:?}", chat.id);
                }
            }
        }
        self.rest();
        self.find_rooms();
        self.rest();
        self.check_settings();
        for i in 0..PEOPLE.len() {
            self.send_held(i);
        }
        self.meet();
        for i in 0..PEOPLE.len() {
            self.world.set_default(&self.phones[i], NEVER_SERVER, false);
            for chat in self.phones[i].chats() {
                self.world.set_never_server(&self.phones[i], &chat.id, None).unwrap();
            }
        }
        // What the server deleted goes again once the other one is heard of.
        let mut with_files = BTreeSet::new();
        for _ in 0..2 {
            for i in 0..PEOPLE.len() {
                for chat in self.active_chats(i) {
                    self.write(i, &chat);
                    with_files.extend(self.attach_an_image(i, &chat));
                }
            }
            self.rest();
            self.rest();
        }
        for i in 0..PEOPLE.len() {
            for chat in self.active_chats(i) {
                self.fetch_from_server(i, &chat, &with_files);
            }
        }
        self.check();
    }

    /// The phones are back in the rooms that their servers have lost, if there
    /// is a way back. Of an accepted request whose answer went with the room
    /// only the server hears, as soon as the peer's sends it something.
    fn find_rooms(&mut self) {
        for i in 0..PEOPLE.len() {
            for id in self.lost_there[i].clone() {
                let Some(chat) = self.phones[i].view(&id) else {
                    continue;
                };
                let (user, peer) = (self.user(i), self.place(peer_of(&chat)));
                let goes_on = self.phones[peer].state(&id) == Some(ChatState::Active);
                match chat.state {
                    ChatState::Active => assert!(!self.lacks_room(i, &id), "{user} is not back in {id}"),
                    ChatState::PeerLeft => assert!(!goes_on, "{user} gave {id} up"),
                    ChatState::Declined if goes_on => {
                        let via = self.user(peer).server_name().unwrap().to_owned();
                        let (client, room) = (self.phones[i].client(), room_of(&id));
                        self.world
                            .call(async move { client.join_via(&room, &[via]).await.unwrap() });
                    }
                    ChatState::Declined | ChatState::Requested | ChatState::Incoming => {}
                }
            }
        }
    }

    /// Every phone gets all keys that there are.
    fn look_back(&mut self) {
        self.sync_all();
        (0..PEOPLE.len()).for_each(|i| self.restore_keys(i));
        // Longer than anything waits before it is tried again.
        self.world.pass(Duration::from_secs(11 * 60));
        self.sync_all();
        self.check();
        self.check_past();
    }

    /// Every phone shows what the server has from before the user came to it,
    /// as far as its keys open it. What was in a chat whose peer the user
    /// blocks, it gets once they do not any more.
    fn check_past(&mut self) {
        for i in 0..PEOPLE.len() {
            let now = self.world.clock.now();
            let has_expired = |at: Timestamp| at.saturating_add(DeliveryConfig::default().server_retention) < now;
            let Some(moved_on) = self.moved_on[i].filter(|at| !has_expired(*at)) else {
                continue;
            };
            if self.refused[i] || self.was_full[i] {
                continue;
            }
            for chat in self.phones[i].chats() {
                let peer = self.place(peer_of(&chat));
                let has_begun = matches!(chat.state, ChatState::Active | ChatState::PeerLeft);
                let is_known = self.world.registered(&self.phones[i], &chat.id).is_some();
                if !has_begun || !is_known || chat.blocked {
                    continue;
                }
                let shown = self.kept_messages(i, std::slice::from_ref(&chat.id));
                let room = room_of(&chat.id);
                let copies = [i, peer].map(|i| self.copies_of(i)).concat();
                for copy in copies.into_iter().filter(|copy| copy.room == room) {
                    let (network, room) = (self.phones[i].network.clone(), room.clone());
                    let event = self.world.call(async move { network.event(&room, &copy.event).await });
                    let opens = |event: &RoomEvent| {
                        event.encryption != EventEncryption::UnableToDecrypt && event.origin_server_ts <= moved_on
                    };
                    assert!(
                        !event.is_ok_and(|event| opens(&event)) || shown.contains(&copy.message),
                        "{} lacks {}, which the server has",
                        self.phones[i].user,
                        self.texts[&copy.message]
                    );
                }
            }
        }
    }

    /// The user of phone `i` lets everything go that came with a backup file.
    fn send_held(&mut self, i: usize) {
        for chat in self.phones[i].chats() {
            let mut followed = self.world.follow(&self.phones[i], &chat.id);
            for message in followed.messages() {
                if message.progress == Progress::Waits(WaitsFor::FromBackup) {
                    self.held[i].remove(&message.id);
                    self.world.send_now(&self.phones[i], &chat.id, &message.id).unwrap();
                }
            }
        }
    }

    /// All users have the app open for as long as an offer may take to come.
    fn meet(&mut self) {
        self.world.p2p.set_config(FakeP2pConfig::default());
        for phone in &self.phones {
            self.world.set_relay(phone, true);
        }
        for (i, phone) in self.phones.iter().enumerate() {
            for other in &self.phones[i + 1..] {
                self.world
                    .p2p
                    .set_route(&phone.target(), &other.target(), FakeRoute::Open);
            }
            // A channel stays as it is for as long as it works.
            for link in self.world.channels(phone) {
                link.disconnect();
            }
            self.world.show_app(phone, true);
        }
        self.shown = [true; 3];
        for round in 0..50 {
            if round == 25 {
                self.meet_without_relays();
            }
            self.sync_all();
            self.world.pass(Duration::from_secs(10));
            if round % 10 == 5 {
                self.ask_for_all();
            }
        }
        self.check();
        self.check_channels();
        for phone in &self.phones {
            for channel in self.world.channels(phone) {
                let kind = channel.connection_kind();
                assert_eq!(kind, ConnectionKind::Direct, "nobody hides from {}", phone.user);
            }
        }
        for i in 0..PEOPLE.len() {
            for chat in self.phones[i].chats() {
                if chat.state == ChatState::Active {
                    self.check_talk(i, &chat);
                }
            }
        }
        self.open = Default::default();
        for phone in &self.phones {
            self.world.show_app(phone, false);
        }
        self.shown = [false; 3];
    }

    /// Relays do not take every file: nobody insists on them any more.
    fn meet_without_relays(&mut self) {
        self.check_channels();
        for phone in &self.phones {
            self.world.set_default(phone, HIDE_IP, false);
            for chat in phone.chats() {
                self.world.set_hide_ip(phone, &chat.id, None).unwrap();
            }
        }
    }

    /// Both sides of every chat know what the other one's settings are.
    fn check_settings(&self) {
        for phone in &self.phones {
            for chat in phone.chats() {
                let of_peer = self.phones[self.place(peer_of(&chat))].view(&chat.id);
                if let Some(of_peer) = of_peer.filter(|of_peer| of_peer.state == ChatState::Active) {
                    let on = of_peer.settings.never_server_on;
                    assert_eq!(
                        chat.settings.peer_never_server,
                        Some(on),
                        "{} of {}",
                        phone.user,
                        chat.id
                    );
                }
            }
        }
    }

    /// Longer than anything waits.
    fn rest(&mut self) {
        for _ in 0..2 {
            self.sync_all();
            self.world.pass(DAY + DAY / 24);
        }
        // The first sync after a break does not look for rooms that are gone.
        self.sync_all();
        self.sync_all();
        self.check();
        self.check_channels();
        self.check_waiting();
    }

    /// What the phones and the server have once everything worked for days.
    fn check_the_end(&mut self) {
        for call in &self.calls {
            let answer = call.answer().expect("the call ended");
            if let Err(error) = answer {
                let odd = [codes::PEER_UNAVAILABLE, codes::NOTE_UNCONFIRMED].contains(&error.code.as_str())
                    || (error.code != codes::NO_RELAY
                        && !error.is_suspended()
                        && matches!(error.kind, ErrorKind::Forbidden | ErrorKind::InvalidInput));
                assert!(!odd, "{error}");
            }
        }

        for (id, &asker) in &self.asked.clone() {
            let states: Vec<_> = self.phones.iter().map(|phone| phone.state(id)).collect();
            let of_others: Vec<_> = (0..PEOPLE.len())
                .filter(|&i| i != asker && states[i].is_some())
                .collect();
            assert!(of_others.len() < 2, "{id} shows for all three: {states:?}");
            let other = of_others.first().and_then(|&i| states[i]);
            let is_lost = self.lacks_room(asker, id);
            let other_lost = of_others.first().is_some_and(|&i| self.lost_there[i].contains(id));
            match (states[asker], other) {
                (None, None)
                | (Some(ChatState::Requested), Some(ChatState::Incoming))
                | (Some(ChatState::Active), Some(ChatState::Active))
                | (Some(ChatState::Declined | ChatState::PeerLeft), None)
                | (None, Some(ChatState::PeerLeft)) => {}
                (Some(ChatState::Requested), None) => {
                    let peer = self.phones[asker].view(id).unwrap().peer.unwrap();
                    let peer = self.phones.iter().position(|phone| phone.user == peer).unwrap();
                    let is_known = self.blocked.contains(&(peer, asker))
                        || self.found[asker].contains(id)
                        || self.lost_there[peer].contains(id);
                    assert!(is_known, "the request {id} got lost");
                }
                // Nobody lets the other one in any more, nor tells them.
                (None | Some(ChatState::Declined), Some(ChatState::Incoming)) if is_lost => {}
                // Their server knows of no request that this withdraws.
                (None, Some(ChatState::Incoming)) if other_lost => {}
                (Some(ChatState::Declined | ChatState::PeerLeft), Some(ChatState::PeerLeft))
                    if is_lost && other_lost => {}
                other => panic!("{id}: {other:?}"),
            }
        }

        for i in 0..PEOPLE.len() {
            self.check_told(i);
            self.check_copies(i);
            let wanted = self.setting(i, ACCEPT_NUDGES) != Some(false);
            let rules = self.world.server.push_rules_of(&self.user(i));
            assert_eq!(rules.len(), usize::from(wanted), "{} has {rules:?}", self.user(i));
            let chats = self.phones[i].chats();
            for chat in &chats {
                self.check_chat(i, chat);
                self.check_recalls(i, chat);
            }
            for id in self.asked.keys() {
                if !chats.iter().any(|chat| chat.id == *id) && !self.lost.contains(id) {
                    let [mine, _] = memberships(&mut self.world, &self.phones[i], &room_of(id), None);
                    let is_in = mine == Some(Membership::Join) && !self.lacks_room(i, id);
                    assert!(!is_in, "{id} is gone but not left");
                }
            }
            for key in self.world.kept(&self.phones[i], "") {
                // No request comes for a room that the requester's phone
                // did not keep.
                let (kind, rest) = key.split_once('/').unwrap();
                let rest = rest.strip_prefix("dm/").unwrap_or(rest);
                let room = rest.split_once('/').map_or(rest, |(room, _)| room);
                let id = ConversationId::new(format!("dm/{room}"));
                let expected = match kind {
                    "delivery" | "in" | "out" => chats.iter().any(|chat| chat.id == id),
                    "invite" => self.asked.get(&id).is_none_or(|&asker| {
                        self.lost.contains(&id) || self.found[asker].contains(&id) || self.lacks_room(asker, &id)
                    }),
                    // A copy that came once the request was answered or
                    // withdrawn, or the invitation came while its sender was
                    // blocked.
                    "request" => {
                        let asker = self.asked[&id];
                        self.phones[asker].state(&id) != Some(ChatState::Requested)
                            || self.blocked.contains(&(i, asker))
                    }
                    // A request is set aside until the user answers a later
                    // one, unless it is withdrawn. Nobody does that whose phone
                    // has found it again, and nobody can once a server has lost
                    // it.
                    "leaving" => {
                        let leaving = self.world.record(&self.phones[i], &key);
                        let can_stay = |&asker: &usize| {
                            let is_lost = self.lacks_room(asker, &id) || self.lacks_room(i, &id);
                            is_lost || self.found[asker].contains(&id)
                        };
                        leaving["unanswered"].is_string() && self.asked.get(&id).is_some_and(can_stay)
                    }
                    "known" => true,
                    _ => false,
                };
                assert!(expected, "{} still has {key}", self.phones[i].user);
            }
        }
        // The apps start anew for that.
        self.check_no_files_left();
    }

    /// Both sides of an active chat have all its messages, except those that
    /// went with a phone.
    fn check_talk(&mut self, i: usize, chat: &ChatView) {
        let sides = [i, self.place(peer_of(chat))].map(|i| {
            let mut messages = self.world.archived(&self.phones[i], &chat.id);
            messages.retain(|message| !self.gone.contains(&message.id) && !self.revived.contains(&message.id));
            // The phone of the writer sends again what no phone before had.
            let is_known = |message: &MessageRecord| message.marks().doubt.is_none();
            assert!(messages.iter().all(is_known), "{}", chat.id);
            messages.iter().map(body_of).collect::<Vec<_>>()
        });
        assert_eq!(sides[0], sides[1], "{}", chat.id);
        let excused = [&self.gone, &self.revived, &self.traceless];
        let count = self
            .sent
            .values()
            .filter(|sent| sent.chat == chat.id && !excused.iter().any(|some| some.contains(&sent.id)));
        assert_eq!(sides[0].len(), count.count(), "{}", chat.id);
        let own = self
            .sent
            .iter()
            .filter(|(_, sent)| sent.by == i && sent.chat == chat.id);
        let taken_back = &self.unsaid[i];
        for (text, sent) in own.filter(|(_, sent)| !self.gone.contains(&sent.id) && !taken_back.contains(&sent.id)) {
            let status = self.world.outgoing(&self.phones[i], &chat.id, &sent.id);
            assert_eq!(status.state, OutgoingState::Delivered, "{text}");
        }
        self.check_files_there(i, chat);
    }

    /// Phone `i` has nothing in a chat that the peer took back, even if the
    /// peer deleted the chat right after.
    fn check_recalls(&mut self, i: usize, chat: &ChatView) {
        let peer = self.place(peer_of(chat));
        let is_over = self.phones[peer].state(&chat.id) != Some(ChatState::Active);
        for message in self.world.archived(&self.phones[i], &chat.id) {
            if message.recalled_by().is_some() || !self.taken_back.contains(&message.id) {
                continue;
            }
            // Nobody tells again once the writer has the chat no longer.
            let missed = is_over && (self.moved.contains(&message.id) || self.blocked.contains(&(i, peer)));
            let excused = self.revived.contains(&message.id) || self.untold.contains(&message.id) || missed;
            assert!(excused, "{} still shows {}", self.phones[i].user, body_of(&message));
        }
    }

    /// The server has no copy left of what user `i` took back, nor the files.
    fn check_copies(&mut self, i: usize) {
        let mut gone = self.taken_back.clone();
        for copy in self.copies_of(i) {
            let given_up = [&self.gone, &self.revived]
                .iter()
                .any(|some| some.contains(&copy.message));
            if given_up || !self.taken_back.contains(&copy.message) {
                continue;
            }
            if self.copies_elsewhere.contains(&copy.event) {
                gone.remove(&copy.message);
                continue;
            }
            let id = ConversationId::new(format!("dm/{}", copy.room));
            let is_gone = self.phones[i].view(&id).is_none();
            let unknown = !self.known_copies.contains(&copy.event);
            let missed = is_gone || self.missed_copies.contains(&copy.event);
            if unknown && (missed || !self.can_read(i, &copy)) {
                gone.remove(&copy.message);
                continue;
            }
            for phone in &self.phones {
                let [mine, _] = memberships(&mut self.world, phone, &copy.room, None);
                if mine != Some(Membership::Join) {
                    continue;
                }
                let (client, room, event) = (phone.client(), copy.room.clone(), copy.event.clone());
                let found = self.world.call(async move { client.event(&room, &event).await });
                assert!(found.is_err(), "the server still has {}", self.texts[&copy.message]);
            }
        }
        for message in gone.iter().filter(|message| self.sent[&self.texts[*message]].by == i) {
            let given_up = [&self.gone, &self.revived].iter().any(|some| some.contains(message));
            if !given_up {
                self.check_places_empty(message);
            }
        }
    }

    /// Whether phone `i` has the key of a copy that is on the server.
    fn can_read(&mut self, i: usize, copy: &Copy) -> bool {
        let (client, room, event) = (self.phones[i].client(), copy.room.clone(), copy.event.clone());
        let found = self.world.call(async move { client.event(&room, &event).await });
        !found.is_ok_and(|event| event.encryption == EventEncryption::UnableToDecrypt)
    }

    /// The chat has what belongs to its state.
    fn check_chat(&mut self, i: usize, chat: &ChatView) {
        if chat.state == ChatState::Active {
            self.check_talk(i, chat);
        }
        assert_eq!(chat.alerts, [], "{}", chat.id);
        let phone = &self.phones[i];
        let (invite, join, leave) = (Membership::Invite, Membership::Join, Membership::Leave);
        let members = memberships(&mut self.world, phone, &room_of(&chat.id), Some(peer_of(chat)));
        let expected: &[_] = match chat.state {
            ChatState::Requested => &[[join, invite]],
            ChatState::Incoming => &[[invite, join]],
            ChatState::Active => &[[join, join]],
            ChatState::Declined => &[[join, leave]],
            // The other one is taken out by a requester who withdraws while
            // this account accepts.
            ChatState::PeerLeft => &[[join, leave], [leave, join], [leave, leave]],
        };
        // Nobody tells what becomes of a room that the server has lost.
        let goes_on = matches!(chat.state, ChatState::Requested | ChatState::Active);
        let is_lost = self.lacks_room(i, &chat.id);
        assert!(
            expected.iter().any(|e| members == e.map(Some)) || (is_lost && !goes_on),
            "{}: {:?}, but the room has {members:?}",
            chat.id,
            chat.state
        );
        if matches!(chat.state, ChatState::Requested | ChatState::Active) {
            let master_key = self.world.master_key(peer_of(chat));
            let record = self.world.peer_record(phone, &chat.id).expect("a peer record");
            assert_eq!(record["peer"], peer_of(chat).as_str());
            assert_eq!(record["peer_master_key"], written(&master_key));
            let rule = KeyRule::Direct {
                peer: peer_of(chat).clone(),
                master_key,
            };
            assert_eq!(phone.network.key_rule(&room_of(&chat.id)), Some(rule));
        }
    }
}

/// The memberships of the account of `phone` and of `peer` in `room`, as far
/// as the phone knows.
fn memberships(world: &mut World, phone: &Phone, room: &RoomId, peer: Option<&UserId>) -> [Option<Membership>; 2] {
    let (client, room) = (phone.client(), room.clone());
    let members = world.call(async move { client.members(&room).await.unwrap_or_default() });
    let of = |user: &UserId| members.iter().find(|m| m.user_id == *user).map(|m| m.membership);
    [of(&phone.user), peer.and_then(of)]
}

/// Whom the user of `phone` wants to hear from, as far as it knows.
fn wanted_peers(phone: &Phone) -> BTreeSet<UserId> {
    let is_wanted =
        |chat: &ChatView| matches!(chat.state, ChatState::Requested | ChatState::Active) && !is_doubtful(chat);
    let chats = phone.chats().into_iter().filter(is_wanted);
    chats.filter_map(|chat| chat.peer).collect()
}

/// Whether something stands against the peer of a chat.
fn is_doubtful(chat: &ChatView) -> bool {
    chat.blocked || chat.alerts.iter().any(|alert| *alert != ChatAlert::ExtraAccount)
}

/// 128 cases per property in CI; `PROPTEST_CASES` asks for more.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok());
    ProptestConfig {
        cases: cases.unwrap_or(128),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn the_phones_agree_once_everything_works_again(
        shown in any::<bool>(),
        ops in prop::collection::vec(op(false), 1..60),
    ) {
        let mut run = Run::new(shown);
        for op in ops {
            let waits = matches!(op, Op::Pass(duration) if duration > Duration::from_secs(1));
            run.step(op);
            run.check();
            if waits {
                run.check_channels();
            }
        }
        run.heal();
        run.check_the_end();
    }

    #[test]
    fn the_phones_agree_when_their_users_move(
        ops in prop::collection::vec(talk_and_moves(), 1..40),
    ) {
        let mut run = Run::new(false);
        run.talk();
        for op in ops {
            run.step(op);
            run.check();
        }
        run.heal();
        run.check_the_end();
    }

    #[test]
    fn files_arrive_whatever_comes_in_between(
        shown in any::<bool>(),
        ops in prop::collection::vec(talk_and_files(), 1..40),
    ) {
        let mut run = Run::new(shown);
        run.talk();
        for op in ops {
            run.step(op);
            run.check();
        }
        run.heal();
        run.check_the_end();
    }

    #[test]
    fn nothing_goes_to_an_identity_that_the_user_did_not_confirm(
        shown in any::<bool>(),
        ops in prop::collection::vec(op(true), 1..60),
    ) {
        let mut run = Run::new(shown);
        for op in ops {
            run.step(op);
            run.check();
            run.check_identities();
        }
    }
}
