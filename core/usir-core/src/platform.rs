// SPDX-License-Identifier: AGPL-3.0-only

//! Real implementations of the basic interfaces.

use std::time::Duration;

use async_trait::async_trait;
use rustix::time::{ClockId, clock_gettime};
use usir_types::{Clock, Rng, Timestamp};

/// The clock of the system that nobody sets and that goes on while the device
/// sleeps. On Linux the monotonic one stops then.
#[cfg(any(target_os = "linux", target_os = "android"))]
const SINCE_BOOT: ClockId = ClockId::Boottime;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SINCE_BOOT: ClockId = ClockId::Monotonic;

/// The system clock and tokio's timer. Needs a tokio runtime with the time
/// driver enabled. The only code allowed to read the system clock directly.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

#[async_trait]
impl Clock for SystemClock {
    #[allow(clippy::disallowed_methods, reason = "the one real clock")]
    fn now(&self) -> Timestamp {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp::from_millis(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
    }

    fn uptime(&self) -> Duration {
        let since_boot = Duration::try_from(clock_gettime(SINCE_BOOT)).unwrap_or_default();
        Duration::from_millis(u64::try_from(since_boot.as_millis()).unwrap_or(u64::MAX))
    }

    #[allow(clippy::disallowed_methods, reason = "the one real clock")]
    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }
}

/// The operating system's cryptographically secure random generator.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsRng;

impl Rng for OsRng {
    fn fill_bytes(&self, dest: &mut [u8]) {
        // Failing here means the platform has no secure randomness; nothing
        // may continue without it.
        if let Err(err) = getrandom::fill(dest) {
            panic!("the operating system's random generator failed: {err}");
        }
    }
}

/// Installs aws-lc-rs as the process-wide rustls provider. Call once at
/// startup before any TLS connection; later calls do nothing, so tests may
/// call it in every case.
pub fn install_tls_provider() {
    // Fails only when a provider is already installed.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn system_clock_sleeps_on_tokio_time() {
        let before = tokio::time::Instant::now();
        SystemClock.sleep(Duration::from_secs(5)).await;
        assert!(before.elapsed() >= Duration::from_secs(5));
        assert!(SystemClock.now().as_millis() > 1_700_000_000_000);
    }

    #[test]
    fn the_uptime_is_that_of_the_device() {
        let before = SystemClock.uptime();
        std::thread::sleep(Duration::from_millis(5));
        let passed = SystemClock.uptime().saturating_sub(before);
        assert!((Duration::from_millis(5)..Duration::from_secs(60)).contains(&passed));
        // Not the time since 1970, which moves with the clock.
        let year = Duration::from_secs(365 * 24 * 60 * 60);
        assert!(!before.is_zero() && before < 20 * year);
    }

    #[test]
    fn os_rng_fills_bytes() {
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        OsRng.fill_bytes(&mut a);
        OsRng.fill_bytes(&mut b);
        assert_ne!(a, b);
    }

    #[test]
    fn tls_provider_installs_twice() {
        install_tls_provider();
        install_tls_provider();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
