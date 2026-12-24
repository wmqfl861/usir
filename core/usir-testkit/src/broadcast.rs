// SPDX-License-Identifier: AGPL-3.0-only

//! Fan-out to subscribers, for the subscriptions of the fakes.

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::stream::{BoxStream, StreamExt};

/// The senders of all live subscriptions. Callers keep it behind their own
/// lock, so that a subscription and the state it starts from stay consistent.
pub(crate) struct Subscribers<T> {
    senders: Vec<UnboundedSender<T>>,
}

impl<T> Default for Subscribers<T> {
    fn default() -> Self {
        Self { senders: Vec::new() }
    }
}

impl<T: Clone + Send + 'static> Subscribers<T> {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A new subscription that first yields `initial`, in order.
    pub(crate) fn subscribe(&mut self, initial: impl IntoIterator<Item = T>) -> BoxStream<'static, T> {
        let (sender, receiver) = unbounded();
        for item in initial {
            // Cannot fail: the receiver is still here.
            let _ = sender.unbounded_send(item);
        }
        self.senders.push(sender);
        receiver.boxed()
    }

    /// Sends `item` to every subscription and forgets the dropped ones.
    pub(crate) fn send(&mut self, item: &T) {
        self.senders
            .retain(|sender| sender.unbounded_send(item.clone()).is_ok());
    }
}
