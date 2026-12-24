// SPDX-License-Identifier: AGPL-3.0-only

//! What the app knows about the phone it runs on, and tells the core library.

use futures::StreamExt;
use futures::stream::{self, BoxStream};
use tokio::sync::watch;
use usir_types::{AppLifecycle, Connectivity, LifecycleState, NetworkState};

/// The real [`AppLifecycle`] and [`Connectivity`]. The app says how both are
/// when it opens the core library, and every change from then on (C1
/// `HostServices`). A clone is the same phone.
#[derive(Clone, Debug)]
pub struct Host {
    lifecycle: watch::Sender<LifecycleState>,
    network: watch::Sender<NetworkState>,
}

impl Host {
    /// How both are now.
    pub fn new(lifecycle: LifecycleState, network: NetworkState) -> Self {
        Self {
            lifecycle: watch::Sender::new(lifecycle),
            network: watch::Sender::new(network),
        }
    }

    /// The app went to the foreground or the background. Nothing happens when
    /// it is there already.
    pub fn set_lifecycle(&self, state: LifecycleState) {
        self.lifecycle.send_if_modified(|now| {
            // An app that is being suspended is in the background as well.
            let is_background = [state, *now] == [LifecycleState::Background, LifecycleState::Suspending];
            let differs = *now != state && !is_background;
            if differs {
                *now = state;
            }
            differs
        });
    }

    /// The system is about to suspend the app. Nothing happens when that is
    /// in front again.
    pub(crate) fn suspend(&self) {
        self.lifecycle.send_if_modified(|now| {
            let is_away = *now == LifecycleState::Background;
            if is_away {
                *now = LifecycleState::Suspending;
            }
            is_away
        });
    }

    /// The phone has another network, or none. Nothing happens when it is the
    /// same.
    pub fn set_network(&self, state: NetworkState) {
        self.network.send_if_modified(|now| {
            let differs = *now != state;
            *now = state;
            differs
        });
    }

    /// Follows [`AppLifecycle`] for whoever must not miss that it was another
    /// one for a moment.
    pub(crate) fn lifecycle(&self) -> watch::Receiver<LifecycleState> {
        self.lifecycle.subscribe()
    }

    /// Follows [`Connectivity`] in the same way.
    pub(crate) fn network(&self) -> watch::Receiver<NetworkState> {
        self.network.subscribe()
    }
}

impl AppLifecycle for Host {
    fn current(&self) -> LifecycleState {
        *self.lifecycle.borrow()
    }

    fn subscribe(&self) -> BoxStream<'static, LifecycleState> {
        follow(self.lifecycle.subscribe())
    }
}

impl Connectivity for Host {
    fn current(&self) -> NetworkState {
        *self.network.borrow()
    }

    fn subscribe(&self) -> BoxStream<'static, NetworkState> {
        follow(self.network.subscribe())
    }
}

/// The state now, then every change. Changes that come faster than they are
/// taken are one, which can end where it began.
fn follow<T: Copy + Send + Sync + 'static>(mut states: watch::Receiver<T>) -> BoxStream<'static, T> {
    states.mark_changed();
    let states = stream::unfold(states, |mut states| async {
        states.changed().await.ok()?;
        let state = *states.borrow_and_update();
        Some((state, states))
    });
    states.boxed()
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;

    use super::*;

    #[test]
    fn followers_get_what_the_app_says() {
        let host = Host::new(LifecycleState::Foreground, NetworkState::Wifi);
        let mut lifecycle = AppLifecycle::subscribe(&host);
        let mut network = Connectivity::subscribe(&host);
        assert_eq!(lifecycle.next().now_or_never(), Some(Some(LifecycleState::Foreground)));
        assert_eq!(network.next().now_or_never(), Some(Some(NetworkState::Wifi)));

        host.set_lifecycle(LifecycleState::Foreground);
        host.set_network(NetworkState::Wifi);
        assert_eq!(lifecycle.next().now_or_never(), None);
        assert_eq!(network.next().now_or_never(), None);

        host.set_lifecycle(LifecycleState::Background);
        host.set_network(NetworkState::Offline);
        assert_eq!(AppLifecycle::current(&host), LifecycleState::Background);
        assert_eq!(Connectivity::current(&host), NetworkState::Offline);
        assert_eq!(lifecycle.next().now_or_never(), Some(Some(LifecycleState::Background)));
        assert_eq!(network.next().now_or_never(), Some(Some(NetworkState::Offline)));

        // It was gone for a moment.
        host.set_network(NetworkState::Cellular);
        host.set_network(NetworkState::Offline);
        assert_eq!(network.next().now_or_never(), Some(Some(NetworkState::Offline)));
        assert_eq!(network.next().now_or_never(), None);

        drop(host);
        assert_eq!(lifecycle.next().now_or_never(), Some(None));
        assert_eq!(network.next().now_or_never(), Some(None));
    }

    #[test]
    fn only_an_app_that_is_away_is_suspended_and_until_it_is_back() {
        let host = Host::new(LifecycleState::Foreground, NetworkState::Wifi);
        host.suspend();
        assert_eq!(AppLifecycle::current(&host), LifecycleState::Foreground);

        host.set_lifecycle(LifecycleState::Background);
        host.suspend();
        assert_eq!(AppLifecycle::current(&host), LifecycleState::Suspending);
        let mut lifecycle = host.lifecycle();
        lifecycle.mark_unchanged();
        host.set_lifecycle(LifecycleState::Background);
        host.suspend();
        assert!(!lifecycle.has_changed().unwrap());
        assert_eq!(AppLifecycle::current(&host), LifecycleState::Suspending);

        host.set_lifecycle(LifecycleState::Foreground);
        assert_eq!(AppLifecycle::current(&host), LifecycleState::Foreground);
    }
}
