// SPDX-License-Identifier: AGPL-3.0-only

//! The way to the phone of one peer, as far as this phone knows it: whether
//! to send an offer now, how long messages wait for what comes of it, and
//! which of two offers counts when both phones sent one. It only decides;
//! the engine sets the channels up.
//!
//! An offer is also how a phone finds out that the app of the peer is open:
//! only an open app answers. A peer that does not answer in time counts as
//! away. Messages do not wait for it any more until it shows up, or until the
//! user opens the chat again, and offers become rarer: each stays on the
//! server until the peer's phone comes back, ahead of all that comes later.
//!
//! Of two offers that cross, that of the account whose ID comes first counts:
//! the other phone answers it and gives up its own. The first one looks at
//! the peer's only once its own has come to nothing.

use std::time::Duration;

use usir_types::Timestamp;

use super::clock::moved;

/// How long an offer may take, and how often there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkConfig {
    /// How long messages wait for the answer to an offer: 2 seconds.
    pub answer_within: Duration,
    /// How long they wait for the channel, from the offer on: 3 seconds. The
    /// attempt goes on without them.
    pub channel_within: Duration,
    /// The least time between two offers: 30 seconds. It doubles with every
    /// offer in a row that comes to nothing.
    pub offer_again: Duration,
    /// The longest time between two offers: 8 minutes.
    pub offer_rarely: Duration,
    /// How long an offer is valid: 10 seconds. A phone whose app opens
    /// within that time still finds it.
    pub offer_valid: Duration,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            answer_within: Duration::from_secs(2),
            channel_within: Duration::from_secs(3),
            offer_again: Duration::from_secs(30),
            offer_rarely: Duration::from_secs(8 * 60),
            offer_valid: Duration::from_secs(10),
        }
    }
}

/// What there is between the two phones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Nothing,
    /// An attempt to set up a channel.
    Attempt {
        number: u64,
        /// It is for an offer of this phone, not of the peer's.
        ours: bool,
        since: Timestamp,
        /// The peer is there: it answered, or it sent the offer.
        answered: bool,
    },
    Channel {
        number: u64,
    },
}

/// The way to one peer's phone; see the module documentation.
#[derive(Clone, Debug)]
pub struct Link {
    config: LinkConfig,
    /// This account comes first in the order of the user IDs: its offer
    /// counts when both phones send one.
    first: bool,
    way: Way,
    /// Messages do not wait for the peer.
    away: bool,
    /// When this phone sent its last offer, or the peer left.
    tried: Option<Timestamp>,
    /// How many offers in a row came to nothing.
    misses: u32,
    /// The peer answered the last offer, and still no channel came of it.
    no_way: bool,
    /// The peer's app opened since then.
    showed_up: bool,
}

impl Link {
    /// A link that nothing is known about. `first` says whether this account
    /// comes before the peer's in the order of the user IDs.
    pub fn new(config: LinkConfig, first: bool) -> Self {
        Self {
            config,
            first,
            way: Way::Nothing,
            away: false,
            tried: None,
            misses: 0,
            no_way: false,
            showed_up: false,
        }
    }

    /// The attempt or the channel that there is.
    pub fn number(&self) -> Option<u64> {
        match self.way {
            Way::Nothing => None,
            Way::Attempt { number, .. } | Way::Channel { number } => Some(number),
        }
    }

    /// When this phone may send its next offer; `None` while there is an
    /// attempt or a channel.
    pub fn next_offer(&self) -> Option<Timestamp> {
        if self.way != Way::Nothing {
            return None;
        }
        let Some(tried) = self.tried else {
            return Some(Timestamp::default());
        };
        if self.showed_up {
            return Some(tried.saturating_add(self.config.offer_valid));
        }
        let doubled = 1u32 << self.misses.saturating_sub(1).min(16);
        let pause = self.config.offer_again.saturating_mul(doubled);
        // Two phones whose offers crossed do not go on like that.
        let turn = if self.first {
            Duration::ZERO
        } else {
            self.config.offer_valid / 2
        };
        Some(tried.saturating_add(pause.min(self.config.offer_rarely) + turn))
    }

    /// Whether this phone may send an offer now.
    pub fn may_offer(&self, now: Timestamp) -> bool {
        self.next_offer().is_some_and(|at| at <= now)
    }

    /// Until when messages wait for the channel; `None` when they do not.
    pub fn patience(&self) -> Option<Timestamp> {
        let Way::Attempt { since, answered, .. } = self.way else {
            return None;
        };
        let within = if answered {
            self.config.channel_within
        } else {
            self.config.answer_within
        };
        (!self.away).then(|| since.saturating_add(within))
    }

    /// Time passes.
    pub fn tick(&mut self, now: Timestamp) {
        if self.patience().is_some_and(|until| until <= now) {
            self.away = true;
        }
    }

    /// The user set the clock ahead by so many milliseconds, or back.
    pub fn clock_was_set(&mut self, by: i64) {
        if let Way::Attempt { since, .. } = &mut self.way {
            *since = moved(*since, by);
        }
        self.tried = self.tried.map(|tried| moved(tried, by));
    }

    /// The attempt `number` begins, with an offer of this phone, and takes
    /// the place of whatever there was.
    pub fn offers(&mut self, number: u64, now: Timestamp) {
        self.way = Way::Attempt {
            number,
            ours: true,
            since: now,
            answered: false,
        };
        self.tried = Some(now);
        self.showed_up = false;
    }

    /// The attempt `number` begins, to answer an offer of the peer.
    pub fn answers(&mut self, number: u64, now: Timestamp) {
        self.way = Way::Attempt {
            number,
            ours: false,
            since: now,
            answered: true,
        };
        self.away = false;
    }

    /// Whether to answer an offer of the peer that is valid until `expires`,
    /// rather than wait for the answer to this phone's own.
    pub fn yields(&self, expires: Timestamp, now: Timestamp) -> bool {
        let waits = matches!(self.way, Way::Attempt { answered: false, .. });
        // An old one waited for this phone; its sender has given up on it.
        !waits || (!self.first && now <= expires)
    }

    /// The peer answered the offer.
    pub fn answered(&mut self) {
        if let Way::Attempt { answered, .. } = &mut self.way {
            *answered = true;
        }
    }

    /// The channel of the attempt is up.
    pub fn up(&mut self) {
        if let Way::Attempt { number, .. } = self.way {
            self.way = Way::Channel { number };
            self.away = false;
            self.misses = 0;
        }
    }

    /// The offer did not leave this phone: its server is away. That says
    /// nothing about the peer.
    pub fn unsent(&mut self) {
        self.way = Way::Nothing;
        self.away = true;
    }

    /// The attempt or the channel is over.
    pub fn over(&mut self, now: Timestamp) {
        match std::mem::replace(&mut self.way, Way::Nothing) {
            Way::Attempt { ours, answered, .. } => {
                self.away = true;
                if ours {
                    self.misses += 1;
                    self.no_way = answered;
                }
            }
            // Messages wait for a new one, unless it comes later: the last
            // one did not hold for long.
            Way::Channel { .. } => self.away = !self.may_offer(now),
            Way::Nothing => {}
        }
    }

    /// The peer closed the channel: its app is not open any more.
    pub fn left(&mut self, now: Timestamp) {
        self.way = Way::Nothing;
        self.away = true;
        self.tried = Some(now);
    }

    /// This phone gives up what there is, for a reason of its own. That says
    /// nothing against the peer, so the next offer may go at once. Returns
    /// whether the peer was there.
    pub fn hang_up(&mut self) -> bool {
        match std::mem::replace(&mut self.way, Way::Nothing) {
            Way::Nothing => false,
            Way::Attempt { answered, .. } => {
                self.tried = None;
                answered
            }
            Way::Channel { .. } => {
                self.tried = None;
                true
            }
        }
    }

    /// The user opens the chat or the app, or the phone has another network.
    pub fn afresh(&mut self, now: Timestamp) {
        self.misses = 0;
        if self.may_offer(now) {
            self.away = false;
        }
    }

    /// The peer wrote through the server, so its app is open.
    pub fn seen(&mut self) {
        if !self.no_way {
            self.misses = 0;
        }
    }

    /// The peer's app has just opened, as it was asked to tell.
    pub fn showed_up(&mut self) {
        self.misses = 0;
        self.showed_up = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Timestamp = Timestamp::from_millis(1_766_000_000_000);

    fn at(seconds: u64) -> Timestamp {
        START.saturating_add(Duration::from_secs(seconds))
    }

    fn link(first: bool) -> Link {
        Link::new(LinkConfig::default(), first)
    }

    /// Whether messages wait at that time.
    fn waits(link: &mut Link, now: Timestamp) -> bool {
        link.tick(now);
        link.patience().is_some()
    }

    #[test]
    fn messages_wait_two_seconds_for_an_answer_and_three_for_the_channel() {
        let mut link = link(true);
        assert!(link.may_offer(at(0)));
        assert!(!waits(&mut link, at(0)), "nothing is on its way");
        link.offers(1, at(0));
        assert_eq!(link.patience(), Some(at(2)));
        assert!(waits(&mut link, at(1)));
        assert!(!waits(&mut link, at(2)));
        // The answer that comes now changes nothing for them.
        link.answered();
        assert!(!waits(&mut link, at(2)));
        link.up();
        assert!(matches!(link.way, Way::Channel { .. }));

        let mut link = self::link(true);
        link.offers(1, at(0));
        link.answered();
        assert_eq!(link.patience(), Some(at(3)));
        assert!(!waits(&mut link, at(3)));

        // An offer of the peer says that it is there.
        let mut link = self::link(true);
        link.answers(1, at(0));
        assert_eq!(link.patience(), Some(at(3)));
    }

    #[test]
    fn a_peer_that_did_not_answer_is_asked_more_and_more_rarely() {
        for first in [true, false] {
            let mut link = link(first);
            let mut now = START;
            let mut pauses = Vec::new();
            for number in 0..7 {
                assert!(link.may_offer(now));
                link.offers(number, now);
                assert!(waits(&mut link, now) == (number == 0), "later messages do not wait");
                assert_eq!(link.next_offer(), None);
                link.over(now.saturating_add(Duration::from_secs(10)));
                let next = link.next_offer().unwrap();
                pauses.push(next.saturating_duration_since(now).as_secs());
                now = next;
            }
            let turn = if first { 0 } else { 5 };
            assert_eq!(pauses, [30, 60, 120, 240, 480, 480, 480].map(|pause| pause + turn));
        }
    }

    #[test]
    fn an_offer_that_never_left_says_nothing_about_the_peer() {
        for misses in [0, 3] {
            let mut link = link(true);
            link.misses = misses;
            let pause = if misses == 0 { 30 } else { 120 };
            for n in 0..20 {
                let now = at(n * pause);
                assert!(link.may_offer(now));
                link.offers(n, now);
                link.unsent();
                assert_eq!(link.patience(), None, "messages do not wait for the server");
                assert_eq!(link.next_offer(), Some(at((n + 1) * pause)));
            }
        }
    }

    /// By a hundred seconds here, back and ahead again.
    #[test]
    fn nothing_takes_longer_when_the_clock_is_set() {
        let mut link = link(true);
        link.offers(1, at(200));
        link.clock_was_set(-100_000);
        assert!(waits(&mut link, at(101)));
        assert!(!waits(&mut link, at(102)));
        link.over(at(110));
        assert_eq!(link.next_offer(), Some(at(130)));
        link.clock_was_set(100_000);
        assert_eq!(link.next_offer(), Some(at(230)));
    }

    #[test]
    fn opening_the_chat_again_asks_as_if_for_the_first_time() {
        let mut link = link(true);
        for (number, since) in [(1, 0), (2, 30), (3, 90)] {
            link.offers(number, at(since));
            link.over(at(since + 10));
        }
        assert_eq!(link.next_offer(), Some(at(90 + 120)));
        // What the last offer found out still holds.
        link.afresh(at(110));
        assert_eq!(link.next_offer(), Some(at(90 + 30)));
        link.offers(4, at(120));
        assert!(!waits(&mut link, at(120)));
        link.over(at(130));
        link.afresh(at(150));
        link.offers(5, at(150));
        assert!(waits(&mut link, at(150)));
        // It does not disturb an attempt or a channel.
        link.afresh(at(151));
        assert!(waits(&mut link, at(151)));
        link.up();
        link.afresh(at(200));
        assert!(matches!(link.way, Way::Channel { .. }));
    }

    #[test]
    fn a_sign_of_the_peer_brings_the_next_offer_forward() {
        let miss = |link: &mut Link, answered: bool| {
            for (number, since) in [(1, 0), (2, 30), (3, 90)] {
                link.offers(number, at(since));
                if answered {
                    link.answered();
                }
                link.over(at(since + 10));
            }
        };
        let mut link = link(true);
        miss(&mut link, false);
        link.seen();
        assert_eq!(link.next_offer(), Some(at(90 + 30)));
        // Its app opened: it does not know the last offer once that expired.
        link.showed_up();
        assert_eq!(link.next_offer(), Some(at(90 + 10)));
        link.offers(4, at(100));
        link.over(at(110));
        assert_eq!(link.next_offer(), Some(at(100 + 30)));

        // The two phones do not reach each other; that it is there is no
        // news. When its app opens, it may be somewhere else.
        let mut link = self::link(true);
        miss(&mut link, true);
        link.seen();
        assert_eq!(link.next_offer(), Some(at(90 + 120)));
        link.showed_up();
        assert_eq!(link.next_offer(), Some(at(90 + 10)));
        // So may this phone.
        let mut link = self::link(true);
        miss(&mut link, true);
        link.afresh(at(91));
        assert_eq!(link.next_offer(), Some(at(90 + 30)));
    }

    #[test]
    fn of_two_offers_that_cross_that_of_the_first_account_counts() {
        let (mut alice, mut bob) = (link(true), link(false));
        alice.offers(1, at(0));
        bob.offers(1, at(0));
        assert!(!alice.yields(at(10), at(1)));
        assert!(bob.yields(at(10), at(1)));
        // One that waited on the server until Bob's app opened is over.
        assert!(!bob.yields(at(0), at(1)));
        // Alice's came to nothing.
        let mut late = alice.clone();
        late.over(at(9));
        assert!(late.yields(at(10), at(9)));
        // Once the peer answered, it knows this phone's offer: a new one of
        // its own says that it gave up on that.
        alice.answered();
        assert!(alice.yields(at(10), at(1)));
        // Without an offer of its own a phone answers any.
        assert!(link(true).yields(at(10), at(11)));
        alice.answers(2, at(2));
        assert!(alice.yields(at(12), at(3)));
        alice.up();
        assert!(alice.yields(at(20), at(12)), "the peer lost the channel");
    }

    #[test]
    fn a_lost_channel_is_set_up_again_at_once_unless_it_was_short() {
        let mut link = link(true);
        link.offers(1, at(0));
        link.up();
        link.over(at(40));
        assert!(link.may_offer(at(40)));
        link.offers(2, at(40));
        assert!(waits(&mut link, at(40)));
        link.up();
        link.over(at(45));
        assert_eq!(link.next_offer(), Some(at(40 + 30)));
        link.offers(3, at(70));
        assert!(!waits(&mut link, at(70)));

        // What failed before a channel says nothing about the next one.
        let mut link = self::link(true);
        for (number, since) in [(1, 0), (2, 30), (3, 90)] {
            link.offers(number, at(since));
            link.over(at(since + 10));
        }
        link.offers(4, at(210));
        link.up();
        link.over(at(250));
        assert!(link.may_offer(at(250)));

        // The peer said that it goes.
        link.offers(5, at(250));
        link.up();
        link.left(at(500));
        assert_eq!(link.next_offer(), Some(at(530)));
        link.offers(6, at(530));
        assert!(!waits(&mut link, at(530)));
    }

    #[test]
    fn what_comes_of_an_offer_of_the_peer_says_nothing_about_ones_own() {
        let mut link = link(true);
        link.offers(1, at(0));
        link.over(at(10));
        link.answers(2, at(12));
        assert_eq!(link.next_offer(), None);
        link.over(at(42));
        assert_eq!(link.next_offer(), Some(at(30)));
    }

    #[test]
    fn what_this_phone_gives_up_it_may_begin_again_at_once() {
        let mut link = link(true);
        link.offers(1, at(0));
        link.over(at(10));
        assert!(!link.hang_up());
        assert_eq!(link.next_offer(), Some(at(30)), "there was nothing");
        link.offers(2, at(30));
        assert!(!link.hang_up(), "the peer did not answer");
        assert_eq!(link.number(), None);
        assert!(link.may_offer(at(31)));
        link.offers(3, at(31));
        assert!(!waits(&mut link, at(31)), "that was no news of the peer");
        link.answered();
        assert!(link.hang_up());
        link.answers(4, at(32));
        assert!(link.hang_up());
        assert!(link.may_offer(at(33)));
        link.offers(5, at(33));
        assert!(waits(&mut link, at(33)), "the last offer was its own");
        link.up();
        assert!(link.hang_up());
        assert!(link.may_offer(at(34)));

        // Before the channel came up, messages did not wait any more.
        link.offers(6, at(34));
        assert!(!waits(&mut link, at(37)));
        link.up();
        link.hang_up();
        link.offers(7, at(60));
        assert!(waits(&mut link, at(60)), "the peer was there");
    }
}
