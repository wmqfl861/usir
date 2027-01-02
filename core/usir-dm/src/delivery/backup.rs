// SPDX-License-Identifier: AGPL-3.0-only

//! The delivery of a chat in a backup, and how it comes together with what
//! this phone has of the same chat.
//!
//! A backup can be old, and both phones may have sent and received since. So
//! what this phone has stays, and the backup adds what the peer had not
//! confirmed then. Its numbers and receipts belong to the phone that wrote
//! it; this one counts anew ([`Delivery::load`]).
//!
//! From a file nobody can tell whether a message that waited then is out of
//! date, or went out since, so it waits for the user
//! ([`OutgoingState::FromBackup`]). Only one that the server took lately goes
//! again by itself: the peer gets it anyway. The old phone, face to face,
//! hands over what it has now and sends nothing any more, so its messages go
//! on from here. What the user took back goes on either way.
//!
//! The messages come into the archive after this, and the app may have gone
//! on while it wrote the backup. So the next start compares the two once
//! ([`Delivery::compare`]).

use std::collections::{BTreeMap, BTreeSet};

use usir_types::archive::{ImportSource, MessageRecord};
use usir_types::{DeviceId, EventId, MessageId, Timestamp};

use super::outgoing::{Message, Outgoing, Slot, What, largest_file, note_copy};
use super::wire::split_fields;
use super::{Chat, Delivery, DeliveryConfig, OutgoingState, OutgoingStatus, Path, State, Step, timestamp};

/// The saved state of a delivery ([`Delivery::record_key`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved(State);

impl Saved {
    /// Reads the record; `None` for one that a later version of the app wrote.
    pub fn from_bytes(record: &[u8]) -> Option<Self> {
        serde_json::from_slice(record).ok().map(Self)
    }

    /// The record.
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.0).expect("the state serializes")
    }

    /// The messages that the peer has not confirmed, and those that the user
    /// took back without the peer having confirmed that: whether it is one of
    /// these.
    pub fn unconfirmed(&self) -> impl Iterator<Item = (&MessageId, bool)> {
        let entries = self.0.outgoing.iter();
        entries.map(|entry| (&entry.id, entry.message().is_none()))
    }

    /// Whether `id` is one of them.
    pub fn has(&self, id: &MessageId) -> bool {
        self.0.outgoing.iter().any(|entry| entry.id == *id)
    }

    /// How many messages wait for the user.
    pub fn waiting_for_user(&self) -> usize {
        let entries = self.0.outgoing.iter();
        entries.filter(|entry| entry.slot == Slot::FromBackup).count()
    }

    /// The next start compares this with the messages in the archive.
    pub fn compare_later(&mut self) {
        let clock = self.0.clock;
        self.0.from_backup.get_or_insert(clock);
    }

    /// Brings what a backup has of a chat, `theirs`, together with what this
    /// phone has, if anything. Of the messages in `out_of_date` this phone
    /// knows more than the backup. It is `now` on the server. Gives the
    /// records [`Delivery::outgoing_key`] to write.
    pub fn merge(
        ours: Option<Self>,
        theirs: Self,
        out_of_date: &BTreeSet<MessageId>,
        from: ImportSource,
        now: Timestamp,
    ) -> (Self, BTreeMap<MessageId, OutgoingStatus>) {
        let Self(mut state) = ours.unwrap_or_else(|| {
            let mut state = theirs.0.clone();
            // No phone has this ID, so the one that loads it counts anew.
            state.device = DeviceId::new("");
            state.outgoing.clear();
            Self(state)
        });
        let theirs = theirs.0;
        let written_at = [state.from_backup, theirs.from_backup, Some(theirs.clock)];
        state.from_backup = written_at.into_iter().flatten().min();
        state.clock = state.clock.max(theirs.clock);
        state.earliest = state.earliest.max(theirs.earliest);
        state.ends.take_in(theirs.ends);
        let mut copies = theirs.redactions;
        let mut statuses = BTreeMap::new();
        for mut entry in theirs.outgoing {
            if out_of_date.contains(&entry.id) {
                continue;
            }
            entry.move_here(from, now);
            let id = entry.id.clone();
            let status = match state.outgoing.iter_mut().find(|ours| ours.id == id) {
                Some(ours) => ours.take_in(entry, &mut copies),
                None => {
                    let status = entry.status();
                    state.outgoing.push(entry);
                    status
                }
            };
            statuses.extend(status.map(|status| (id, status)));
        }
        copies.retain(|copy| !state.redactions.contains(copy));
        state.redactions.append(&mut copies);
        (Self(state), statuses)
    }

    /// The peer confirmed the message `id` to the phone that wrote a backup,
    /// which has `theirs` of it, and this phone has `ours`. Gives the record
    /// [`Delivery::outgoing_key`] to write; `None` when this phone has nothing
    /// to learn from that.
    pub fn confirm(&mut self, id: &MessageId, ours: OutgoingStatus, theirs: OutgoingStatus) -> Option<OutgoingStatus> {
        let mut status = match self.0.outgoing.iter().position(|entry| entry.id == *id) {
            // One that has its number here goes on: the peer would miss the
            // number.
            Some(place) if self.0.outgoing[place].seq.is_some() => return None,
            Some(place) => {
                let status = self.0.outgoing[place].status()?;
                self.0.outgoing.remove(place);
                status
            }
            // From the server, which does not say whether the peer has it.
            None if ours.state != OutgoingState::Delivered => ours,
            None => return None,
        };
        add_ways(&mut status.paths, &mut status.events, theirs.paths, &theirs.events);
        status.state = OutgoingState::Delivered;
        Some(status)
    }
}

impl Outgoing {
    /// Makes it an entry of this phone, which has it from a backup `now`.
    fn move_here(&mut self, from: ImportSource, now: Timestamp) {
        let kept = DeliveryConfig::default().server_retention;
        let is_there = |posted: Timestamp| posted.saturating_add(kept) >= now;
        let is_on_server = self.posted.is_some_and(is_there);
        self.number_anew();
        let Some(message) = self.message_mut() else {
            return;
        };
        message.had_elsewhere = true;
        message.is_uploaded = false;
        if from == ImportSource::File && !is_on_server {
            self.slot = Slot::FromBackup;
        }
    }

    /// Takes in what a backup has of the same message. Gives its status, when
    /// that is another one now. `copies` get those on the server of a message
    /// that the user took back on one of the two phones.
    fn take_in(&mut self, theirs: Self, copies: &mut Vec<EventId>) -> Option<OutgoingStatus> {
        match (self.message_mut(), theirs.what) {
            (Some(ours), What::Message(other)) => {
                add_ways(&mut ours.paths, &mut ours.events, other.paths, &other.events);
                ours.exception = ours.exception.or(other.exception);
                ours.had_elsewhere = true;
                if self.slot == Slot::FromBackup {
                    self.slot = theirs.slot;
                }
                self.status()
            }
            (Some(_), What::Recall { .. }) => {
                let mut status = self.take_back()?;
                copies.append(&mut status.events);
                Some(status)
            }
            (None, What::Message(mut other)) => {
                copies.append(&mut other.events);
                None
            }
            (None, What::Recall { .. }) => None,
        }
    }
}

/// Adds the ways that a message took on another phone, and its copies.
fn add_ways(
    paths: &mut BTreeSet<Path>,
    events: &mut Vec<EventId>,
    other_paths: BTreeSet<Path>,
    other_events: &[EventId],
) {
    for copy in other_events {
        note_copy(paths, events, copy);
    }
    paths.extend(other_paths);
}

/// What the archive has of a message of this account
/// ([`Delivery::compare`]).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub id: MessageId,
    pub message: Option<MessageRecord>,
    /// Its record [`Delivery::outgoing_key`].
    pub status: Option<OutgoingStatus>,
}

impl Delivery {
    /// The delivery of a chat that may have messages, although this phone has
    /// no state of it that it can read. [`Delivery::compare`] has to see all of
    /// them.
    pub(crate) fn without_state(chat: Chat, config: DeliveryConfig, now: Timestamp) -> Self {
        let mut delivery = Self::new(chat, config, now);
        delivery.state.from_backup = Some(0);
        delivery
    }

    /// When the backup was written that added something since the last start,
    /// which [`Delivery::compare`] has to see: what is later came while the
    /// app wrote it.
    pub(crate) fn backup_written_at(&self) -> Option<Timestamp> {
        self.state.from_backup.map(timestamp)
    }

    /// Brings what came with a backup in line with the messages that came
    /// with it. `found` are the messages and recalls that the peer has not
    /// confirmed, all others whose record does not say that it did, and those
    /// after [`Delivery::backup_written_at`] that have none.
    ///
    /// The app may have gone on while it wrote the backup, so that a message
    /// was written or taken back in between. An import that ended early has
    /// left messages out: what the user cannot see does not go.
    pub(crate) fn compare(&mut self, found: Vec<Found>) -> Step {
        let mut step = Step::default();
        self.state.from_backup = None;
        for found in found {
            self.compare_one(found, &mut step);
        }
        // In the order in which they were written.
        self.state.outgoing.sort_by_key(|entry| entry.clock);
        self.finish(&mut step);
        step
    }

    fn compare_one(&mut self, found: Found, step: &mut Step) {
        let Found { id, message, status } = found;
        let is_taken_back = message.as_ref().is_some_and(|message| message.recalled_by().is_some());
        let Some(place) = self.state.outgoing.iter().position(|entry| entry.id == id) else {
            if let Some(message) = message {
                self.take_up(&message, status);
            }
            return;
        };
        let entry = &mut self.state.outgoing[place];
        let is_message = entry.message().is_some();
        match message {
            None if is_message => {
                self.state.outgoing.remove(place);
                step.mutations.push(self.set_status(&id, None));
            }
            Some(_) if is_message && is_taken_back => {
                let status = entry.take_back();
                self.note_taken_back(&id, status, step);
            }
            Some(message) if !is_message && !is_taken_back => {
                let taken_back = self.recall(&message, status);
                step.mutations.extend(taken_back.mutations);
                step.actions.extend(taken_back.actions);
            }
            _ => {}
        }
    }

    /// Nothing says what became of `message`: the user decides whether it
    /// goes. Nothing is left to go of one that was taken back, and one that
    /// nobody vouches for may not be this account's.
    fn take_up(&mut self, message: &MessageRecord, status: Option<OutgoingStatus>) {
        let content = split_fields(&message.content).filter(|_| !message.is_unproven());
        let Some((clock, reply_to, content)) = content else {
            return;
        };
        let (paths, events) = status.map(|status| (status.paths, status.events)).unwrap_or_default();
        self.touched.insert(message.id.clone());
        self.state.outgoing.push(Outgoing {
            id: message.id.clone(),
            clock,
            seq: None,
            slot: Slot::FromBackup,
            posted: None,
            what: What::Message(Message {
                content,
                reply_to,
                exception: None,
                paths,
                events,
                had_elsewhere: true,
                largest_file: largest_file(&message.content),
                is_uploaded: false,
                is_beside: false,
            }),
        });
    }
}
