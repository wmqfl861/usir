// SPDX-License-Identifier: AGPL-3.0-only

//! What the two wrote before the chat came to this phone. The server still
//! has the messages of the last days, and this phone opens them with keys
//! from the key backup of the account or from a backup file.
//!
//! Such a key does not say who wrote the message, and the server can write
//! one of its own into the key backup. So everything from then is marked
//! ([`Doubt::HandedOver`]), and goes no further than what the user sees: the
//! peer gets no receipt for a message of its own, and none of this account
//! goes out again. What the peer had no receipt for it sends anew, and that
//! copy, which its phone vouches for, takes the place of the other.

use usir_types::Timestamp;
use usir_types::archive::{Doubt, Marks, Mutation};

use super::{Delivery, IncomingMsg, OutgoingState, OutgoingStatus, Path, Step, millis};

impl Delivery {
    /// The server has had a message from before the chat came to this phone
    /// since `at`, as it says, and the archive lacks it. `is_own` when this
    /// account wrote it, as far as anybody can tell.
    pub fn on_past(&mut self, msg: IncomingMsg, is_own: bool, at: Timestamp) -> Step {
        let mut step = Step::default();
        let (id, event) = (msg.id.clone(), msg.event_id.clone());
        // It cannot be later than the server got it.
        let place = if self.is_ahead(msg.clock, at) {
            millis(at)
        } else {
            msg.clock
        };
        let place = self.take_place(place);
        let mut message = self.record_of(msg, place);
        if is_own {
            message.sender = self.chat.me.clone();
            message.event_id = None;
        }
        let marks = Marks {
            doubt: Some(Doubt::HandedOver),
            ..Marks::default()
        };
        let is_marked = message.set_marks(&marks);
        debug_assert!(is_marked, "the content is an object");
        step.mutations.push(Mutation::InsertMessage(message));
        step.mutations.push(if is_own {
            // Whether the peer has it, only the phone before this one knew.
            let status = OutgoingStatus {
                state: OutgoingState::Sent,
                paths: [Path::Server].into(),
                events: event.into_iter().collect(),
            };
            self.set_status(&id, Some(&status))
        } else {
            self.came_on(&id, Path::Server)
        });
        self.finish(&mut step);
        step
    }
}
