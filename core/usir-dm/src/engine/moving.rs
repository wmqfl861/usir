// SPDX-License-Identifier: AGPL-3.0-only

//! How much of the files has gone over the channels so far, for the app.
//!
//! What carries them counts, and whoever wants to know looks: that is many
//! times a second, so it does not go through the engine.

use std::collections::BTreeMap;

use futures::StreamExt;
use futures::stream::{BoxStream, unfold};
use tokio::sync::watch;

use super::files::Key;

/// How much of the file of a message has gone over a channel
/// ([`Engine::transfer`](super::Engine::transfer)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    /// How many bytes have, also over the channels before this one.
    pub done: u64,
    /// How many there are.
    pub total: u64,
    /// The peer's phone gets it, and not this one.
    pub leaves: bool,
}

/// The files that are on their way over some channel. A clone is the same.
#[derive(Clone, Default)]
pub(super) struct Moving(watch::Sender<Files>);

#[derive(Default)]
struct Files {
    now: BTreeMap<Key, (u64, Transfer)>,
    /// How many there were.
    count: u64,
}

impl Moving {
    /// How far the file of a message is: now, and whenever that changes.
    /// `None` while it is on no channel.
    pub fn follow(&self, key: Key) -> BoxStream<'static, Option<Transfer>> {
        let next = |(mut files, key, last): (watch::Receiver<Files>, Key, Option<Option<Transfer>>)| async move {
            loop {
                let now = files.borrow_and_update().now.get(&key).map(|(_, transfer)| *transfer);
                if last != Some(now) {
                    return Some((now, (files, key, Some(now))));
                }
                files.changed().await.ok()?;
            }
        };
        unfold((self.0.subscribe(), key, None), next).boxed()
    }

    /// How many bytes of the file of a message are still to go over its
    /// channel; `None` when it is on none.
    pub fn left(&self, key: &Key) -> Option<u64> {
        let files = self.0.borrow();
        let (_, transfer) = files.now.get(key)?;
        Some(transfer.total - transfer.done)
    }

    /// The file of a message is on its way from now on. Whoever gets it says
    /// where it goes on, which can be anywhere.
    pub fn begin(&self, key: Key, mut transfer: Transfer) -> Mover {
        transfer.done = transfer.done.min(transfer.total);
        let mut number = 0;
        self.0.send_modify(|files| {
            files.count += 1;
            number = files.count;
            files.now.insert(key.clone(), (number, transfer));
        });
        let moving = self.clone();
        Mover { moving, key, number }
    }

    /// Changes the entry `key`, if it is still the one with this number. The
    /// file may be on the next channel already.
    fn change(&self, key: &Key, number: u64, change: impl FnOnce(&mut BTreeMap<Key, (u64, Transfer)>)) {
        self.0.send_if_modified(|files| {
            let is_it = files.now.get(key).is_some_and(|(now, _)| *now == number);
            if is_it {
                change(&mut files.now);
            }
            is_it
        });
    }
}

/// The file of a message on its way over a channel, until this is dropped.
pub(super) struct Mover {
    moving: Moving,
    key: Key,
    number: u64,
}

impl Mover {
    /// So many bytes have gone by now.
    pub fn has_done(&self, done: u64) {
        self.moving.change(&self.key, self.number, |now| {
            if let Some((_, transfer)) = now.get_mut(&self.key) {
                transfer.done = done;
            }
        });
    }
}

impl Drop for Mover {
    fn drop(&mut self) {
        self.moving.change(&self.key, self.number, |now| {
            now.remove(&self.key);
        });
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;
    use usir_types::{ConversationId, MessageId};

    use super::*;

    #[test]
    fn the_next_channel_counts_from_when_it_is_there() {
        let (moving, key) = (Moving::default(), (ConversationId::new("dm/!1:s"), MessageId::new("m")));
        let at = |done| {
            Some(Transfer {
                done,
                total: 9,
                leaves: true,
            })
        };
        let mut heard = moving.follow(key.clone());
        let mut news = || heard.next().now_or_never().flatten();
        assert_eq!((news(), news()), (Some(None), None));
        let first = moving.begin(key.clone(), at(0).unwrap());
        first.has_done(4);
        assert_eq!((news(), news()), (Some(at(4)), None));
        let second = moving.begin(key.clone(), at(4).unwrap());
        first.has_done(5);
        drop(first);
        let other = moving.begin((key.0.clone(), MessageId::new("other")), at(1).unwrap());
        assert_eq!(news(), None);
        second.has_done(7);
        assert_eq!((news(), news()), (Some(at(7)), None));
        drop(second);
        assert_eq!((news(), news()), (Some(None), None));
        let behind_its_end = moving.begin(key, at(10).unwrap());
        assert_eq!(news(), Some(at(9)));
        drop(behind_its_end);
        assert_eq!(news(), Some(None));
        drop((moving, other));
        assert!(heard.next().now_or_never().is_some(), "nothing can come any more");
    }
}
