// SPDX-License-Identifier: AGPL-3.0-only

//! Property tests of the delivery protocol (C5, verification 10): two phones
//! send to each other and take messages back while channels break, posts
//! fail, the server drops what was not fetched in time, processes die (also
//! between committing a step and carrying out its actions), the peer's
//! identity changes, and phones move to a new device, with everything or from
//! an older backup. After the network settles:
//!
//! - nothing is lost: every message in its sender's archive is in the
//!   peer's, except what the peer lost by moving to an older backup, and
//!   without such a move both archives keep the same messages;
//! - nothing is doubled, and both archives keep the shared messages at the
//!   same positions, so in the same order, and each phone's messages in the
//!   order it sent them;
//! - the sender sees every one of its messages delivered;
//! - the receiver has the file of every message that has one, unless its
//!   sender or it moved to a backup without files;
//! - the paths the receiver saw are among those the sender shows;
//! - of a message that was taken back, neither archive has what it said, nor
//!   has the server a copy of it. Both archives keep its place, unless the
//!   peer lost it by moving to an older backup; a phone that moved to a
//!   backup from before the recall has the message again. One that never left
//!   the phone is gone from there, and the peer never hears of it;
//!
//! and along the way:
//!
//! - while one side keeps its messages off the server, it gets only those of
//!   that side that its user made an exception for, and none when both do;
//!   and receipts only for what came through it. An exception is enough to
//!   bring a message across, and its receipt back, without a channel. The
//!   recalls go through the server whatever the sides keep off it;
//! - the server gets nothing that an open channel takes, unless the phone has
//!   waited for a receipt there for too long, or the files of a message take
//!   long there. What came through it has its receipt there, also beside a
//!   channel;
//! - while waiting for the user to confirm the peer's new identity nothing
//!   is sent, not even a receipt, and no channel counts, neither one that
//!   was up before nor one that comes up meanwhile;
//! - a message the peer confirmed is never sent again, in a new epoch
//!   neither, nor one that was taken back; and a confirmed recall neither;
//! - a message goes away without a trace exactly when this phone knows that
//!   it never left, and a number never stands for two things that left;
//! - a message with a file is confirmed only once its receiver has that, or
//!   knows where on the server it is, or nobody has it any more. It never goes
//!   on a path that does not take so large ones, holds nothing else up, and
//!   says `Sent` only once the server has the file with a copy;
//! - such a message goes to the server only after its file, each copy with
//!   its own; and the file does not go there again while a copy may still
//!   come across. Its frames do not say where on the server a file is;
//! - what the server dropped goes again only once the peer shows up;
//! - once both phones are online with a channel, everything is confirmed
//!   without waiting for the server's retention period.

mod world;

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::strategy::Union;
use usir_dm::delivery::{Path, ServerUse};
use usir_types::MessageId;
use usir_types::archive::RecalledBy;
use world::{Op, PostOutcome, RELAY_LIMIT, SERVER_LIMIT, World};

/// Nobody keeps their messages off the server.
const NOBODY: [bool; 2] = [false, false];
/// Both do.
const BOTH: [bool; 2] = [true, true];

fn phone() -> impl Strategy<Value = usize> {
    0..2usize
}

/// The operations; `restores` adds moves to new devices, `epochs` makes the
/// changes of epoch and the server path frequent.
fn op(restores: bool, epochs: bool) -> impl Strategy<Value = Op> {
    let outcome = prop_oneof![
        6 => Just(PostOutcome::Stored),
        1 => Just(PostOutcome::NotSent),
        1 => Just(PostOutcome::Refused),
        1 => Just(PostOutcome::AnswerLost),
    ];
    let advance = prop_oneof![
        6 => (1..5_000i64).prop_map(Op::Advance),
        1 => (1..100i64).prop_map(|hours| Op::Advance(hours * 60 * 60 * 1000)),
    ];
    let mut ops: Vec<(u32, BoxedStrategy<Op>)> = vec![
        (10, phone().prop_map(Op::Send).boxed()),
        (3, send_file().boxed()),
        (6, fetch().boxed()),
        (4, upload().boxed()),
        (
            3,
            prop_oneof![Just(Path::Direct), Just(Path::Relayed)]
                .prop_map(Op::Connect)
                .boxed(),
        ),
        (2, Just(Op::Disconnect).boxed()),
        (12, (phone(), 1..4u8).prop_map(|(i, n)| Op::Deliver(i, n)).boxed()),
        (5, phone().prop_map(Op::Sync).boxed()),
        (
            5,
            (phone(), outcome)
                .prop_map(|(i, outcome)| Op::CompletePost(i, outcome))
                .boxed(),
        ),
        (3, phone().prop_map(Op::Post).boxed()),
        (6, recall().boxed()),
        (2, phone().prop_map(Op::Redact).boxed()),
        (4, advance.boxed()),
        (1, phone().prop_map(Op::Kill).boxed()),
        (1, phone().prop_map(Op::CrashAfterCommit).boxed()),
        (1, phone().prop_map(Op::CrashBeforeCommit).boxed()),
        (3, phone().prop_map(Op::Restart).boxed()),
        (if epochs { 4 } else { 1 }, phone().prop_map(Op::IdentityChange).boxed()),
        (
            if epochs { 4 } else { 1 },
            phone().prop_map(Op::IdentityConfirm).boxed(),
        ),
        (1, phone().prop_map(Op::Retention).boxed()),
        (2, phone().prop_map(Op::Retry).boxed()),
        (4, phone().prop_map(Op::Silence).boxed()),
        (2, send_slow_file().boxed()),
        (2, beside().boxed()),
        (1, phone().prop_map(Op::NoHelp).boxed()),
        (1, (phone(), any::<bool>()).prop_map(|(i, on)| Op::Never(i, on)).boxed()),
        (3, except().boxed()),
        (1, limit().boxed()),
        (1, any::<bool>().prop_map(Op::Settle).boxed()),
    ];
    if restores {
        ops.push((1, phone().prop_map(Op::Backup).boxed()));
        ops.push((
            1,
            (phone(), any::<bool>())
                .prop_map(|(i, stale)| Op::Restore(i, stale))
                .boxed(),
        ));
    }
    if epochs {
        ops.push((3, phone().prop_map(|i| Op::Restore(i, false)).boxed()));
        ops.push((6, phone().prop_map(Op::Sync).boxed()));
    }
    Union::new_weighted(ops)
}

/// An exception, mostly allowed, for one of the oldest unconfirmed messages.
fn except() -> impl Strategy<Value = Op> {
    let allowed = prop_oneof![5 => Just(true), 1 => Just(false)];
    (phone(), 0..4u8, allowed).prop_map(|(i, n, allowed)| Op::Except(i, n, allowed))
}

/// The recall of one of the latest messages, or of the latest that the server
/// got: most are on a channel or still on the phone.
fn recall() -> impl Strategy<Value = Op> {
    (phone(), 0..4u8, any::<bool>()).prop_map(|(i, n, on_server)| Op::Recall(i, n, on_server))
}

/// A message with a file, some of them too large for a relayed channel, and
/// for the server as well.
fn send_file() -> impl Strategy<Value = Op> {
    let size = prop_oneof![
        4 => 0..=RELAY_LIMIT,
        2 => RELAY_LIMIT + 1..=SERVER_LIMIT,
        1 => Just(SERVER_LIMIT + 1),
    ];
    (phone(), size).prop_map(|(i, size)| Op::SendFile(i, size))
}

/// The same, where it takes long on a channel.
fn send_slow_file() -> impl Strategy<Value = Op> {
    (phone(), 0..=SERVER_LIMIT, 0..3u8).prop_map(|(i, size, steps)| Op::SendSlowFile(i, size, steps))
}

/// The server is to get the files of a message that is on the channel, or no
/// longer.
fn beside() -> impl Strategy<Value = Op> {
    (phone(), 0..2u8, any::<bool>()).prop_map(|(i, n, beside)| Op::Beside(i, n, beside))
}

/// The server gets one of the files that wait for that, mostly the first.
fn upload() -> impl Strategy<Value = Op> {
    (phone(), 0..3u8).prop_map(|(i, n)| Op::Upload(i, n))
}

/// One of the files that a phone waits for arrives, mostly the first.
fn fetch() -> impl Strategy<Value = Op> {
    (phone(), 0..3u8).prop_map(|(i, n)| Op::Fetch(i, n))
}

/// Something else than the settings that closes the server to a phone.
fn limit() -> impl Strategy<Value = Op> {
    let limit = prop_oneof![
        1 => Just(ServerUse::Nothing),
        1 => Just(ServerUse::Recalls),
        2 => Just(ServerUse::Everything),
    ];
    (phone(), limit).prop_map(|(i, limit)| Op::Limit(i, limit))
}

/// Who keeps their messages off the server when the operations begin.
fn never() -> impl Strategy<Value = [bool; 2]> {
    prop_oneof![
        3 => Just(NOBODY),
        2 => Just([true, false]),
        1 => Just([false, true]),
        1 => Just(BOTH),
    ]
}

/// The operations of the fourth property, weighted towards problem 4 of the
/// verification report: posts that the server drops while sending waits for
/// the user to confirm the peer's new identity, with channels coming and
/// going. The other three reach a confirmation with a message the server
/// dropped only rarely.
fn hold_op() -> impl Strategy<Value = Op> {
    let outcome = prop_oneof![
        8 => Just(PostOutcome::Stored),
        1 => Just(PostOutcome::Refused),
        1 => Just(PostOutcome::AnswerLost),
    ];
    let advance = prop_oneof![
        1 => (1..5_000i64).prop_map(Op::Advance),
        1 => (60..100i64).prop_map(|hours| Op::Advance(hours * 60 * 60 * 1000)),
    ];
    let ops: Vec<(u32, BoxedStrategy<Op>)> = vec![
        (7, phone().prop_map(Op::Send).boxed()),
        (2, send_file().boxed()),
        (3, fetch().boxed()),
        (3, upload().boxed()),
        (
            6,
            prop_oneof![Just(Path::Direct), Just(Path::Relayed)]
                .prop_map(Op::Connect)
                .boxed(),
        ),
        (2, Just(Op::Disconnect).boxed()),
        (8, (phone(), 1..4u8).prop_map(|(i, n)| Op::Deliver(i, n)).boxed()),
        (3, phone().prop_map(Op::Sync).boxed()),
        (
            8,
            (phone(), outcome)
                .prop_map(|(i, outcome)| Op::CompletePost(i, outcome))
                .boxed(),
        ),
        (3, phone().prop_map(Op::Post).boxed()),
        (2, recall().boxed()),
        (1, phone().prop_map(Op::Redact).boxed()),
        (5, advance.boxed()),
        (1, phone().prop_map(Op::Kill).boxed()),
        (1, phone().prop_map(Op::CrashAfterCommit).boxed()),
        (1, phone().prop_map(Op::CrashBeforeCommit).boxed()),
        (3, phone().prop_map(Op::Restart).boxed()),
        (6, phone().prop_map(Op::IdentityChange).boxed()),
        (4, phone().prop_map(Op::IdentityConfirm).boxed()),
        (6, phone().prop_map(Op::Retention).boxed()),
        (2, phone().prop_map(Op::Retry).boxed()),
        (4, phone().prop_map(Op::Silence).boxed()),
        (2, send_slow_file().boxed()),
        (2, beside().boxed()),
        (1, phone().prop_map(Op::NoHelp).boxed()),
        (1, phone().prop_map(Op::Backup).boxed()),
        (
            1,
            (phone(), any::<bool>())
                .prop_map(|(i, stale)| Op::Restore(i, stale))
                .boxed(),
        ),
    ];
    Union::new_weighted(ops)
}

fn skew() -> impl Strategy<Value = [i64; 2]> {
    [-60_000..60_000i64, -60_000..60_000i64]
}

/// Runs the operations, settles the network (with a channel, or through the
/// server only) and checks the properties.
fn check(never: [bool; 2], channel: bool, skew: [i64; 2], seed: u64, ops: &[Op]) -> Result<(), TestCaseError> {
    check_world(never, channel, skew, seed, ops).map(|_| ())
}

fn check_world(never: [bool; 2], channel: bool, skew: [i64; 2], seed: u64, ops: &[Op]) -> Result<World, TestCaseError> {
    let mut world = World::new(never, skew, seed);
    for op in ops {
        world.run(op);
    }
    world.settle(channel);
    prop_assert!(world.violations.is_empty(), "{:#?}", world.violations);

    let timelines = [world.timeline(0), world.timeline(1)];
    let ids: [BTreeSet<MessageId>; 2] = [0, 1].map(|i| timelines[i].iter().map(|m| m.id.clone()).collect());
    for x in 0..2 {
        let y = 1 - x;
        prop_assert_eq!(ids[x].len(), timelines[x].len(), "phone {} keeps every message once", x);
        for message in timelines[x].iter().filter(|m| m.sender == *world.user(x)) {
            let id = &message.id;
            prop_assert!(
                ids[y].contains(id) || world.lost_by_restore(y).contains(id),
                "message {} of phone {} is lost; summaries {:?}",
                id,
                x,
                world.summaries()
            );
            if message.recalled_by().is_some() {
                continue;
            }
            let status = world.status(x, id);
            prop_assert!(
                World::delivered(status.as_ref()),
                "message {} of phone {} shows {:?}",
                id,
                x,
                status
            );
            if !ids[y].contains(id) {
                continue;
            }
            // The peer may only know that it was taken back, which this phone
            // forgot when it moved to an older backup.
            let taken_back = timelines[y].iter().any(|m| m.id == *id && m.recalled_by().is_some());
            let is_without = world.traffic.files_gone.contains(id) || world.stale_restore_at(y).is_some();
            prop_assert!(
                taken_back || is_without || world.has_file(y, id),
                "phone {} does not have the file of {}",
                y,
                id
            );
            let arrived = world.arrival_paths(y, id);
            let used = world.traffic.paths.get(id).cloned().unwrap_or_default();
            prop_assert!(taken_back || !arrived.is_empty(), "message {} has no path record", id);
            prop_assert!(
                arrived.is_subset(&used),
                "message {} arrived on {:?}, sent on {:?}",
                id,
                arrived,
                used
            );
            // Moving to an older backup also brings back older markers.
            let rolled_back = world
                .stale_restore_at(x)
                .is_some_and(|at| world.traffic.sent_at.get(id).is_none_or(|sent| *sent <= at));
            if !rolled_back {
                let shown = status.map(|s| s.paths).unwrap_or_default();
                prop_assert!(
                    used.is_subset(&shown),
                    "message {} went on {:?}, shows {:?}",
                    id,
                    used,
                    shown
                );
            }
        }
    }
    check_recalls(&world)?;
    if (0..2).all(|i| world.stale_restore_at(i).is_none()) {
        prop_assert_eq!(
            &ids[0],
            &ids[1],
            "without a move to an older backup both keep the same messages"
        );
    }
    let shared = |i: usize| -> Vec<(i64, MessageId)> {
        timelines[i]
            .iter()
            .filter(|m| ids[1 - i].contains(&m.id))
            .map(|m| (m.timestamp.as_millis(), m.id.clone()))
            .collect()
    };
    prop_assert_eq!(shared(0), shared(1), "the same positions, so the same order");
    for timeline in &timelines {
        // A phone that moved to an older backup, or started over without
        // one, lost its clock: what it sends next may sort before what it
        // sent before.
        for x in (0..2).filter(|&x| world.stale_restore_at(x).is_none()) {
            // Bodies are "message <n>", n counting up as messages are sent.
            let numbers: Vec<u64> = timeline
                .iter()
                .filter(|m| m.sender == *world.user(x) && m.recalled_by().is_none())
                .map(|m| m.content["body"].as_str().unwrap()["message ".len()..].parse().unwrap())
                .collect();
            prop_assert!(
                numbers.is_sorted(),
                "phone {}'s messages out of order: {:?}",
                x,
                numbers
            );
        }
    }
    prop_assert!(
        world.unconfirmed().iter().all(Vec::is_empty),
        "still unconfirmed: {:?}",
        world.unconfirmed()
    );
    prop_assert!(
        world.recalls().iter().all(BTreeSet::is_empty),
        "recalls still unconfirmed: {:?}",
        world.recalls()
    );
    Ok(world)
}

/// What is left of the messages that their users took back.
fn check_recalls(world: &World) -> Result<(), TestCaseError> {
    let stored = [world.stored(0), world.stored(1)];
    let timelines = [world.timeline(0), world.timeline(1)];
    let keeps = |i: usize, id: &MessageId| {
        // With the quotation marks, so that "message 1" is not in "message 10".
        let said = format!("{:?}", world.traffic.bodies[id]);
        stored[i].contains(&said)
    };
    // From a backup that is older than the recall a message comes back.
    let again = |i: usize, recalled_at: i64| world.stale_restore_at(i).is_some_and(|at| at >= recalled_at);
    for (id, &(x, recalled_at)) in &world.traffic.recalled {
        for i in [x, 1 - x] {
            if again(i, recalled_at) {
                break;
            }
            let place = timelines[i].iter().find(|message| message.id == *id);
            let by = place.and_then(|message| message.recalled_by());
            prop_assert_eq!(by, Some(RecalledBy::Sender), "phone {} shows for {}", i, id);
            prop_assert!(!keeps(i, id), "phone {} keeps what {} said", i, id);
            let copies = world.copies_on_the_server(i, id);
            prop_assert_eq!(copies, 0, "the server has copies of {}", id);
        }
    }
    for (id, &(x, recalled_at)) in &world.traffic.gone {
        for i in (0..2).filter(|_| !again(x, recalled_at)) {
            prop_assert!(!keeps(i, id), "phone {} keeps what {} said", i, id);
        }
    }
    Ok(())
}

/// 256 cases per property in CI; `PROPTEST_CASES` asks for more.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok());
    ProptestConfig {
        cases: cases.unwrap_or(256),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    /// Breaks, failures, crashes and identity changes, without moving to
    /// another device: nothing may be lost at all.
    #[test]
    fn nothing_is_lost_without_a_restore(
        never in never(),
        channel in any::<bool>(),
        skew in skew(),
        seed in any::<u64>(),
        ops in prop::collection::vec(op(false, false), 1..150),
    ) {
        check(never, channel, skew, seed, &ops)?;
    }

    /// The same with moves to new devices, from older backups too.
    #[test]
    fn only_the_restore_window_is_lost(
        never in never(),
        channel in any::<bool>(),
        skew in skew(),
        seed in any::<u64>(),
        ops in prop::collection::vec(op(true, false), 1..150),
    ) {
        check(never, channel, skew, seed, &ops)?;
    }

    /// Many new epochs while copies are on their way on both paths.
    #[test]
    fn new_epochs_lose_nothing(
        channel in any::<bool>(),
        skew in skew(),
        seed in any::<u64>(),
        ops in prop::collection::vec(op(false, true), 1..150),
    ) {
        check(NOBODY, channel, skew, seed, &ops)?;
    }

    /// Posts that the server drops while sending waits for the user to
    /// confirm the peer's new identity, with channels coming and going.
    #[test]
    fn identity_holds_while_the_server_drops_lose_nothing(
        channel in any::<bool>(),
        skew in skew(),
        seed in any::<u64>(),
        ops in prop::collection::vec(hold_op(), 1..150),
    ) {
        check(NOBODY, channel, skew, seed, &ops)?;
    }
}

/// A fixed story: messages through the server, the peer offline beyond the
/// retention, then a channel.
#[test]
fn messages_the_server_dropped_arrive_over_a_channel() {
    use Op::*;
    let ops = [
        Send(0),
        Send(0),
        CompletePost(0, PostOutcome::Stored),
        CompletePost(0, PostOutcome::Stored),
        Kill(1),
        Advance(4 * 24 * 60 * 60 * 1000),
        Retention(0),
        Restart(1),
        Sync(1),
        Connect(Path::Relayed),
        Deliver(0, 3),
        Deliver(1, 3),
        Deliver(0, 3),
    ];
    check(NOBODY, true, [0, 0], 7, &ops).unwrap();
    check(NOBODY, false, [0, 0], 7, &ops[..9]).unwrap();
}

/// A fixed story: the receiver moves to an older backup after confirming;
/// what it confirmed after the backup is the only loss.
#[test]
fn a_restore_loses_only_what_came_after_the_backup() {
    use Op::*;
    let ops = [
        Send(0),
        Connect(Path::Direct),
        Deliver(0, 3),
        Deliver(1, 3),
        Backup(1),
        Send(0),
        Deliver(0, 3),
        Deliver(1, 3),
        Send(0),
        Restore(1, true),
        Send(0),
    ];
    check(BOTH, true, [0, 0], 11, &ops).unwrap();
}

/// Found by the properties: a phone reinstalled without a backup starts the
/// same epoch as before (the same millisecond here), and the peer had taken
/// a late copy from the old install for the new numbering, so its receipt
/// confirmed a message of the new install that never arrived.
#[test]
fn a_reinstall_does_not_take_receipts_meant_for_the_old_install() {
    use Op::*;
    let ops = [
        Send(1),
        CompletePost(1, PostOutcome::Stored),
        Send(0),
        Send(0),
        Send(0),
        CompletePost(0, PostOutcome::Stored),
        Send(0),
        CrashBeforeCommit(0),
        Sync(0),
    ];
    check(NOBODY, true, [0, 0], 0, &ops).unwrap();
    check(NOBODY, false, [0, 0], 0, &ops).unwrap();
    let ops = [
        Send(0),
        CompletePost(0, PostOutcome::Stored),
        Restore(0, true),
        Sync(1),
        Send(0),
        Sync(0),
        Send(0),
        Restore(0, false),
    ];
    check(NOBODY, true, [0, 0], 0, &ops).unwrap();
}

/// A copy from before the sender's new epoch arrives through the server
/// after the new epoch's copies: it must not count for the new numbers, or
/// its receipt would confirm a different message.
#[test]
fn a_late_copy_of_an_older_epoch_confirms_nothing_of_the_new_one() {
    use Op::*;
    let ops = [
        Send(0),
        CompletePost(0, PostOutcome::Stored),
        Sync(1),
        Sync(0),
        // The first is confirmed; the second is on the server, the third's
        // post failed.
        Send(0),
        CompletePost(0, PostOutcome::Stored),
        Send(0),
        CompletePost(0, PostOutcome::Refused),
        IdentityChange(0),
        Connect(Path::Direct),
        Deliver(0, 1),
        Deliver(1, 1),
        // A new epoch: the second is 1, the third 2, both on the channel.
        IdentityConfirm(0),
        Deliver(0, 1),
        Disconnect,
        // The old copy of the second (old number 2) arrives late.
        Sync(1),
        Sync(0),
        CompletePost(0, PostOutcome::Refused),
    ];
    check(NOBODY, true, [0, 0], 3, &ops).unwrap();
    check(NOBODY, false, [0, 0], 3, &ops).unwrap();
}

/// Found by the properties: phone 1 loses the message and hears only that it
/// was taken back; then phone 0 moves to a backup from before that. It shows
/// the message again, and phone 1 the recall, with no way on which the
/// message came.
#[test]
fn the_peer_keeps_a_recall_that_an_older_backup_does_not_know() {
    use Op::*;
    let ops = [
        Send(0),
        Settle(false),
        Backup(0),
        Restore(1, true),
        Recall(0, 0, false),
        Settle(false),
        Restore(0, true),
    ];
    for channel in [true, false] {
        let world = check_world(NOBODY, channel, [0, 0], 0, &ops).unwrap();
        let recalled = [0, 1].map(|i| world.timeline(i)[0].recalled_by());
        assert_eq!(recalled, [None, Some(RecalledBy::Sender)]);
    }
}

/// Found by the properties: the peer's summary arrives on a new channel
/// while a post is still on its way; the post lands on the server after the
/// summary, and the server drops it before the peer fetches it. The summary
/// did not have the message, so it goes on the channel too once the post is
/// done, without waiting for the server's retention period.
#[test]
fn a_post_that_lands_after_the_peers_summary_goes_on_the_channel_too() {
    use Op::*;
    let ops = [
        Send(1),
        Connect(Path::Direct),
        Deliver(0, 1),
        CompletePost(1, PostOutcome::Stored),
        Advance(73 * 60 * 60 * 1000),
    ];
    check(NOBODY, true, [0, 0], 0, &ops).unwrap();
    check(NOBODY, false, [0, 0], 0, &ops).unwrap();
}

/// Found by the properties in CI: a message that the server dropped while
/// phone 1 waited for the user to confirm the peer's new identity stayed
/// back after the confirmation, although a channel to the peer was open: the
/// hold had kept it off the channel, and nothing brought it there later. Now
/// a changed identity ends the channel, and the one that comes up after the
/// confirmation brings the message, without waiting for the server's
/// retention period. The first two cases are the seeds in
/// `tests/proptest-regressions/main.txt` as proptest shrank them (a restart
/// of a running phone changes nothing); in the third, the channel and the
/// peer's summary came before the identity changed.
#[test]
fn what_the_server_dropped_during_an_identity_hold_goes_on_the_next_channel() {
    use Op::*;
    // Dropped after the channel came up.
    let ops = [
        Restart(0),
        Disconnect,
        Send(1),
        IdentityChange(1),
        CompletePost(1, PostOutcome::Stored),
        Advance(73 * 60 * 60 * 1000),
        Connect(Path::Direct),
        Retention(1),
        Restart(0),
        Send(0),
        Deliver(0, 1),
    ];
    check(NOBODY, true, [0, 0], 0, &ops).unwrap();
    check(NOBODY, false, [0, 0], 0, &ops).unwrap();
    // Dropped before the channel came up, with a second message held behind
    // it.
    let ops = [
        Restart(0),
        Send(1),
        Restart(0),
        IdentityChange(1),
        Send(1),
        CompletePost(1, PostOutcome::Stored),
        Restart(0),
        Advance(73 * 60 * 60 * 1000),
        Retention(1),
        Connect(Path::Direct),
        Deliver(0, 1),
    ];
    check(NOBODY, true, [0, 0], 0, &ops).unwrap();
    check(NOBODY, false, [0, 0], 0, &ops).unwrap();
    // The channel and the peer's summary came before the identity changed,
    // and the server dropped the message during the hold.
    let ops = [
        Send(1),
        Connect(Path::Direct),
        Deliver(0, 1),
        IdentityChange(1),
        CompletePost(1, PostOutcome::Stored),
        Advance(73 * 60 * 60 * 1000),
        Retention(1),
    ];
    check(NOBODY, true, [0, 0], 0, &ops).unwrap();
    check(NOBODY, false, [0, 0], 0, &ops).unwrap();
}

/// The figures in `docs/verification/10-delivery-ack.md`: what the generated
/// cases actually exercise. `cargo test -p usir-dm --test delivery --
/// --ignored --nocapture coverage`.
#[test]
#[ignore = "prints figures for the verification report"]
fn coverage() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::{Config, TestRng, TestRunner};

    // The operations of each property, and who keeps their messages off the
    // server when they begin.
    type Suite = (&'static str, BoxedStrategy<Op>, BoxedStrategy<[bool; 2]>);
    let suites: [Suite; 4] = [
        ("without restores", op(false, false).boxed(), never().boxed()),
        ("with restores", op(true, false).boxed(), never().boxed()),
        ("epoch changes", op(false, true).boxed(), Just(NOBODY).boxed()),
        ("identity holds", hold_op().boxed(), Just(NOBODY).boxed()),
    ];
    for (name, operations, never) in suites {
        let config = Config::default();
        let rng = TestRng::deterministic_rng(config.rng_algorithm);
        let mut runner = TestRunner::new_with_rng(config, rng);
        let strategy = (
            never,
            any::<bool>(),
            skew(),
            any::<u64>(),
            prop::collection::vec(operations, 1..150),
        );
        let (mut cases, mut ops, mut sent, mut resent, mut paths) = (0u64, 0u64, 0u64, 0u64, [0u64; 3]);
        let mut events = world::Events::default();
        let mut never_server = 0u64;
        for _ in 0..256 {
            let (never, channel, skew, seed, case) = strategy.new_tree(&mut runner).unwrap().current();
            let world = check_world(never, channel, skew, seed, &case).expect("the properties hold");
            cases += 1;
            ops += case.len() as u64;
            never_server += u64::from(never != NOBODY);
            sent += world.traffic.sent_at.len() as u64;
            resent += world.traffic.copies.values().filter(|&&n| n > 1).count() as u64;
            for path_set in world.traffic.paths.values() {
                for (index, path) in [Path::Direct, Path::Relayed, Path::Server].into_iter().enumerate() {
                    paths[index] += u64::from(path_set.contains(&path));
                }
            }
            events.add(&world.traffic.events);
        }
        println!(
            "{name}: {cases} cases ({never_server} begin with a side off the server), {ops} operations, {sent} messages \
             ({resent} sent more than once; direct {}, relayed {}, server {}), {events:?}",
            paths[0], paths[1], paths[2]
        );
    }
}
