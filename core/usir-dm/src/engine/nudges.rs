// SPDX-License-Identifier: AGPL-3.0-only

//! Asking a peer to come online, and letting the peers ask.
//!
//! A nudge is a message with nothing in it ([`NUDGE`]), so it goes through
//! the server whatever the delivery settings say. It has no number, gets no
//! receipt and is not tried again: the user hears whether the server took
//! it, and nobody whether it found anyone. When one of the peer's comes in a
//! sync, nothing changes here; the server has woken the phone for it. It does
//! so by a push rule of the account, which the engine keeps as the user wants
//! it ([`ACCEPT_NUDGES`](super::ACCEPT_NUDGES)).

use std::time::Duration;

use futures::FutureExt;
use serde_json::json;
use usir_types::error::codes;
use usir_types::error_codes::USIR_DM_NUDGE_LIMIT_EXCEEDED;
use usir_types::matrix::{NUDGE, codes as matrix_codes};
use usir_types::push::{PushRule, PushRuleKind};
use usir_types::{ConversationId, ErrorKind, Result, RoomId, Timestamp, UserId, UsirError};

use super::Reply;
use super::jobs::{Done, InRoom, in_good_standing};
use super::lost::not_back_yet;
use super::state::{Core, Kept};
use super::tasks::Task;
use crate::chat::wrong_state;

/// How often the user can nudge the same peer within [`NUDGES_WITHIN`]. The
/// server counts as well, and has the last word.
const NUDGES: usize = 3;
const NUDGES_WITHIN: Duration = Duration::from_secs(60 * 60);

/// A nudge on its way.
pub(super) struct Nudge {
    pub chat: ConversationId,
    pub at: Timestamp,
    pub reply: Reply<()>,
}

/// The push rule that has the server wake the phone for a nudge. Only in a
/// room of two: the server of another account does not hold it back from
/// nudging a whole community.
pub(super) fn nudge_rule() -> PushRule {
    PushRule {
        kind: PushRuleKind::Underride,
        id: NUDGE.to_owned(),
        conditions: vec![
            json!({ "kind": "event_match", "key": "type", "pattern": NUDGE }),
            json!({ "kind": "room_member_count", "is": "2" }),
        ],
        actions: vec![json!("notify"), json!({ "set_tweak": "sound", "value": "default" })],
    }
}

impl Core {
    /// A sync is over. The first one since the start shows whether the
    /// server's push rule is as the user wants it: another phone, another app
    /// of the account or a backup may have left it otherwise.
    pub async fn look_at_nudge_rule(&mut self) {
        if std::mem::replace(&mut self.saw_nudge_rule, true) {
            return;
        }
        let synced = self.deps.push_rules.synced_push_rules().await.ok().flatten();
        let is_there = synced.map(|rules| rules.contains(&nudge_rule()));
        if is_there != Some(self.settings.nudges) {
            self.tasks.schedule(Task::KeepNudgeRule, self.now());
        }
    }

    /// Asks the peer of a chat to come online.
    pub fn nudge(&mut self, id: ConversationId, reply: Reply<()>) {
        let now = self.now();
        let room = match self.may_nudge(&id, now) {
            Ok(room) => room,
            Err(error) => return drop(reply.send(Err(error))),
        };
        if let Some(chat) = self.chats.get_mut(&id) {
            chat.nudged.retain(|at| is_recent(*at, now));
            chat.nudged.push(now);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        let step = self.remote().nudge(room, self.me_if_way_back(&id));
        let nudge = Nudge {
            chat: id,
            at: now,
            reply,
        };
        self.jobs.push(step.map(move |result| Done::Nudged(nudge, result)));
    }

    /// The room for a nudge now, if there can be one.
    fn may_nudge(&self, id: &ConversationId, now: Timestamp) -> Result<RoomId> {
        let chat = self.may_send(id)?;
        in_good_standing(chat.standing)?;
        if chat.room_lost.is_some() {
            return Err(not_back_yet());
        }
        // Once the oldest of the last ones does not count any more.
        let oldest = self.nudges_of(&chat.peer, now).into_iter().nth_back(NUDGES - 1);
        if let Some(next) = oldest.map(|at| at.saturating_add(NUDGES_WITHIN)) {
            let wait = next.saturating_duration_since(now);
            return Err(UsirError::new(
                ErrorKind::RateLimited,
                USIR_DM_NUDGE_LIMIT_EXCEEDED,
                "the user nudged this peer three times within an hour",
            )
            .with_retry_after_ms(wait.as_millis() as u64));
        }
        Ok(chat.room_id.clone())
    }

    /// When the user nudged `peer` lately, in any chat, in order.
    fn nudges_of(&self, peer: &UserId, now: Timestamp) -> Vec<Timestamp> {
        let chats = self.with_peer(peer).into_iter();
        let mut times: Vec<_> = chats.flat_map(|id| self.chats[&id].nudged.clone()).collect();
        times.retain(|at| is_recent(*at, now));
        times.sort();
        times
    }

    /// The server took a nudge, or it did not. One that it surely does not
    /// have does not count.
    pub fn nudged(&mut self, nudge: Nudge, result: Result<InRoom>) {
        let has_lost = result == Ok(InRoom::Lost);
        if has_lost {
            self.looked_for_room(&nudge.chat, InRoom::Lost);
        }
        let refused = result.as_ref().is_err_and(|error| !may_be_there(error));
        if (refused || has_lost)
            && let Some(chat) = self.chats.get_mut(&nudge.chat)
            && let Some(place) = chat.nudged.iter().position(|at| *at == nudge.at)
        {
            chat.nudged.remove(place);
            self.unsaved.insert(Kept::Chat(nudge.chat));
        }
        let result = match result {
            Ok(InRoom::Lost) => Err(not_back_yet()),
            Err(error) if has_ended(&error) => Err(wrong_state()),
            result => result.map(drop),
        };
        // Nobody waits any more when the caller gave up.
        let _ = nudge.reply.send(result);
    }
}

/// Whether a nudge from `at` counts `now`. The user may have set the clock
/// back since.
fn is_recent(at: Timestamp, now: Timestamp) -> bool {
    at <= now && now < at.saturating_add(NUDGES_WITHIN)
}

/// Whether a nudge failed for `error` because the chat is over, which no sync
/// has told this phone yet.
fn has_ended(error: &UsirError) -> bool {
    error.kind == ErrorKind::NotFound || error.code == codes::M_FORBIDDEN
}

/// Whether the server may have a nudge that failed for `error`.
fn may_be_there(error: &UsirError) -> bool {
    let no_answer = matches!(
        error.kind,
        ErrorKind::Network | ErrorKind::Unavailable | ErrorKind::Internal
    );
    no_answer && error.code != matrix_codes::NOT_SENT
}
