// SPDX-License-Identifier: AGPL-3.0-only

//! The files that take long on a channel, and the way through the server
//! beside it.
//!
//! [`Giver`](super::giving::Giver) and [`Taker`](super::taking::Taker) see
//! which files take long. The phone that gives such a file has the server get
//! it as well, if that may have it, and the one that wants it has it come from
//! there as soon as that is possible. It goes on over the channel meanwhile,
//! and comes whichever way is done first: nobody has to guess which one that
//! is.
//!
//! On a line that is only narrow the other way helps nobody, and takes its part
//! of the line from the channel. So each phone looks how fast that way is once
//! it has begun, with all files together, since a small one says little. When
//! that is not worth it the channel has to do for as long as it is there.

use std::collections::BTreeMap;
use std::time::Duration;

use usir_types::{ConversationId, MessageId, Timestamp};

use super::files::Want;
use super::pace::{LOOK_EVERY, Pace, SLEPT, WINDOW, time_for};
use super::state::Core;

/// The server need not bring what the channel is done with in so long.
pub(super) const WORTH_IT: Duration = Duration::from_secs(10);
/// What goes first says little: a connection begins slowly, and what only
/// waits somewhere on this phone counts as gone.
const BEGINS: Duration = Duration::from_secs(5);

/// A file takes long on the channel of a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Slow {
    pub chat: ConversationId,
    pub message: MessageId,
    /// How many bytes arrive in a second, of all files together.
    pub rate: u64,
    pub way: Way,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// This phone gives it.
    Leaves,
    /// This phone gets it.
    Comes,
}

/// What this phone knows on a channel about the way beside it.
#[derive(Debug, Default)]
pub(super) struct Beside {
    /// How fast the server gets the files of this side.
    to_server: Trial,
    /// How fast it brings those of the peer.
    from_server: Trial,
    /// When somebody looked last.
    looked: Duration,
}

/// How fast files are on one half of the way through the server.
#[derive(Debug, Default)]
struct Trial {
    /// How many bytes arrived in a second on the channel before: on a narrow
    /// line the two take from each other.
    alone: Option<u64>,
    /// How many bytes had gone of each file when somebody looked last.
    files: BTreeMap<MessageId, u64>,
    /// Whether one was on its way then.
    was_busy: bool,
    /// How many bytes have gone, all in all.
    all: u64,
    /// For how long files have been on their way since the first of these.
    time: Duration,
    pace: Pace,
    /// How many bytes go in a second, once anybody can tell.
    rate: Option<u64>,
}

impl Core {
    /// Somebody who carries the files of a chat says that one takes long.
    pub fn on_slow(&mut self, slow: Slow) {
        let Slow {
            chat,
            message,
            rate,
            way,
        } = slow;
        let Some(carriers) = self.carriers(&chat) else {
            return;
        };
        carriers.beside.half(way).begin(rate);
        match way {
            Way::Leaves if carriers.beside.helps_to_give() => {
                self.deliver(&chat, |line, _| line.go_beside(&message, true));
            }
            Way::Leaves => {}
            Way::Comes => {
                if let Some(want) = self.wants.get_mut(&(chat, message)) {
                    want.slow = Some(rate);
                }
            }
        }
    }

    /// Looks how fast files go to the server and come from there, beside the
    /// channel of a chat. The channel brings them alone when that is no help.
    pub fn look_beside(&mut self, id: &ConversationId) {
        let now = self.clock().uptime();
        if !self.carriers_of(id).is_some_and(|carriers| carriers.beside.is_open()) {
            return;
        }
        let (uploads, downloads) = (&self.deps.uploads, &self.deps.downloads);
        let leaving = self.tasks.running_uploads(id);
        let leaving = leaving.map(|message| (message.clone(), uploads.went(id, message)));
        let coming = self.fetched_in(id);
        let coming = coming.map(|message| (message.clone(), downloads.came(id, message)));
        let (leaving, coming) = (leaving.collect(), coming.collect());
        let Some(carriers) = self.carriers(id) else {
            return;
        };
        let beside = &mut carriers.beside;
        let since = now.saturating_sub(std::mem::replace(&mut beside.looked, now));
        let is_no_help = beside.to_server.look(since, leaving) && !beside.helps_to_give();
        let can_tell = beside.from_server.look(since, coming);
        if is_no_help {
            self.deliver(id, |line, _| line.stay_on_channel());
        }
        if can_tell {
            self.sort_out_fetches(id);
        }
    }

    /// When somebody has to look next ([`Self::look_beside`]).
    pub fn next_look(&self, id: &ConversationId) -> Option<Timestamp> {
        let beside = &self.carriers_of(id)?.beside;
        let gives = beside.to_server.is_open() && self.tasks.running_uploads(id).next().is_some();
        let gets = beside.from_server.is_open() && self.fetched_in(id).next().is_some();
        let since = self.clock().uptime().saturating_sub(beside.looked);
        (gives || gets).then(|| self.now().saturating_add(LOOK_EVERY.saturating_sub(since)))
    }

    /// The server has the files of a message, or has brought them. They are
    /// so large together, and nobody looked when the last of it went.
    pub fn has_gone_beside(&mut self, id: &ConversationId, message: &MessageId, way: Way, bytes: u64) {
        if let Some(carriers) = self.carriers(id) {
            carriers.beside.half(way).saw(message.clone(), bytes);
        }
    }

    /// Whether the server is to bring a file beside the channel, which takes
    /// long.
    pub fn is_worth_it(&self, want: &Want) -> bool {
        let Some((rate, carriers)) = want.slow.zip(self.carriers_of(&want.chat)) else {
            return false;
        };
        carriers.beside.helps_to_get() && time_for(self.to_come(want), rate) >= WORTH_IT
    }

    /// It is known now how fast the server brings files beside the channel of
    /// a chat. Those that come no sooner that way need not go on.
    fn sort_out_fetches(&mut self, id: &ConversationId) {
        let Some(beside) = self.carriers_of(id).map(|carriers| &carriers.beside) else {
            return;
        };
        let came = |want: &Want| self.deps.downloads.came(id, &want.message);
        let fetched = self.wants_of(id).filter(|want| self.is_fetched(want));
        let left = fetched.map(|want| want.own_size().saturating_sub(came(want))).sum();
        // The server is done with all of them then.
        let from_server = time_for(left, beside.from_server.rate.unwrap_or_default());
        let helps = beside.helps_to_get();
        let is_for_nothing = |want: &&Want| {
            let on_channel = want.slow.map(|rate| time_for(self.to_come(want), rate));
            on_channel.is_some_and(|on_channel| !helps || on_channel <= from_server)
        };
        let for_nothing = self.wants_of(id).filter(is_for_nothing).map(Want::key);
        for key in for_nothing.collect::<Vec<_>>() {
            self.stop_fetching(&key);
            if let Some(want) = self.wants.get_mut(&key) {
                // The channel is done with it before.
                want.slow = None;
            }
        }
    }
}

impl Beside {
    fn half(&mut self, way: Way) -> &mut Trial {
        match way {
            Way::Leaves => &mut self.to_server,
            Way::Comes => &mut self.from_server,
        }
    }

    /// Whether nobody can tell yet how fast one half of this way is.
    fn is_open(&self) -> bool {
        self.to_server.is_open() || self.from_server.is_open()
    }

    /// Whether the server is to get files that take long, as far as anybody
    /// can tell. A little faster is not enough: the peer has to get them from
    /// there, too.
    fn helps_to_give(&self) -> bool {
        self.to_server.is_as_fast_as(3, 2)
    }

    /// Whether it is to bring them. On a narrow line the two ways together are
    /// as fast as the channel was.
    fn helps_to_get(&self) -> bool {
        self.from_server.is_as_fast_as(5, 4)
    }
}

impl Trial {
    /// Something takes long on the channel, where so many bytes arrive in a
    /// second.
    fn begin(&mut self, rate: u64) {
        if self.alone.is_none() {
            let alone = Some(rate);
            *self = Self {
                alone,
                ..Self::default()
            };
        }
    }

    /// Whether something does, and nobody can tell yet how fast this is.
    fn is_open(&self) -> bool {
        self.alone.is_some() && self.rate.is_none()
    }

    /// Whether this is `times` / `by` times as fast as the channel, as long as
    /// nobody knows better.
    fn is_as_fast_as(&self, times: u64, by: u64) -> bool {
        let known = self.rate.zip(self.alone);
        known.is_none_or(|(rate, alone)| rate.saturating_mul(by) >= alone.saturating_mul(times))
    }

    /// Somebody looks, `since` the last time: so many bytes have gone of each
    /// of these files, which are on their way. Says whether that tells how
    /// fast it goes, which nobody knew before.
    fn look(&mut self, since: Duration, files: Vec<(MessageId, u64)>) -> bool {
        if !self.is_open() {
            return false;
        }
        let had_begun = self.all > 0;
        let was_busy = std::mem::replace(&mut self.was_busy, !files.is_empty());
        for (message, gone) in files {
            self.saw(message, gone);
        }
        if self.all == 0 {
            return false;
        }
        if since > SLEPT {
            self.pace.rest();
        } else if had_begun && was_busy {
            self.time += since;
        }
        self.pace.saw(self.time, self.all);
        if self.time >= BEGINS + WINDOW {
            self.rate = self.pace.rate();
        }
        self.rate.is_some()
    }

    /// So many bytes of a file have gone. It has begun anew when there were
    /// more. None say nothing: somebody may not have said yet that it is
    /// there.
    fn saw(&mut self, message: MessageId, gone: u64) {
        if gone > 0 && self.is_open() {
            let before = self.files.insert(message, gone).filter(|before| *before <= gone);
            self.all = self.all.saturating_add(gone - before.unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn trial() -> Trial {
        let mut trial = Trial::default();
        trial.begin(10_000);
        trial
    }

    /// Somebody looks a second later: so much of each of these files has gone.
    fn look(trial: &mut Trial, files: &[(&str, u64)]) -> bool {
        let files = files.iter().map(|(file, gone)| (MessageId::new(*file), *gone));
        trial.look(SECOND, files.collect())
    }

    /// After how many seconds it is known how fast a file goes, of which so
    /// many bytes have gone after each, and how fast that is.
    fn measured(gone: fn(u64) -> u64) -> (u64, u64) {
        let mut trial = trial();
        let mut looks = (0..200).filter(|second| look(&mut trial, &[("one", gone(*second))]));
        let (first, second) = (looks.next().expect("somebody can tell"), looks.next());
        assert_eq!(second, None, "nobody looks again");
        (first, trial.rate.unwrap())
    }

    #[test]
    fn a_way_is_measured_once_it_has_begun_well() {
        assert_eq!(measured(|second| second * 5_000), (16, 5_000));
        // What went at once had only gone as far as this phone, and a
        // connection is slow at first.
        let at_once = |second: u64| second.min(1) * 1_000_000 + second * 5_000;
        assert_eq!(measured(at_once), (16, 5_000));
        let slow_at_first = |second: u64| second + second.saturating_sub(6) * 5_000;
        assert_eq!(measured(slow_at_first), (16, 5_001));
        // Others are before it.
        assert_eq!(measured(|second| second.saturating_sub(40) * 7_000), (56, 7_000));
        // It begins anew.
        let anew = |second: u64| (if second < 11 { second } else { second - 10 }) * 6_000;
        assert_eq!(measured(anew), (16, 6_000));
    }

    #[test]
    fn small_files_show_together_how_fast_the_way_is() {
        let mut trial = trial();
        // Each of them has gone after three seconds, and is there after four.
        let can_tell = |second: &u64| {
            let (place, gone) = (second / 4, second % 4 * 20_000);
            if *second > 0 && gone == 0 {
                trial.saw(MessageId::new((place - 1).to_string()), 60_000);
            }
            look(&mut trial, &[(&place.to_string(), gone)])
        };
        assert_eq!((0..100).find(can_tell), Some(16));
        // That is 15,000 a second, and a little less in the last ten.
        assert_eq!((trial.all, trial.rate), (240_000, Some(14_000)));
    }

    #[test]
    fn a_file_that_is_there_counts_once() {
        let mut trial = trial();
        for gone in [1, 50_000, 0] {
            look(&mut trial, &[("one", gone)]);
        }
        trial.saw(MessageId::new("one"), 60_000);
        assert_eq!(trial.all, 60_000);
    }

    #[test]
    fn the_time_without_any_file_does_not_count() {
        let mut trial = trial();
        for second in 0..8 {
            assert!(!look(&mut trial, &[("one", second * 9_000)]));
        }
        trial.saw(MessageId::new("one"), 72_000);
        for _ in 0..60 {
            assert!(!look(&mut trial, &[]));
        }
        let can_tell = |second: &u64| look(&mut trial, &[("two", second * 9_000)]);
        assert_eq!((0..100).find(can_tell), Some(8));
        assert_eq!(trial.rate, Some(9_000));
    }

    #[test]
    fn what_goes_while_nobody_looks_does_not_count() {
        let mut trial = trial();
        for second in 0..10 {
            look(&mut trial, &[("one", second * 8_000)]);
        }
        let far = vec![(MessageId::new("one"), 1_000_000)];
        assert!(!trial.look(SLEPT + SECOND, far));
        let can_tell = |second: &u64| look(&mut trial, &[("one", 1_000_000 + second * 8_000)]);
        assert_eq!((1..100).find(can_tell), Some(7));
        assert_eq!(trial.rate, Some(8_000));
    }

    #[test]
    fn the_server_has_to_be_quicker_than_the_channel_was_alone() {
        let helps = |rate| {
            let mut beside = Beside::default();
            assert!(beside.helps_to_give() && beside.helps_to_get(), "nobody has tried it");
            for trial in [&mut beside.to_server, &mut beside.from_server] {
                trial.begin(10_000);
                // The other way is taking its part already.
                trial.begin(4_000);
                trial.rate = Some(rate);
            }
            (beside.helps_to_give(), beside.helps_to_get())
        };
        assert_eq!(helps(12_499), (false, false));
        assert_eq!(helps(12_500), (false, true));
        assert_eq!(helps(14_999), (false, true));
        assert_eq!(helps(15_000), (true, true));
    }
}
