// SPDX-License-Identifier: AGPL-3.0-only

//! The lines between the messages, which say what has happened to a channel
//! or to its community ([`TimelineNote`]). Nobody has sent them: this phone
//! finds out by itself and writes them, so nobody can have one say what is
//! not so.
//!
//! What an event of the channel has changed has its line where the event is,
//! also when it comes with older messages. Whom the operator of the
//! community's server has taken into the community, or out of it, is not among
//! the events of the channel. The engine of the communities tells of that
//! ([`ByOperator`]), and the line goes after everything that is there by then.

use std::collections::HashSet;

use usir_community::ByOperator;
use usir_types::archive::{Marks, MemberChange, MessageRecord, Mutation, TimelineNote};
use usir_types::matrix::RoomEvent;
use usir_types::{MessageId, Result, RoomId, Timestamp, UserId};

use super::Inner;
use super::kept::Here;
use super::work::{Entry, Next, Work, is_message, turns_encryption_on};

/// For how many milliseconds the same lines say whom the operator has taken
/// into the community, or out of it. That can be thousands, one after the
/// other.
const TOGETHER: i64 = 10 * 60 * 1000;

/// How many accounts one of them names at most.
const IN_A_LINE: usize = 100;

impl Inner {
    /// See [`super::Channels::note`].
    pub(super) async fn note(&self, room: &RoomId, done: &[ByOperator]) -> Result<()> {
        let mut all = Vec::<(String, Vec<&ByOperator>)>::new();
        for done in done {
            let lines = lines_with(done);
            match all.iter_mut().find(|(others, _)| *others == lines) {
                Some((_, together)) => together.push(done),
                None => all.push((lines, vec![done])),
            }
        }
        for (lines, done) in all {
            let _writing = self.writing.lock().await;
            let mut work = Work::on(self, room, None).await?;
            if !work.is_known {
                break;
            }
            work.note(&lines, &done).await?;
            work.finish().await?;
        }
        Ok(())
    }
}

impl Work<'_> {
    /// Has `lines` say what was `done`, besides what they say already.
    async fn note(&mut self, lines: &str, done: &[&ByOperator]) -> Result<()> {
        let archive = &*self.inner.archive;
        let Some(here) = Here::read(archive, self.room, &self.inner.device).await? else {
            return Ok(());
        };
        let id = |number: usize| MessageId::new(format!("{lines}/{number}"));
        let mut known = Vec::new();
        while let Some(line) = archive.message(&self.id, &id(known.len())).await? {
            known.push(line);
        }
        let mut said: HashSet<_> = known.iter().flat_map(named_in).collect();
        let is_new = |done: &&ByOperator| done.at >= here.since && said.insert(done.user.clone());
        let mut news = done.iter().copied().filter(is_new);

        // Each line is filled up before there is another one.
        let mut longer = Vec::new();
        for number in 0.. {
            let mut users = known.get(number).map(named_in).unwrap_or_default();
            let more: Vec<_> = news.by_ref().take(IN_A_LINE.saturating_sub(users.len())).collect();
            match more.first() {
                Some(first) => {
                    users.extend(more.iter().map(|done| done.user.clone()));
                    longer.push((number, *first, users));
                }
                None if number < known.len() => {}
                None => break,
            }
        }

        let (last, tail) = self.tail().await?;
        let last = last.map(|last| last.timestamp);
        let entries = longer.iter().map(|(number, first, _)| Entry {
            time: first.at,
            known: known.get(*number),
            is_gap: false,
        });
        let entries: Vec<_> = entries.collect();
        let places = self.lay_out(&entries, last, Next::Nothing).await?;
        let Some(end) = places.last() else {
            return Ok(());
        };
        self.put_behind(*end, tail);
        for ((number, first, users), place) in longer.into_iter().zip(places) {
            let at = known.get(number).map_or(first.at, MessageRecord::sent_at);
            let note = TimelineNote::Members {
                users,
                change: first.change,
                by_operator: true,
            };
            self.put_line(id(number), &first.service, at, place, note);
        }
        Ok(())
    }

    /// Whether `event` leaves something in the archive that the app shows.
    pub(super) fn is_shown(&self, event: &RoomEvent) -> bool {
        is_message(event) || self.said_of(event).is_some()
    }

    /// The line that the archive has for `event`.
    pub(super) async fn line_of(&self, event: &RoomEvent) -> Result<Option<MessageRecord>> {
        match self.said_of(event) {
            Some(_) => self.inner.archive.message(&self.id, &line_for(event)).await,
            None => Ok(None),
        }
    }

    /// Has a line at `place` say what `event` has changed, if that is
    /// something.
    pub(super) fn say(&mut self, event: &RoomEvent, place: Timestamp) {
        if let Some(note) = self.said_of(event) {
            let line = self.put_line(line_for(event), &event.sender, event.origin_server_ts, place, note);
            self.added.push(line);
        }
    }

    /// What `event` has changed for those who read the channel. `None` for
    /// one that belongs to how the channel was created.
    fn said_of(&self, event: &RoomEvent) -> Option<TimelineNote> {
        if turns_encryption_on(event) {
            return (!self.is_always_encrypted()).then_some(TimelineNote::Encrypted);
        }
        let is_name = event.event_type == "m.room.name" && event.state_key.as_deref() == Some("");
        // The owner names a channel in the space, and the server of the
        // community has it here.
        let is_by_server = self
            .channel
            .as_ref()
            .is_some_and(|channel| channel.creator == event.sender);
        let before = event.replaces.as_ref().filter(|_| is_name && is_by_server)?;
        let name = event.content["name"].as_str().filter(|name| !name.trim().is_empty())?;
        let is_new = before.content.as_ref().is_none_or(|before| before["name"] != name);
        is_new.then(|| TimelineNote::Renamed { name: name.to_owned() })
    }

    /// Has the line `id` at `place` say `note`, which is what `by` did `at`
    /// that time.
    fn put_line(
        &mut self,
        id: MessageId,
        by: &UserId,
        at: Timestamp,
        place: Timestamp,
        note: TimelineNote,
    ) -> MessageRecord {
        let mut line = MessageRecord::of_note(self.id.clone(), id, by.clone(), place, note);
        let marked = line.set_marks(&Marks {
            sent_at: (at != place).then_some(at),
            ..Marks::default()
        });
        debug_assert!(marked, "an object has room for them");
        self.change(Mutation::PutMessage(line.clone()));
        line
    }
}

/// The line for what `event` has changed.
fn line_for(event: &RoomEvent) -> MessageId {
    MessageId::new(format!("note/{}", event.event_id))
}

/// Whom `line` names. What one from an old backup says is not known.
pub(super) fn named_in(line: &MessageRecord) -> Vec<UserId> {
    match line.note() {
        Some(TimelineNote::Members { users, .. }) => users,
        _ => Vec::new(),
    }
}

/// The lines that say what was `done`, together with the like of it from about
/// the same time: what all of their IDs begin with.
fn lines_with(done: &ByOperator) -> String {
    let what = match done.change {
        MemberChange::Invited => "invited",
        MemberChange::Removed => "removed",
        MemberChange::Banned => "banned",
    };
    let part = done.at.as_millis().div_euclid(TOGETHER);
    format!("note/members/{what}/{part}")
}
