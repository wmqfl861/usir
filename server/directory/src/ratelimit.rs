// SPDX-License-Identifier: AGPL-3.0-only

//! In-memory rate limits.
//!
//! Callers are servers, but their addresses still must not end up anywhere:
//! an address is only used as input to an HMAC whose key is random per
//! process, the resulting key lives in memory, and everything is gone when the
//! process restarts. Addresses are never logged or stored.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::clock::Clock;

type Key = [u8; 16];

/// Buckets that are full again are dropped once the table grows this large.
const PRUNE_ABOVE: usize = 10_000;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    updated_ms: i64,
}

/// A token bucket per key: `burst` requests at once, refilled at
/// `burst / period_ms`.
pub struct RateLimiter {
    secret: [u8; 32],
    burst: f64,
    per_ms: f64,
    clock: Arc<dyn Clock>,
    buckets: Mutex<HashMap<Key, Bucket>>,
}

impl RateLimiter {
    /// `per_period` requests per `period_ms`. Zero disables the limit.
    pub fn new(per_period: u32, period_ms: i64, clock: Arc<dyn Clock>) -> Self {
        let mut secret = [0u8; 32];
        rand::fill(&mut secret[..]);
        let burst = f64::from(per_period);
        let per_ms = if period_ms > 0 {
            burst / period_ms as f64
        } else {
            0.0
        };
        RateLimiter {
            secret,
            burst,
            per_ms,
            clock,
            buckets: Mutex::new(HashMap::new()),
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
        let digest = mac.finalize().into_bytes();
        let mut key = [0u8; 16];
        key.copy_from_slice(&digest[..16]);
        key
    }

    /// Takes one token for an address. IPv6 addresses count per /64, since
    /// one host usually has a whole /64.
    pub fn check_ip(&self, ip: IpAddr) -> Result<(), u64> {
        let bytes: Vec<u8> = match ip {
            IpAddr::V4(v4) => v4.octets().to_vec(),
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => v4.octets().to_vec(),
                None => v6.octets()[..8].to_vec(),
            },
        };
        let key = self.key(b"ip", &bytes);
        self.take(key)
    }

    /// Takes one token for a name, such as a server name.
    pub fn check_name(&self, name: &str) -> Result<(), u64> {
        let key = self.key(b"name", name.as_bytes());
        self.take(key)
    }

    /// `Err(retry_after_ms)` when the bucket is empty.
    fn take(&self, key: Key) -> Result<(), u64> {
        if self.burst <= 0.0 {
            return Ok(());
        }
        let now = self.clock.now_ms();
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if buckets.len() > PRUNE_ABOVE {
            let (burst, per_ms) = (self.burst, self.per_ms);
            buckets.retain(|_, b| b.tokens + (now - b.updated_ms).max(0) as f64 * per_ms < burst);
        }
        let bucket = buckets.entry(key).or_insert(Bucket {
            tokens: self.burst,
            updated_ms: now,
        });
        let elapsed = (now - bucket.updated_ms).max(0) as f64;
        bucket.tokens = (bucket.tokens + elapsed * self.per_ms).min(self.burst);
        bucket.updated_ms = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else if self.per_ms > 0.0 {
            Err(((1.0 - bucket.tokens) / self.per_ms).ceil() as u64)
        } else {
            Err(u64::MAX)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    #[test]
    fn buckets_refill_over_time() {
        let clock = ManualClock::new(1_000_000);
        let limiter = RateLimiter::new(3, 60_000, Arc::new(clock.clone()));
        let ip: IpAddr = "203.0.113.7".parse().expect("ip");
        for _ in 0..3 {
            assert_eq!(limiter.check_ip(ip), Ok(()));
        }
        let retry = limiter.check_ip(ip).expect_err("limited");
        assert_eq!(retry, 20_000);
        // Another address has its own bucket.
        assert_eq!(limiter.check_ip("203.0.113.8".parse().expect("ip")), Ok(()));
        clock.advance(20_000);
        assert_eq!(limiter.check_ip(ip), Ok(()));
        assert!(limiter.check_ip(ip).is_err());
    }

    #[test]
    fn ipv6_counts_per_64() {
        let clock = ManualClock::new(0);
        let limiter = RateLimiter::new(1, 60_000, Arc::new(clock));
        assert_eq!(
            limiter.check_ip("2001:db8:1:2::1".parse().expect("ip")),
            Ok(())
        );
        assert!(
            limiter
                .check_ip("2001:db8:1:2:ffff::9".parse().expect("ip"))
                .is_err()
        );
        assert_eq!(
            limiter.check_ip("2001:db8:1:3::1".parse().expect("ip")),
            Ok(())
        );
    }

    #[test]
    fn names_and_zero_limits() {
        let clock = ManualClock::new(0);
        let limiter = RateLimiter::new(1, 3_600_000, Arc::new(clock.clone()));
        assert_eq!(limiter.check_name("a.example"), Ok(()));
        assert!(limiter.check_name("a.example").is_err());
        assert_eq!(limiter.check_name("b.example"), Ok(()));
        let unlimited = RateLimiter::new(0, 60_000, Arc::new(clock));
        for _ in 0..100 {
            assert_eq!(unlimited.check_name("a.example"), Ok(()));
        }
    }
}
