// SPDX-License-Identifier: AGPL-3.0-only

//! Fakes of the platform interfaces (WP3): random numbers, the secure key
//! store, network state and foreground/background.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use async_trait::async_trait;
use futures::stream::BoxStream;
use usir_types::{AppLifecycle, Connectivity, LifecycleState, NetworkState, Result, Rng, SecretBytes, SecretStore};

use crate::broadcast::Subscribers;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A reproducible [`Rng`] (SplitMix64). Not cryptographically secure: tests
/// only, so that random behaviour such as frame loss can be replayed from a
/// seed.
pub struct SeededRng {
    state: Mutex<u64>,
}

impl SeededRng {
    /// A generator that always yields the same sequence for `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            state: Mutex::new(seed),
        }
    }
}

impl Rng for SeededRng {
    fn fill_bytes(&self, dest: &mut [u8]) {
        let mut state = lock(&self.state);
        for chunk in dest.chunks_mut(8) {
            *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = *state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            chunk.copy_from_slice(&z.to_le_bytes()[..chunk.len()]);
        }
    }
}

/// A [`SecretStore`] in memory.
#[derive(Default)]
pub struct MemorySecretStore {
    secrets: Mutex<HashMap<String, SecretBytes>>,
}

impl MemorySecretStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// The names of all stored secrets, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = lock(&self.secrets).keys().cloned().collect();
        names.sort();
        names
    }
}

#[async_trait]
impl SecretStore for MemorySecretStore {
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
        Ok(lock(&self.secrets).get(name).cloned())
    }

    async fn put(&self, name: &str, secret: SecretBytes) -> Result<()> {
        lock(&self.secrets).insert(name.to_owned(), secret);
        Ok(())
    }

    async fn delete(&self, name: &str) -> Result<()> {
        lock(&self.secrets).remove(name);
        Ok(())
    }
}

/// A value that tests set and subscribers follow.
struct Watched<T> {
    value: T,
    subscribers: Subscribers<T>,
}

impl<T: Copy + PartialEq + Send + 'static> Watched<T> {
    fn new(value: T) -> Mutex<Self> {
        Mutex::new(Self {
            value,
            subscribers: Subscribers::new(),
        })
    }

    fn set(&mut self, value: T) {
        if self.value != value {
            self.value = value;
            self.subscribers.send(&value);
        }
    }

    fn subscribe(&mut self) -> BoxStream<'static, T> {
        let value = self.value;
        self.subscribers.subscribe([value])
    }
}

/// A [`Connectivity`] that tests switch by hand.
pub struct ManualConnectivity {
    state: Mutex<Watched<NetworkState>>,
}

impl ManualConnectivity {
    /// Starts in `state`.
    pub fn new(state: NetworkState) -> Self {
        Self {
            state: Watched::new(state),
        }
    }

    /// Switches to `state`; subscribers see it if it differs.
    pub fn set(&self, state: NetworkState) {
        lock(&self.state).set(state);
    }
}

impl Default for ManualConnectivity {
    fn default() -> Self {
        Self::new(NetworkState::Wifi)
    }
}

impl Connectivity for ManualConnectivity {
    fn current(&self) -> NetworkState {
        lock(&self.state).value
    }

    fn subscribe(&self) -> BoxStream<'static, NetworkState> {
        lock(&self.state).subscribe()
    }
}

/// An [`AppLifecycle`] that tests switch by hand.
pub struct ManualLifecycle {
    state: Mutex<Watched<LifecycleState>>,
}

impl ManualLifecycle {
    /// Starts in `state`.
    pub fn new(state: LifecycleState) -> Self {
        Self {
            state: Watched::new(state),
        }
    }

    /// Switches to `state`; subscribers see it if it differs.
    pub fn set(&self, state: LifecycleState) {
        lock(&self.state).set(state);
    }
}

impl Default for ManualLifecycle {
    fn default() -> Self {
        Self::new(LifecycleState::Foreground)
    }
}

impl AppLifecycle for ManualLifecycle {
    fn current(&self) -> LifecycleState {
        lock(&self.state).value
    }

    fn subscribe(&self) -> BoxStream<'static, LifecycleState> {
        lock(&self.state).subscribe()
    }
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;
    use futures::executor::block_on;

    use super::*;

    #[test]
    fn seeded_rng_replays_from_its_seed() {
        let (a, b, c) = (SeededRng::new(7), SeededRng::new(7), SeededRng::new(8));
        let mut bytes = [0u8; 13];
        a.fill_bytes(&mut bytes);
        let mut again = [0u8; 13];
        b.fill_bytes(&mut again);
        assert_eq!(bytes, again);
        assert_ne!(a.next_u64(), c.next_u64());
        assert!((0.0..1.0).contains(&a.next_f64()));
    }

    #[test]
    fn secret_store_keeps_named_secrets() {
        let store = MemorySecretStore::new();
        block_on(async {
            store.put("archive_key", SecretBytes::new(vec![1, 2])).await.unwrap();
            assert_eq!(store.get("archive_key").await.unwrap().unwrap().expose(), [1, 2]);
            store.delete("archive_key").await.unwrap();
            store.delete("archive_key").await.unwrap();
            assert!(store.get("archive_key").await.unwrap().is_none());
        });
    }

    #[test]
    fn subscriptions_start_with_the_current_state() {
        let network = ManualConnectivity::default();
        let mut changes = network.subscribe();
        network.set(NetworkState::Wifi);
        network.set(NetworkState::Offline);
        assert_eq!(network.current(), NetworkState::Offline);
        block_on(async {
            assert_eq!(changes.next().await, Some(NetworkState::Wifi));
            assert_eq!(changes.next().await, Some(NetworkState::Offline));
        });

        let lifecycle = ManualLifecycle::default();
        lifecycle.set(LifecycleState::Background);
        let mut changes = lifecycle.subscribe();
        assert_eq!(block_on(changes.next()), Some(LifecycleState::Background));
    }
}
