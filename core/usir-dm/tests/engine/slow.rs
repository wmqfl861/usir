// SPDX-License-Identifier: AGPL-3.0-only

//! Channels on which files take long: the server may be quicker, or it is not.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use usir_dm::delivery::{OutgoingState, Path};
use usir_dm::engine::{FileState, OpenChat};
use usir_testkit::transport::{FakeP2pConfig, FakeRoute, LinkConditions};
use usir_types::archive::FileRole;
use usir_types::{ConversationId, MessageId};

use crate::channels::{SECOND, connected, over};
use crate::downloads::downloads;
use crate::files::{Attached, KIB, MIB, break_off, cancel, coming, connect, download, here, send, set_route};
use crate::network::Call;
use crate::uploads::{asked, is_leaving, on_its_way};
use crate::world::{Phone, World, status_of};

/// How many KiB of files go in a second.
#[derive(Clone, Copy)]
struct Speeds {
    /// On the channel between the two.
    channel: u64,
    /// From Alice's phone to her server.
    up: u64,
    /// From there to Bob's phone.
    down: u64,
}

/// A line on which many packets get lost: one channel gets on slowly.
const LOSSY: Speeds = Speeds {
    channel: 20,
    up: 100,
    down: 200,
};

/// Alice and Bob with a channel on which files take their time. Alice has the
/// chat on her screen.
struct Two {
    world: World,
    alice: Phone,
    bob: Phone,
    chat: ConversationId,
    _shown: OpenChat,
}

impl Two {
    fn at(speeds: Speeds) -> Self {
        let (world, alice, bob, chat, _shown) = connected();
        let two = Self {
            world,
            alice,
            bob,
            chat,
            _shown,
        };
        two.set(speeds);
        two
    }

    fn set(&self, speeds: Speeds) {
        let in_bytes = |speed| Some(speed * KIB as u64);
        let on_channel = in_bytes(speeds.channel);
        self.world.p2p.set_config(FakeP2pConfig {
            file_speed: on_channel,
            ..FakeP2pConfig::default()
        });
        for link in self.world.channels(&self.alice) {
            link.set_conditions(LinkConditions {
                speed: on_channel,
                ..link.conditions()
            });
        }
        for (phone, speed) in [(&self.alice, speeds.up), (&self.bob, speeds.down)] {
            let clock = Arc::new(self.world.clock.clone());
            phone.network.set_file_speed(in_bytes(speed), clock);
        }
    }

    fn send(&mut self, file: &Attached) -> MessageId {
        send(&mut self.world, &self.alice, &self.chat, file).unwrap()
    }

    /// So many seconds go by, and both phones sync all the time.
    fn wait(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.world.pass(SECOND);
            self.world.sync_all(&[&self.alice, &self.bob]);
        }
    }

    /// How many seconds go by until something is so.
    fn until(&mut self, mut is_so: impl FnMut(&mut Self) -> bool) -> u64 {
        for seconds in 0..1000 {
            if is_so(self) {
                return seconds;
            }
            self.wait(1);
        }
        panic!("it never is");
    }

    /// Whether Bob has the files of a message.
    fn has(&mut self, message: &MessageId, file: &Attached) -> bool {
        here(&mut self.world, &self.bob, &self.chat, message) == file.files
    }

    /// The same but for the small version of an image: a list has it come from
    /// the server.
    fn has_own(&mut self, message: &MessageId, image: &Attached) -> bool {
        let own = |files: &BTreeMap<_, _>| files.get(&FileRole::Picture).cloned();
        own(&here(&mut self.world, &self.bob, &self.chat, message)) == own(&image.files)
    }

    /// How many seconds go by until he does.
    fn arrives(&mut self, message: &MessageId, file: &Attached) -> u64 {
        self.until(|two| two.has(message, file))
    }

    /// Whether the server is just getting the file of a message.
    fn is_leaving(&self, message: &MessageId) -> bool {
        is_leaving(&self.alice, &self.chat, message)
    }

    /// Whether it is just bringing it.
    fn is_brought(&self, message: &MessageId) -> bool {
        on_its_way(&self.bob, &self.chat, message).is_some()
    }

    fn ways(&mut self, message: &MessageId) -> BTreeSet<Path> {
        let status = self.world.outgoing(&self.alice, &self.chat, message);
        assert_eq!(status.state, OutgoingState::Delivered);
        status.paths
    }

    fn uploads(&self) -> usize {
        asked(&self.world, 0)
            .into_iter()
            .filter(|asked| *asked == "upload")
            .count()
    }

    fn downloads(&self) -> usize {
        downloads(&self.world)
    }
}

/// What a file needs to get to the server.
const TAKEN: [&str; 4] = ["reserve", "declare", "upload", "confirm"];
/// The same when the phone gives up on the way, and the peer has the file
/// from the channel then.
const GIVEN_UP: [&str; 4] = ["reserve", "declare", "upload", "release"];

// --- The server is quicker ------------------------------------------------------

#[test]
fn a_file_that_takes_long_comes_through_the_server_too() {
    let mut two = Two::at(LOSSY);
    let document = Attached::document(4 * MIB);
    let message = two.send(&document);
    let mut states = Vec::new();
    let seconds = two.until(|two| {
        let status = two.world.outgoing(&two.alice, &two.chat, &message);
        if states.last() != Some(&status) {
            states.push(status);
        }
        two.has(&message, &document)
    });
    // It would have taken 205 seconds.
    assert!((60..75).contains(&seconds), "{seconds} seconds");
    let both = [Path::Direct, Path::Server];
    let expected = [
        over(Path::Direct, OutgoingState::Transferring),
        status_of(OutgoingState::Delivered, both.into()),
    ];
    assert_eq!(states, expected);
    assert_eq!(asked(&two.world, 0), [&TAKEN[..], &["download"]].concat());
    // Nothing more of it goes anywhere.
    let [link] = two.world.channels(&two.alice).try_into().ok().expect("one channel");
    two.wait(1);
    let sent = link.stats(0).sent;
    two.wait(300);
    assert_eq!(link.stats(0).sent, sent);
    assert_eq!(asked(&two.world, 5), [""; 0]);
    assert!(coming(&mut two.world, &two.bob, &two.chat).is_empty());
}

#[test]
fn a_tap_on_a_file_that_is_on_its_way_changes_nothing() {
    let mut two = Two::at(LOSSY);
    let document = Attached::document(4 * MIB);
    let message = two.send(&document);
    // Both phones know that it takes long, and the server does not have it yet.
    two.wait(15);
    assert!(two.is_leaving(&message) && !two.is_brought(&message));
    download(&mut two.world, &two.bob, &two.chat, &message).unwrap();
    let seconds = two.arrives(&message, &document);
    assert!((45..60).contains(&seconds), "{seconds} seconds more");
    assert_eq!(asked(&two.world, 0), [&TAKEN[..], &["download"]].concat());
}

#[test]
fn many_pictures_arrive_sooner() {
    let mut two = Two::at(LOSSY);
    // None of them takes long by itself.
    let pictures: Vec<_> = (0..24)
        .map(|n| Attached::image(150 * KIB, 5 * KIB).of(&format!("picture {n}")))
        .collect();
    let messages: Vec<_> = pictures.iter().map(|picture| two.send(picture)).collect();
    let seconds = two.until(|two| {
        let mut all = messages.iter().zip(&pictures);
        all.all(|(message, picture)| two.has_own(message, picture))
    });
    // That is 187 seconds on the channel alone.
    assert!(seconds < 60, "{seconds} seconds");
    // None of them twice from the server, and what the channel was done with
    // did not come from there.
    assert!(
        two.uploads() <= 48 && two.downloads() < 24,
        "{} {}",
        two.uploads(),
        two.downloads()
    );
    two.wait(1);
    for message in &messages {
        two.ways(message);
    }
}

/// The server brings each of them between two looks at how fast it is.
#[test]
fn many_small_files_arrive_sooner() {
    let mut two = Two::at(Speeds {
        channel: 20,
        up: 200,
        down: 16,
    });
    let files: Vec<_> = (0..120)
        .map(|n| Attached::document(30 * KIB).of(&format!("file {n}")))
        .collect();
    let messages: Vec<_> = files.iter().map(|file| two.send(file)).collect();
    let seconds = two.until(|two| {
        messages
            .iter()
            .zip(&files)
            .all(|(message, file)| two.has(message, file))
    });
    // That is 180 seconds on the channel alone.
    assert!(seconds < 120, "{seconds} seconds");
}

#[test]
fn what_follows_need_not_try_again() {
    let mut two = Two::at(LOSSY);
    let first = Attached::document(MIB).of("first");
    let message = two.send(&first);
    let seconds = two.arrives(&message, &first);
    assert!((18..25).contains(&seconds), "{seconds} seconds");
    // Both of these take long, and the server gets them at the same time.
    let others = ["one", "two"].map(|name| Attached::document(2 * MIB).of(name));
    let messages = others.each_ref().map(|file| two.send(file));
    two.until(|two| messages.iter().all(|message| two.is_leaving(message)));
    for (message, file) in messages.iter().zip(&others) {
        two.arrives(message, file);
    }
    assert_eq!((two.uploads(), two.downloads()), (3, 3));
}

#[test]
fn what_is_quick_or_short_goes_on_the_channel_alone() {
    for (channel, size) in [(70, 8 * MIB), (20, 400 * KIB)] {
        let mut two = Two::at(Speeds { channel, ..LOSSY });
        let document = Attached::document(size);
        let message = two.send(&document);
        two.arrives(&message, &document);
        assert_eq!(two.ways(&message), [Path::Direct].into());
        assert_eq!(asked(&two.world, 0), [""; 0]);
    }
}

// --- It is not --------------------------------------------------------------------

#[test]
fn a_narrow_line_is_tried_once() {
    let mut two = Two::at(Speeds {
        channel: 20,
        up: 39,
        down: 200,
    });
    let files = ["one", "two", "three"].map(|name| Attached::document(2 * MIB).of(name));
    let message = two.send(&files[0]);
    two.until(|two| two.is_leaving(&message));
    let seconds = two.until(|two| !two.is_leaving(&message));
    assert!((14..18).contains(&seconds), "it goes there for {seconds} seconds");
    two.arrives(&message, &files[0]);
    two.wait(1);
    assert_eq!(two.ways(&message), [Path::Direct].into());
    let message = two.send(&files[1]);
    two.arrives(&message, &files[1]);
    assert_eq!(asked(&two.world, 0), GIVEN_UP);

    // The next line may be another one.
    break_off(&mut two.world, &two.alice);
    connect(&mut two.world, &two.alice, &two.bob);
    let message = two.send(&files[2]);
    two.arrives(&message, &files[2]);
    two.wait(1);
    assert_eq!(asked(&two.world, 4), GIVEN_UP);
}

/// How many seconds pass until Bob has pictures of `size` KiB each, on a line
/// on which so many KiB go in a second, on all ways together: from Alice's
/// phone, and to Bob's.
fn on_a_narrow_line(pictures: usize, size: usize, up: u64, down: u64) -> u64 {
    let mut two = Two::at(LOSSY);
    let pictures = (0..pictures).map(|n| Attached::image(size * KIB, 5 * KIB).of(&format!("picture {n}")));
    let pictures: Vec<_> = pictures.collect();
    let messages: Vec<_> = pictures.iter().map(|picture| two.send(picture)).collect();
    two.until(|two| {
        let leaving = messages.iter().filter(|message| two.is_leaving(message)).count() as u64;
        let coming = messages.iter().filter(|message| two.is_brought(message)).count() as u64;
        let (up, down) = (up / (1 + leaving), down / (1 + coming));
        let channel = up.min(down);
        two.set(Speeds { channel, up, down });
        let mut all = messages.iter().zip(&pictures);
        all.all(|(message, picture)| two.has_own(message, picture))
    })
}

#[test]
fn a_narrow_line_loses_little_time() {
    for (pictures, size) in [(24, 150), (9, 400)] {
        for (up, down) in [(25, 2_000), (2_000, 25), (25, 25)] {
            let alone = (pictures * (size + 5)) as u64 / 25;
            let seconds = on_a_narrow_line(pictures, size, up, down);
            assert!(seconds < alone + 20, "{seconds} seconds, and {alone} alone");
        }
    }
}

/// A sync that has nothing to bring takes half a minute.
#[test]
fn a_phone_sees_by_itself_how_fast_a_server_is() {
    let document = Attached::document(2 * MIB);
    let slow_to_get = Speeds { up: 25, ..LOSSY };
    let mut two = Two::at(slow_to_get);
    let message = two.send(&document);
    two.until(|two| two.is_leaving(&message));
    two.world.pass(20 * SECOND);
    assert!(!two.is_leaving(&message));

    let slow_to_give = Speeds { down: 22, ..LOSSY };
    let mut two = Two::at(slow_to_give);
    let message = two.send(&document);
    two.until(|two| two.is_brought(&message));
    two.world.pass(20 * SECOND);
    assert!(!two.is_brought(&message));
}

#[test]
fn a_server_that_gets_slow_is_no_help() {
    let mut two = Two::at(LOSSY);
    let document = Attached::document(4 * MIB);
    let message = two.send(&document);
    two.until(|two| two.is_leaving(&message));
    two.wait(7);
    two.set(Speeds { up: 2, ..LOSSY });
    let seconds = 7 + two.until(|two| !two.is_leaving(&message));
    assert!((14..18).contains(&seconds), "it goes there for {seconds} seconds");
    two.arrives(&message, &document);
    two.wait(1);
    assert_eq!(two.ways(&message), [Path::Direct].into());
    assert_eq!(asked(&two.world, 0), GIVEN_UP);
}

#[test]
fn a_server_that_answers_nobody_holds_nothing_up() {
    let mut two = Two::at(LOSSY);
    let _gate = two.alice.network.hold(Call::UploadFile);
    let files = [MIB, 2 * MIB].map(Attached::document);
    let messages = files.each_ref().map(|file| two.send(file));
    two.until(|two| messages.iter().all(|message| two.is_leaving(message)));
    // That was the first one, and it says nothing about the other.
    let seconds = two.arrives(&messages[0], &files[0]);
    assert!((45..50).contains(&seconds), "{seconds} seconds");
    two.wait(1);
    assert!(!two.is_leaving(&messages[0]));
    assert_eq!(two.ways(&messages[0]), [Path::Direct].into());
    assert!(two.has(&messages[1], &files[1]));
    assert!(two.ways(&messages[1]).contains(&Path::Server));
}

#[test]
fn a_server_that_brings_nothing_sooner_is_asked_once() {
    let mut two = Two::at(Speeds {
        channel: 20,
        up: 200,
        down: 20,
    });
    let files = ["one", "two", "three"].map(|name| Attached::document(2 * MIB).of(name));
    let message = two.send(&files[0]);
    two.until(|two| two.is_brought(&message));
    let seconds = two.until(|two| !two.is_brought(&message));
    assert!((14..18).contains(&seconds), "it comes from there for {seconds} seconds");
    two.arrives(&message, &files[0]);
    let message = two.send(&files[1]);
    let seconds = two.arrives(&message, &files[1]);
    assert!(seconds > 100, "{seconds} seconds");
    assert_eq!((two.uploads(), two.downloads()), (2, 1));

    break_off(&mut two.world, &two.alice);
    connect(&mut two.world, &two.alice, &two.bob);
    let message = two.send(&files[2]);
    two.arrives(&message, &files[2]);
    assert_eq!((two.uploads(), two.downloads()), (3, 2));
}

#[test]
fn a_server_that_is_hardly_quicker_is_no_help() {
    // How fast each of two files comes from there.
    for (down, helps) in [(12, false), (13, true)] {
        let mut two = Two::at(Speeds {
            channel: 20,
            up: 200,
            down,
        });
        let files = ["one", "two"].map(|name| Attached::document(4 * MIB).of(name));
        let messages = files.each_ref().map(|file| two.send(file));
        let brought = |two: &Two| messages.iter().filter(|message| two.is_brought(message)).count();
        two.until(|two| brought(two) == 2);
        two.wait(20);
        // The channel is done with one of them before, in any case.
        assert_eq!(brought(&two), usize::from(helps), "{down}");
    }
}

#[test]
fn a_file_that_the_channel_is_done_with_first_need_not_come_from_the_server() {
    let speeds = Speeds {
        channel: 20,
        up: 50,
        down: 30,
    };
    let mut two = Two::at(speeds);
    let first = Attached::document(1536 * KIB);
    let message = two.send(&first);
    two.until(|two| two.is_brought(&message));
    let seconds = two.until(|two| !two.is_brought(&message));
    assert!((14..18).contains(&seconds), "it comes from there for {seconds} seconds");
    let seconds = two.arrives(&message, &first);
    assert!((20..30).contains(&seconds), "{seconds} seconds more");
    assert_eq!(two.downloads(), 1);

    // That says nothing about the next one.
    two.set(LOSSY);
    let next = Attached::document(2 * MIB);
    let message = two.send(&next);
    let seconds = two.arrives(&message, &next);
    assert!(seconds < 50, "{seconds} seconds");
    assert_eq!(two.downloads(), 2);
}

#[test]
fn a_file_goes_on_from_the_server_when_that_is_done_first() {
    let mut two = Two::at(Speeds {
        channel: 40,
        up: 1000,
        down: 55,
    });
    let document = Attached::document(3000 * KIB);
    let message = two.send(&document);
    two.until(|two| two.is_brought(&message));
    // The channel began sooner. The server has less to bring than there was.
    two.wait(20);
    assert!(two.is_brought(&message));
    let seconds = two.arrives(&message, &document);
    assert!((32..38).contains(&seconds), "{seconds} seconds more");
    assert_eq!(two.downloads(), 1);
}

#[test]
fn a_file_that_the_channel_brings_after_all_does_not_come_from_the_server() {
    let mut two = Two::at(LOSSY);
    let document = Attached::document(8 * MIB);
    let message = two.send(&document);
    two.until(|two| two.is_brought(&message));
    two.wait(10);
    two.set(Speeds { channel: 4000, ..LOSSY });
    let seconds = two.arrives(&message, &document);
    assert!(seconds < 5, "{seconds} seconds");
    assert!(!two.is_brought(&message));
}

#[test]
fn what_the_channel_is_nearly_done_with_does_not_come_from_the_server() {
    let mut two = Two::at(Speeds {
        channel: 20,
        up: 41,
        down: 200,
    });
    let document = Attached::document(560 * KIB);
    let message = two.send(&document);
    let seconds = two.arrives(&message, &document);
    assert!((27..31).contains(&seconds), "{seconds} seconds");
    assert_eq!(asked(&two.world, 0), TAKEN);
}

// --- What happens in between --------------------------------------------------------

#[test]
fn a_file_that_somebody_stops_keeps_no_other_one() {
    // Alice takes the message back, or Bob does without its file.
    for is_taken_back in [true, false] {
        let mut two = Two::at(LOSSY);
        let files = [MIB, 4 * MIB, 3 * MIB].map(Attached::document);
        let messages = files.each_ref().map(|file| two.send(file));
        let leaving = |two: &Two| messages.each_ref().map(|message| two.is_leaving(message));
        two.until(|two| leaving(two) == [true; 3]);
        two.wait(3);
        if is_taken_back {
            two.world.recall(&two.alice, &two.chat, &messages[0]).unwrap();
        } else {
            cancel(&mut two.world, &two.bob, &two.chat, &messages[0]).unwrap();
        }
        assert_eq!(leaving(&two), [false, true, true]);
        let seconds = two.arrives(&messages[2], &files[2]);
        assert!((40..45).contains(&seconds), "{seconds} seconds");
        two.arrives(&messages[1], &files[1]);
        assert_eq!((two.uploads(), two.downloads()), (3, 2));
    }
}

#[test]
fn a_server_gets_the_files_once_it_may_have_them_again() {
    for up in [100, 15] {
        let mut two = Two::at(Speeds { up, ..LOSSY });
        let files = [2 * MIB, 3 * MIB].map(Attached::document);
        let messages = files.each_ref().map(|file| two.send(file));
        let leaving = |two: &Two| messages.each_ref().map(|message| two.is_leaving(message));
        two.until(|two| leaving(two) == [true; 2]);
        two.wait(5);
        for (never, goes) in [(Some(true), false), (None, true)] {
            two.world.set_never_server(&two.alice, &two.chat, never).unwrap();
            two.wait(2);
            assert_eq!(leaving(&two), [goes; 2], "{never:?}");
        }
        for (message, file) in messages.iter().zip(&files) {
            two.arrives(message, file);
        }
        two.wait(1);
        // Somebody still looks how fast it is.
        let ways = messages
            .each_ref()
            .map(|message| two.ways(message).contains(&Path::Server));
        assert_eq!(ways, [up == 100; 2]);
    }
}

#[test]
fn a_file_goes_on_through_the_server_when_the_channel_closes() {
    // While Alice's phone uploads it, and while Bob's has it come from there.
    for is_brought in [false, true] {
        let mut two = Two::at(LOSSY);
        let document = Attached::document(4 * MIB);
        let message = two.send(&document);
        let mut before = two.until(|two| match is_brought {
            true => two.is_brought(&message),
            false => two.is_leaving(&message),
        });
        two.wait(5);
        before += 5;
        // The two do not find each other any more.
        set_route(&two.world, &two.alice, &two.bob, FakeRoute::Blocked);
        break_off(&mut two.world, &two.alice);
        two.wait(1);
        assert_eq!(
            (two.is_leaving(&message), two.is_brought(&message)),
            (!is_brought, is_brought)
        );
        let seconds = before + two.arrives(&message, &document);
        assert!((60..75).contains(&seconds), "{seconds} seconds");
        assert_eq!((two.uploads(), two.downloads()), (1, 1));
        two.ways(&message);
    }
}

#[test]
fn a_file_was_slow_on_one_channel_only() {
    let mut two = Two::at(LOSSY);
    let document = Attached::document(4 * MIB);
    let message = two.send(&document);
    two.until(|two| two.is_brought(&message));
    let frames = |two: &Two| {
        let [link] = two.world.channels(&two.alice).try_into().ok().expect("one channel");
        link.stats(0).sent
    };
    let before = frames(&two);
    break_off(&mut two.world, &two.alice);
    connect(&mut two.world, &two.alice, &two.bob);
    // The server goes on with it, and nobody asks for it on the new channel.
    two.arrives(&message, &document);
    let after = frames(&two);
    assert!(before > 20 && after < 10, "{before} {after}");
    assert_eq!((two.uploads(), two.downloads()), (1, 1));
}

#[test]
fn what_is_sent_later_does_not_wait_for_much_of_a_file_that_takes_long() {
    let mut two = Two::at(LOSSY);
    two.world.set_never_server(&two.alice, &two.chat, Some(true)).unwrap();
    // On a new channel, and on one that had nothing to do for a while.
    for name in ["one", "two"] {
        let large = two.send(&Attached::document(8 * MIB).of(name));
        // Nobody can tell yet how fast it is, and then everybody can.
        for (wait, name) in [(3, "picture one"), (30, "picture two")] {
            two.wait(wait);
            let picture = Attached::image(50 * KIB, 5 * KIB).of(name);
            let message = two.send(&picture);
            let seconds = two.arrives(&message, &picture);
            assert!(seconds <= 13, "{name}: {seconds} seconds");
        }
        two.world.recall(&two.alice, &two.chat, &large).unwrap();
        two.wait(60);
    }
}

#[test]
fn a_message_taken_back_takes_its_files_from_both_ways() {
    for is_brought in [false, true] {
        let mut two = Two::at(LOSSY);
        let message = two.send(&Attached::document(4 * MIB));
        two.until(|two| match is_brought {
            true => two.is_brought(&message),
            false => two.is_leaving(&message),
        });
        two.world.recall(&two.alice, &two.chat, &message).unwrap();
        two.wait(2);
        assert!(!two.is_leaving(&message) && !two.is_brought(&message));
        let [link] = two.world.channels(&two.alice).try_into().ok().expect("one channel");
        let sent = link.stats(0).sent;
        two.wait(300);
        assert!(link.stats(0).sent <= sent + 1);
        let left = here(&mut two.world, &two.bob, &two.chat, &message);
        assert!(left.is_empty(), "{:?} are left", left.keys());
    }
}

#[test]
fn the_user_stops_a_file_that_comes_both_ways() {
    let mut two = Two::at(LOSSY);
    let document = Attached::document(4 * MIB);
    let message = two.send(&document);
    two.until(|two| two.is_brought(&message));
    cancel(&mut two.world, &two.bob, &two.chat, &message).unwrap();
    two.wait(60);
    assert!(!two.is_brought(&message) && !two.has(&message, &document));
    assert!(coming(&mut two.world, &two.bob, &two.chat).is_empty());
    download(&mut two.world, &two.bob, &two.chat, &message).unwrap();
    let states = coming(&mut two.world, &two.bob, &two.chat);
    assert_eq!(states, [(message.clone(), FileState::Coming)].into());
    let seconds = two.arrives(&message, &document);
    assert!(seconds < 40, "{seconds} seconds");
    assert_eq!(two.downloads(), 2);
}

#[test]
fn a_file_stays_off_a_server_that_is_not_to_have_it() {
    // Bob does not want that, or the server does not take it.
    for is_too_large in [false, true] {
        let mut two = Two::at(LOSSY);
        if is_too_large {
            two.world.set_file_limit(MIB as u64);
        } else {
            two.world.set_never_server(&two.bob, &two.chat, Some(true)).unwrap();
            two.wait(1);
        }
        let large = Attached::document(MIB + 1);
        let message = two.send(&large);
        two.wait(10);
        assert!(!asked(&two.world, 0).contains(&"upload"));
        // Another one is not the same.
        let small = Attached::document(900 * KIB);
        let other = two.send(&small);
        two.arrives(&other, &small);
        two.arrives(&message, &large);
        two.wait(1);
        assert_eq!(two.ways(&message), [Path::Direct].into());
        assert_eq!(two.ways(&other).contains(&Path::Server), is_too_large);
    }
}
