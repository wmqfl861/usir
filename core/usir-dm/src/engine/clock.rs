// SPDX-License-Identifier: AGPL-3.0-only

//! What time it is, and what becomes of the engine's times when the user sets
//! the clock of the phone.
//!
//! - What stands beside a message, and orders the chats, goes by the clock of
//!   the phone unless that is ahead of the server's ([`Core::time`]).
//! - What the server still has goes by the server's ([`Core::server_now`]).
//! - When the app opens, the server has not said yet what time it is, and
//!   without a network it does not. Until then the clock of the phone counts
//!   as ahead or behind by as much as it was before ([`Core::note_lead`]).
//!   Only what the server still has goes by nothing but its word
//!   ([`Core::server_said`]).
//! - What the engine does later is due at some time by the clock of the phone.
//!   When the user sets it, all of that moves along ([`Core::mind_the_clock`]),
//!   or a try would wait for as much longer as the clock was set back.
//! - How long ago something was that the archive has the time of goes by the
//!   same clock. The user may have set that back since, also while the app was
//!   not open: such a time counts as now ([`Core::cap_times`]).

use std::cmp::Reverse;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::{Clock, ConversationId, Moment, Timestamp};

use super::state::{Core, Entry, Kept};

/// By how many milliseconds the clock may be off without anything to do. The
/// system corrects it by so little now and then.
const SLACK: u64 = 1_000;

/// How long an account that asked this phone to tell when its app opens hears
/// of that at most: a watch is valid for a day.
const WATCHED: Duration = Duration::from_secs(24 * 60 * 60);

/// What the clock of the phone showed, and how long the phone had been running
/// then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reading {
    now: Timestamp,
    uptime: Duration,
}

impl Reading {
    pub fn of(clock: &dyn Clock) -> Self {
        Self {
            now: clock.now(),
            uptime: clock.uptime(),
        }
    }

    /// By how many milliseconds the user has set the clock ahead between this
    /// reading and the `later` one, or back when that is negative.
    fn set_by(&self, later: &Self) -> i64 {
        let passed = later.uptime.saturating_sub(self.uptime);
        let should_show = self.now.saturating_add(passed);
        later.now.as_millis().saturating_sub(should_show.as_millis())
    }
}

/// By how many milliseconds the clock of the phone is ahead of the server's,
/// or behind it when that is negative. Zero when that is little.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(super) struct Lead {
    ahead: i64,
}

impl Entry for Lead {
    const PREFIX: &'static str = "clock_lead";

    fn suffix(&self) -> String {
        String::new()
    }
}

/// The time `at`, by a clock that was set ahead by so many milliseconds.
pub(super) fn moved(at: Timestamp, by: i64) -> Timestamp {
    Timestamp::from_millis(at.as_millis().saturating_add(by))
}

/// Has none of `times` be later than `now` any more. Those that were stay in
/// their order, a millisecond apart. Gives what they belong to.
fn cap<'a, T>(times: impl Iterator<Item = (T, &'a mut Timestamp)>, now: Timestamp) -> Vec<T> {
    let mut later: Vec<_> = times.filter(|(_, time)| **time > now).collect();
    later.sort_by_key(|(_, time)| Reverse(**time));
    let mut last = None;
    let moves = later.into_iter().map(|(of, time)| {
        let place = match last {
            None => now,
            Some((was, is)) if was == *time => is,
            Some((_, is)) => moved(is, -1),
        };
        last = Some((std::mem::replace(time, place), place));
        of
    });
    moves.collect()
}

impl Core {
    pub fn now(&self) -> Timestamp {
        self.deps.clock.now()
    }

    /// The same with the time on the account's server.
    pub fn moment(&self) -> Moment {
        Moment {
            phone: self.now(),
            server: Some(self.server_now()),
        }
    }

    /// The time on the account's server. Until that has said what time it is,
    /// as far from the clock of the phone as it was the last time.
    pub fn server_now(&self) -> Timestamp {
        let likely = || moved(self.now(), self.lead.ahead.saturating_neg());
        self.server_said().unwrap_or_else(likely)
    }

    /// The same, once the server has said it since the app opened.
    pub fn server_said(&self) -> Option<Timestamp> {
        (self.deps.server_time)()
    }

    /// The time that stands beside something that this side does now, in a
    /// chat or in what the peer gets.
    pub fn time(&self) -> Timestamp {
        self.deps.delivery.time(self.moment())
    }

    /// The same for something that came to a server when it was `there`.
    pub fn time_of(&self, there: Timestamp) -> Timestamp {
        let ago = self.server_now().saturating_duration_since(there);
        self.time().saturating_sub(ago)
    }

    /// The same for something that came to this phone when that showed `here`.
    pub fn time_here(&self, here: Timestamp) -> Timestamp {
        let ago = self.now().saturating_duration_since(here);
        self.time().saturating_sub(ago)
    }

    /// Looks whether the user has set the clock since the last time. What the
    /// engine waits for then comes as soon as it would have without that.
    pub fn mind_the_clock(&mut self) {
        let reading = Reading::of(&*self.deps.clock);
        let by = std::mem::replace(&mut self.reading, reading).set_by(&reading);
        self.note_lead(by);
        if by.unsigned_abs() < SLACK {
            return;
        }
        self.tasks.clock_was_set(by);
        for connection in self.connections.values_mut() {
            connection.clock_was_set(by);
        }
        if by < 0 {
            self.cap_times();
        }
    }

    /// Notes by how much the clock is ahead of the server's, now that the user
    /// has set it ahead `by` so many milliseconds since the last time. What the
    /// server says is a little off, so only a notable change counts.
    fn note_lead(&mut self, by: i64) {
        let ahead = match self.server_said() {
            Some(server) => self.reading.now.as_millis().saturating_sub(server.as_millis()),
            None => self.lead.ahead.saturating_add(by),
        };
        let little = u64::try_from(self.deps.delivery.max_own_lead.as_millis()).unwrap_or(u64::MAX);
        let ahead = if ahead.unsigned_abs() > little { ahead } else { 0 };
        if ahead.abs_diff(self.lead.ahead) > little {
            self.lead = Lead { ahead };
            self.unsaved.insert(Kept::Lead);
        }
    }

    /// Something that the archive has the time of can have been later than now
    /// is, when the user has set the clock back since. It would count for as
    /// much longer, so it was now. The chats of the list stay in their order,
    /// and so do the requests of an account.
    pub fn cap_times(&mut self) {
        let now = self.now();
        let of_chat = |id: &ConversationId| Kept::Chat(id.clone());
        let watched = self.chats.iter_mut().filter_map(|(id, chat)| {
            let watcher = chat.watcher.as_mut()?;
            Some((of_chat(id), &mut watcher.until))
        });
        self.unsaved.extend(cap(watched, now.saturating_add(WATCHED)));
        cap(self.updating.iter_mut(), now);

        let chats = self.chats.iter_mut();
        let chats = chats.flat_map(|(id, chat)| chat.times().map(move |time| (of_chat(id), time)));
        let requests = self.requests.iter_mut().flat_map(|((room, sender), waiting)| {
            let of = Kept::Request(room.clone(), sender.clone());
            waiting.times().map(move |time| (of.clone(), time))
        });
        let declined = self.declined.iter_mut();
        let declined = declined.map(|(user, declined)| (Kept::Declined(user.clone()), &mut declined.at));
        let record_key = self.record_key.iter_mut().map(|key| (Kept::RecordKey, &mut key.found));
        let times = chats.chain(requests).chain(declined).chain(record_key);
        self.unsaved.extend(cap(times, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_millis(seconds * 1_000)
    }

    #[test]
    fn a_reading_says_by_how_much_the_user_set_the_clock() {
        let reading = |now, uptime| Reading {
            now: at(now),
            uptime: Duration::from_secs(uptime),
        };
        let first = reading(1_000, 50);
        for (later, by) in [
            (reading(1_000, 50), 0),
            (reading(1_600, 650), 0),
            (reading(400, 650), -1_200),
            (reading(2_800, 650), 1_200),
            // Before 1970.
            (reading(-10, 50), -1_010),
        ] {
            assert_eq!(first.set_by(&later), by * 1_000, "{later:?}");
        }
        assert_eq!(moved(at(10), -1_200_000), at(-1_190));
        assert_eq!(
            moved(Timestamp::from_millis(i64::MAX), 1),
            Timestamp::from_millis(i64::MAX)
        );
    }

    #[test]
    fn what_comes_later_than_now_is_now() {
        let mut times = [5, 12, 10, 11, 12, 13].map(at);
        assert_eq!(cap(times.iter_mut().enumerate(), at(10)), [5, 1, 4, 3]);
        let [second, third] = [-1, -2].map(|by| moved(at(10), by));
        assert_eq!(times, [at(5), second, at(10), third, second, at(10)]);
        let again = cap(times.iter_mut().enumerate(), at(10));
        assert_eq!(again, Vec::<usize>::new());
    }
}
