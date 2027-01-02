// SPDX-License-Identifier: AGPL-3.0-only

//! In-memory limits.
//!
//! What a limit counts by decides whom it can shut out. The server names in a
//! request are claims that anyone can make: a limit that all callers share for
//! one name lets any of them use it up for that server. So every caller has a
//! share of its own, and the limit of a name is several times as high. It is
//! only there so that nobody can turn the directory against that server.
//!
//! Callers are servers, but their addresses still must not end up anywhere:
//! an address is only used as input to an HMAC whose key is random per
//! process ([`Callers`]), the resulting [`Caller`] lives in memory, and
//! everything is gone when the process restarts. Addresses are never logged or
//! stored.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

use crate::clock::Clock;

type Key = [u8; 16];

/// A /48 of IPv6 addresses gets as much as this many callers. Tunnel brokers and
/// hosting companies hand out whole /48s, so that counting each of its 65536 /64s
/// alone would be no limit; and unrelated servers of one hosting company can share
/// one, so it gets more than a single caller.
pub const CALLERS_PER_SITE: u32 = 4;

/// Full buckets are dropped once the table grows this large, and again each time it
/// has doubled since.
const PRUNE_ABOVE: usize = 10_000;

fn short(digest: &[u8]) -> Key {
    let mut key = [0u8; 16];
    key.copy_from_slice(&digest[..16]);
    key
}

/// A caller as the limits know it: never its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Caller {
    /// Its address. IPv6 addresses count per /64, since one host usually has a
    /// whole /64.
    host: Key,
    /// The /48 of an IPv6 address.
    site: Option<Key>,
}

impl Caller {
    /// What the caller counts against, each with the number of shares it has.
    fn shares(&self) -> impl Iterator<Item = (Key, u32)> {
        let site = self.site.map(|key| (key, CALLERS_PER_SITE));
        std::iter::once((self.host, 1)).chain(site)
    }
}

/// Turns addresses into [`Caller`]s.
pub struct Callers {
    secret: [u8; 32],
}

impl Default for Callers {
    fn default() -> Self {
        let mut secret = [0u8; 32];
        rand::fill(&mut secret[..]);
        Callers { secret }
    }
}

impl Callers {
    pub fn of(&self, ip: IpAddr) -> Caller {
        let v4 = match ip {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(v6) => v6.to_ipv4_mapped(),
        };
        match (v4, ip) {
            (Some(v4), _) | (None, IpAddr::V4(v4)) => Caller {
                host: self.key(b"ip", &v4.octets()),
                site: None,
            },
            (None, IpAddr::V6(v6)) => Caller {
                host: self.key(b"ip", &v6.octets()[..8]),
                site: Some(self.key(b"site", &v6.octets()[..6])),
            },
        }
    }

    fn key(&self, domain: &[u8], value: &[u8]) -> Key {
        // The HMAC key is 32 bytes, which HMAC always accepts.
        let mut mac = match <Hmac<Sha256> as KeyInit>::new_from_slice(&self.secret) {
            Ok(mac) => mac,
            Err(_) => unreachable!("HMAC takes keys of any length"),
        };
        mac.update(domain);
        mac.update(&[0]);
        mac.update(value);
        short(&mac.finalize().into_bytes())
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    /// What is left; less than nothing after [`RateLimiter::charge`].
    left: f64,
    updated_ms: i64,
    shares: u32,
}

#[derive(Default)]
struct Buckets {
    table: HashMap<Key, Bucket>,
    prune_above: usize,
}

/// A token bucket per caller or name: `amount` at once, refilled over
/// `period_ms`.
pub struct RateLimiter {
    amount: f64,
    per_ms: f64,
    clock: Arc<dyn Clock>,
    buckets: Mutex<Buckets>,
}

impl RateLimiter {
    /// Zero for `amount` disables the limit.
    pub fn new(amount: u64, period_ms: i64, clock: Arc<dyn Clock>) -> Self {
        let amount = amount as f64;
        let per_ms = if period_ms > 0 {
            amount / period_ms as f64
        } else {
            0.0
        };
        RateLimiter {
            amount,
            per_ms,
            clock,
            buckets: Mutex::new(Buckets::default()),
        }
    }

    /// Takes one for the caller; `Err(retry_after_ms)` when none is left. A refused
    /// request takes nothing, so that a caller over its own limit does not use up
    /// what its /48 has.
    pub fn check(&self, caller: Caller) -> Result<(), u64> {
        self.take(caller.shares(), 1.0)
    }

    /// Takes one for a name, such as a server name, whoever calls.
    pub fn check_name(&self, name: &str) -> Result<(), u64> {
        let key = short(&Sha256::digest(name.as_bytes()));
        self.take(std::iter::once((key, 1)), 1.0)
    }

    /// Whether the caller has anything left, without taking it.
    pub fn has_left(&self, caller: Caller) -> Result<(), u64> {
        self.take(caller.shares(), 0.0)
    }

    /// Takes `amount` whether or not that much is left, for what is only known when it
    /// is too late to refuse. The caller is let in again once it has made up for it.
    pub fn charge(&self, caller: Caller, amount: u64) {
        if self.amount <= 0.0 {
            return;
        }
        let now = self.clock.now_ms();
        let mut buckets = self.buckets();
        for (key, shares) in caller.shares() {
            let left = self.left(&buckets.table, &key, shares, now);
            self.put(&mut buckets, key, shares, left - amount as f64, now);
        }
    }

    fn buckets(&self) -> MutexGuard<'_, Buckets> {
        self.buckets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn left(&self, table: &HashMap<Key, Bucket>, key: &Key, shares: u32, now: i64) -> f64 {
        let full = self.amount * f64::from(shares);
        match table.get(key) {
            None => full,
            Some(b) => {
                let elapsed = (now - b.updated_ms).max(0) as f64;
                (b.left + elapsed * self.per_ms * f64::from(shares)).min(full)
            }
        }
    }

    fn put(&self, buckets: &mut Buckets, key: Key, shares: u32, left: f64, now: i64) {
        if buckets.table.len() > buckets.prune_above.max(PRUNE_ABOVE) {
            let table = std::mem::take(&mut buckets.table);
            let kept: HashMap<Key, Bucket> = table
                .iter()
                .filter(|(k, b)| {
                    self.left(&table, k, b.shares, now) < self.amount * f64::from(b.shares)
                })
                .map(|(k, b)| (*k, *b))
                .collect();
            buckets.prune_above = kept.len() * 2;
            buckets.table = kept;
        }
        buckets.table.insert(
            key,
            Bucket {
                left,
                updated_ms: now,
                shares,
            },
        );
    }

    fn take(&self, shares: impl Iterator<Item = (Key, u32)>, cost: f64) -> Result<(), u64> {
        if self.amount <= 0.0 {
            return Ok(());
        }
        let now = self.clock.now_ms();
        let mut buckets = self.buckets();
        let mut taken = Vec::with_capacity(2);
        let mut wait_ms = 0;
        for (key, shares) in shares {
            let left = self.left(&buckets.table, &key, shares, now);
            // One is what every request needs, also to be let in when it costs nothing.
            let missing = cost.max(1.0) - left;
            if missing > 0.0 {
                let per_ms = self.per_ms * f64::from(shares);
                wait_ms = wait_ms.max(if per_ms > 0.0 {
                    (missing / per_ms).ceil() as u64
                } else {
                    u64::MAX
                });
            }
            taken.push((key, shares, left - cost));
        }
        if wait_ms > 0 {
            return Err(wait_ms);
        }
        if cost > 0.0 {
            for (key, shares, left) in taken {
                self.put(&mut buckets, key, shares, left, now);
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn known(&self) -> usize {
        self.buckets().table.len()
    }
}

#[derive(Default)]
struct Used {
    all: usize,
    by_caller: HashMap<Key, usize>,
}

/// Places that callers hold for a while and give back: so many in all, and so many
/// for one caller.
pub struct Places {
    total: usize,
    per_caller: usize,
    used: Mutex<Used>,
}

impl Places {
    pub fn new(total: usize, per_caller: usize) -> Arc<Self> {
        Arc::new(Places {
            total,
            per_caller,
            used: Mutex::new(Used::default()),
        })
    }

    fn used(&self) -> MutexGuard<'_, Used> {
        self.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A place until it is dropped; None when all are taken, or as many as the caller
    /// may have. Without a caller only the total counts.
    pub fn take(self: &Arc<Self>, caller: Option<Caller>) -> Option<Place> {
        let mut used = self.used();
        if used.all >= self.total {
            return None;
        }
        let keys: Vec<(Key, u32)> = caller.iter().flat_map(Caller::shares).collect();
        let full = keys.iter().any(|(key, shares)| {
            let most = self.per_caller.saturating_mul(*shares as usize);
            used.by_caller.get(key).copied().unwrap_or(0) >= most
        });
        if full {
            return None;
        }
        used.all += 1;
        for (key, _) in &keys {
            *used.by_caller.entry(*key).or_insert(0) += 1;
        }
        Some(Place {
            places: Arc::clone(self),
            caller,
        })
    }
}

/// One of the [`Places`], given back when it is dropped.
pub struct Place {
    places: Arc<Places>,
    caller: Option<Caller>,
}

impl Place {
    pub fn caller(&self) -> Option<Caller> {
        self.caller
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut used = self.places.used();
        used.all = used.all.saturating_sub(1);
        for (key, _) in self.caller.iter().flat_map(Caller::shares) {
            if let Some(n) = used.by_caller.get_mut(&key) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    used.by_caller.remove(&key);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    fn caller(callers: &Callers, ip: &str) -> Caller {
        callers.of(ip.parse().expect("ip"))
    }

    #[test]
    fn buckets_refill_over_time() {
        let clock = ManualClock::new(1_000_000);
        let limiter = RateLimiter::new(3, 60_000, Arc::new(clock.clone()));
        let callers = Callers::default();
        let one = caller(&callers, "203.0.113.7");
        for _ in 0..3 {
            assert_eq!(limiter.check(one), Ok(()));
        }
        assert_eq!(limiter.check(one), Err(20_000));
        // Another address has its own bucket; the same one as IPv6 writes it has not.
        assert_eq!(limiter.check(caller(&callers, "203.0.113.8")), Ok(()));
        assert!(
            limiter
                .check(caller(&callers, "::ffff:203.0.113.7"))
                .is_err()
        );
        clock.advance(20_000);
        assert_eq!(limiter.check(one), Ok(()));
        assert!(limiter.check(one).is_err());
    }

    #[test]
    fn ipv6_counts_per_64_and_a_48_as_a_few_callers() {
        let clock = ManualClock::new(0);
        let limiter = RateLimiter::new(2, 60_000, Arc::new(clock.clone()));
        let callers = Callers::default();
        let first = caller(&callers, "2001:db8:1:2::1");
        assert_eq!(limiter.check(first), Ok(()));
        assert_eq!(
            limiter.check(caller(&callers, "2001:db8:1:2:ffff::9")),
            Ok(())
        );
        // However often the first /64 is refused, its neighbours in the /48 keep what
        // is left of the /48's eight.
        for _ in 0..20 {
            assert!(limiter.check(first).is_err());
        }
        let mut allowed = 2;
        for net in 3..100 {
            let ip = format!("2001:db8:1:{net:x}::1");
            allowed += usize::from(limiter.check(caller(&callers, &ip)).is_ok());
        }
        assert_eq!(allowed, 2 * CALLERS_PER_SITE as usize);
        // One that has had nothing yet waits for the /48 alone, which gets four times as much.
        let fresh = caller(&callers, "2001:db8:1:1000::1");
        assert_eq!(limiter.check(fresh), Err(60_000 / 8));
        // Another /48 has its own.
        assert_eq!(limiter.check(caller(&callers, "2001:db8:2:3::1")), Ok(()));
        clock.advance(60_000);
        assert_eq!(limiter.check(first), Ok(()));
    }

    #[test]
    fn names_and_zero_limits() {
        let clock = ManualClock::new(0);
        let limiter = RateLimiter::new(1, 3_600_000, Arc::new(clock.clone()));
        assert_eq!(limiter.check_name("a.example"), Ok(()));
        assert!(limiter.check_name("a.example").is_err());
        assert_eq!(limiter.check_name("b.example"), Ok(()));
        let unlimited = RateLimiter::new(0, 60_000, Arc::new(clock));
        let one = caller(&Callers::default(), "203.0.113.7");
        for _ in 0..100 {
            assert_eq!(unlimited.check_name("a.example"), Ok(()));
            assert_eq!(unlimited.check(one), Ok(()));
        }
        unlimited.charge(one, 1_000);
        assert_eq!(unlimited.has_left(one), Ok(()));
    }

    #[test]
    fn what_was_charged_too_much_is_made_up_for() {
        let clock = ManualClock::new(0);
        let limiter = RateLimiter::new(1_000, 1_000_000, Arc::new(clock.clone()));
        let callers = Callers::default();
        let one = caller(&callers, "203.0.113.7");
        for _ in 0..3 {
            assert_eq!(limiter.has_left(one), Ok(()), "asking takes nothing");
        }
        limiter.charge(one, 900);
        assert_eq!(limiter.has_left(one), Ok(()));
        limiter.charge(one, 600);
        // 500 over: 501 to go until there is one.
        assert_eq!(limiter.has_left(one), Err(501_000));
        assert_eq!(limiter.has_left(caller(&callers, "203.0.113.8")), Ok(()));
        clock.advance(501_000);
        assert_eq!(limiter.has_left(one), Ok(()));
        clock.advance(10_000_000);
        limiter.charge(one, 999);
        assert_eq!(limiter.has_left(one), Ok(()), "never more than the amount");
        limiter.charge(one, 1);
        assert!(limiter.has_left(one).is_err());
    }

    #[test]
    fn full_buckets_are_forgotten() {
        let clock = ManualClock::new(0);
        let limiter = RateLimiter::new(2, 1_000, Arc::new(clock.clone()));
        for n in 0..=PRUNE_ABOVE {
            assert_eq!(limiter.check_name(&format!("s{n}.example")), Ok(()));
        }
        assert_eq!(limiter.known(), PRUNE_ABOVE + 1);
        // All of them are full again after half a second.
        clock.advance(500);
        assert_eq!(limiter.check_name("another.example"), Ok(()));
        assert_eq!(limiter.known(), 1);
        // A /48 is not full before it has all of its own share again.
        clock.advance(500);
        for n in 1..PRUNE_ABOVE - 1 {
            assert_eq!(limiter.check_name(&format!("s{n}.example")), Ok(()));
        }
        clock.advance(500);
        let site = caller(&Callers::default(), "2001:db8:1:2::1");
        assert_eq!(limiter.check(site), Ok(()));
        assert_eq!(limiter.known(), PRUNE_ABOVE + 1);
        assert_eq!(limiter.check_name("another.example"), Ok(()));
        assert_eq!(limiter.known(), 3, "the /64, its /48 and the last name");
        // While none is, the table is not gone through each time.
        for n in 0..PRUNE_ABOVE * 3 {
            assert_eq!(limiter.check_name(&format!("t{n}.example")), Ok(()));
        }
        assert_eq!(limiter.known(), PRUNE_ABOVE * 3 + 3);
    }

    #[test]
    fn places_are_shared_out_and_given_back() {
        let callers = Callers::default();
        let one = Some(caller(&callers, "203.0.113.7"));
        let two = Some(caller(&callers, "203.0.113.8"));
        let places = Places::new(5, 2);
        let first = places.take(one).expect("place");
        assert_eq!(first.caller(), one);
        let _second = places.take(one).expect("place");
        assert!(places.take(one).is_none(), "one caller has two at most");
        let _third = places.take(two).expect("place");
        let _fourth = places.take(None).expect("place");
        let _fifth = places.take(None).expect("no caller, no share");
        assert!(places.take(two).is_none(), "all five are taken");
        drop(first);
        assert!(places.take(one).is_some());
        // A /48 has the places of four callers.
        let places = Places::new(100, 2);
        let held: Vec<Place> = (0..50)
            .filter_map(|n| places.take(Some(caller(&callers, &format!("2001:db8:1:{n:x}::1")))))
            .collect();
        assert_eq!(held.len(), 2 * CALLERS_PER_SITE as usize);
        drop(held);
        assert!(places.used().by_caller.is_empty());
        assert_eq!(places.used().all, 0);
    }
}
