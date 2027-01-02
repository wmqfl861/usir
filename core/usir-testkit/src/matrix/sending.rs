// SPDX-License-Identifier: AGPL-3.0-only

//! Messages and deletions on their way to the server, and what can become of
//! them there. A message can go under an ID of its device
//! ([`MatrixGateway::send_message_as`]), and as long as the server remembers
//! that, it takes no second one.

use std::time::Duration;

use serde_json::Value;
use usir_types::error::codes::M_UNKNOWN;
use usir_types::matrix::{KeyRule, Membership, SentMessage, check_encryptable, codes as matrix_codes};
use usir_types::{
    DeviceId, ErrorKind, EventId, MatrixGateway, MessageId, Result, RoomId, RoomKeyId, Timestamp, UserId, UsirError,
};

use super::{
    FakeMatrix, FakeMatrixClient, Outgoing, Room, Server, forbidden, key_rule_missing, not_found, outside_community,
    peer_key_changed, room_not_encrypted, secrets,
};

/// How long the server remembers the ID of a message; Synapse takes up to five
/// minutes more to forget it.
pub const MESSAGE_IDS_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// Test control: what becomes of messages and deletions on their way, and of
/// everything when nothing goes on.
#[derive(Default)]
pub(super) struct Mishaps {
    /// See [`FakeMatrix::refuse_messages`].
    refusal: Option<UsirError>,
    /// See [`FakeMatrix::lose_answers_to_messages`].
    answers_get_lost: bool,
    /// See [`FakeMatrix::hold_answers_to_messages`].
    answers_wait: bool,
    /// See [`FakeMatrix::name_in_answers`].
    named: Option<EventId>,
    /// See [`FakeMatrix::stand_still`].
    stands_still: bool,
    /// See [`FakeMatrix::stop_syncs`].
    syncs_stop: Option<SyncStop>,
}

/// Where a sync can get no further.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncStop {
    /// A part of the answer is there, and no more comes: the connection has
    /// gone without a word.
    InTheAnswer,
    /// The client has taken in all of it, and asks for what it needs after
    /// that.
    AfterTheAnswer,
}

impl FakeMatrix {
    /// Test control: the server answers every message and every deletion with
    /// `error` from now on and takes none, while everything else goes on. With
    /// `None` it takes them again.
    pub fn refuse_messages(&self, error: Option<UsirError>) {
        self.lock().mishaps.refusal = error;
    }

    /// Test control: from now on the server takes messages and deletions, but
    /// their senders do not get its answers, or do again.
    pub fn lose_answers_to_messages(&self, lost: bool) {
        self.lock().mishaps.answers_get_lost = lost;
    }

    /// Test control: from now on whoever sends or deletes a message waits for
    /// the answer until this is over. The server has looked at it by then.
    pub fn hold_answers_to_messages(&self, held: bool) {
        self.lock().mishaps.answers_wait = held;
    }

    /// Test control: from now on the server answers that each message is
    /// `event`, whatever it has made of it, as a dishonest one could. With
    /// `None` it tells the truth again.
    pub fn name_in_answers(&self, event: Option<EventId>) {
        self.lock().mishaps.named = event;
    }

    /// Test control: from now on nothing that a device asks for begins until
    /// this is over, as on a connection that has gone without a word. What it
    /// has asked for before is done, and it still hears the news.
    pub fn stand_still(&self, still: bool) {
        self.lock().mishaps.stands_still = still;
    }

    /// Test control: from now on no sync that has something to bring, or has
    /// waited for long enough, gets any further than here until this is over.
    pub fn stop_syncs(&self, stop: Option<SyncStop>) {
        self.lock().mishaps.syncs_stop = stop;
    }

    /// A sync gets to `here`.
    pub(super) async fn sync_goes_on(&self, here: SyncStop) {
        self.is_over(|mishaps| mishaps.syncs_stop == Some(here)).await;
    }

    async fn lets_answers_go(&self) {
        self.is_over(|mishaps| mishaps.answers_wait).await;
    }

    pub(super) async fn goes_on(&self) {
        self.is_over(|mishaps| mishaps.stands_still).await;
    }

    /// Waits as long as what a test wants `holds` something up.
    async fn is_over(&self, holds: impl Fn(&Mishaps) -> bool) {
        loop {
            // Counts from before the look at the server.
            let changed = self.changed.notified();
            if !holds(&self.lock().mishaps) {
                return;
            }
            changed.await;
        }
    }
}

impl Room {
    /// The message that `sender` has sent here under `id`, if the server still
    /// remembers that at `now`.
    fn sent_as(&self, sender: &(UserId, DeviceId), id: &MessageId, now: Timestamp) -> Option<EventId> {
        let is_kept = |sent: Timestamp| now.saturating_duration_since(sent) < MESSAGE_IDS_KEPT;
        let latest = self.timeline.iter().rev();
        let mut kept = latest.take_while(|event| is_kept(event.origin_server_ts));
        let (user, device) = sender;
        let sent = kept.find(|event| {
            let own = event.sent_as.as_ref();
            event.sender == *user && own.is_some_and(|(of, own)| (of, own) == (device, id))
        });
        sent.map(|event| event.event_id.clone())
    }

    /// The room key of `message`; `None` when it is not encrypted.
    fn room_key_of(&self, message: &EventId) -> Option<RoomKeyId> {
        let megolm = self.timeline[*self.positions.get(message)?].megolm.as_ref()?;
        Some(RoomKeyId::new(self.sessions[megolm.session].id()))
    }
}

impl Server {
    /// A message or a deletion comes to the server, which looks at it.
    pub(super) fn takes_messages(&self) -> Result<()> {
        self.network.reach()?;
        self.mishaps.refusal.clone().map_or(Ok(()), Err)
    }

    /// The answer to it goes back.
    pub(super) fn answers_message(&mut self) -> Result<()> {
        self.network.bring_answer()?;
        match self.mishaps.answers_get_lost {
            true => Err(UsirError::network("the answer was lost")),
            false => Ok(()),
        }
    }

    /// Refuses a message that relates to an event which this server does not
    /// have in the room, as Synapse does.
    fn has_what_it_relates_to(&self, room: &RoomId, content: &Value) -> Result<()> {
        let relation = &content["m.relates_to"];
        let (Some(_), Some(event)) = (relation["rel_type"].as_str(), relation["event_id"].as_str()) else {
            return Ok(());
        };
        if self.room(room)?.positions.contains_key(&EventId::new(event)) {
            return Ok(());
        }
        let text = "it relates to an event that the server does not have";
        Err(UsirError::new(ErrorKind::InvalidInput, M_UNKNOWN, text))
    }
}

/// The error of a message that did not get to the server.
fn not_sent(error: UsirError) -> UsirError {
    match error.kind {
        ErrorKind::Network => UsirError::new(ErrorKind::Network, matrix_codes::NOT_SENT, error.message),
        _ => error,
    }
}

impl FakeMatrixClient {
    /// Sends a message, under `id` if it has one.
    pub(super) async fn send(
        &self,
        room: &RoomId,
        id: Option<&MessageId>,
        event_type: &str,
        content: Value,
    ) -> Result<SentMessage> {
        let answer = self.hand_over(room, id, event_type, content);
        self.server.lets_answers_go().await;
        answer
    }

    fn hand_over(
        &self,
        room: &RoomId,
        id: Option<&MessageId>,
        event_type: &str,
        content: Value,
    ) -> Result<SentMessage> {
        let mut server = self.server.lock();
        let sender = self.me(&server)?;
        server.not_gone(room, &sender)?;
        let (me, device) = &sender;
        let encrypted = server.room(room)?.encrypted;
        let rule = self.key_rule(room).ok_or_else(key_rule_missing)?;
        if encrypted && server.is_paused(me, device) {
            return Err(secrets::under_way());
        }
        let keyed: Box<dyn Fn(&UserId) -> bool> = match rule {
            KeyRule::Unencrypted if encrypted => return Err(key_rule_missing()),
            KeyRule::Unencrypted => Box::new(|_| true),
            _ if !encrypted => return Err(room_not_encrypted()),
            KeyRule::Community { space } => {
                if !server.has_membership(&space, me, Membership::Join) {
                    return Err(outside_community(format!("{me} is not in {space}")));
                }
                self.complete_lists(&mut server, &sender, &[&space, room]);
                let creators = server.creators(room);
                let mut members = server.known_members(&sender, &space)?;
                members.retain(|user, membership| membership.is_active() && !creators.contains(user));
                let me = me.clone();
                Box::new(move |user| *user == me || members.contains_key(user))
            }
            KeyRule::Direct { peer, master_key } => {
                if server.master_key(&peer) != Some(master_key) {
                    server.has_answer_of(&peer)?;
                    return Err(peer_key_changed());
                }
                self.complete_lists(&mut server, &sender, &[room]);
                let me = me.clone();
                Box::new(move |user| *user == me || *user == peer)
            }
        };
        if encrypted {
            check_encryptable(event_type, &content)?;
            // Before it sends, a device asks for the identities of all it
            // sends to.
            let members: Vec<UserId> = server.room(room)?.members.keys().cloned().collect();
            for member in members.iter().filter(|member| keyed(member)) {
                server.acquaint(&sender, member);
            }
        }
        server.takes_messages().map_err(not_sent)?;
        let now = server.clock.now();
        let sent = id.and_then(|id| server.rooms.get(room)?.sent_as(&sender, id, now));
        let event_id = match sent {
            // Like Synapse, which looks at the sender only after that.
            Some(event) => event,
            None => {
                server.require_good_standing(me)?;
                server.has_what_it_relates_to(room, &content)?;
                server.require_joined(room, me)?;
                // Without an ID of the caller the client makes one up, which
                // the server gives back all the same.
                let made_up = || MessageId::new(format!("made-up-{}", server.rooms[room].timeline.len()));
                let id = id.cloned().unwrap_or_else(made_up);
                let message = Outgoing {
                    event_type,
                    state_key: None,
                    content,
                    sent_as: Some((device.clone(), id)),
                };
                server.send_event_keyed(room, me, Some(device), message, None, &*keyed)?
            }
        };
        server.answers_message()?;
        let room_key = server.room(room)?.room_key_of(&event_id);
        let event_id = server.mishaps.named.clone().unwrap_or(event_id);
        Ok(SentMessage { event_id, room_key })
    }

    /// Deletes a message ([`MatrixGateway::redact`]).
    pub(super) async fn delete(&self, room: &RoomId, event: &EventId) -> Result<()> {
        let answer = self.delete_there(room, event);
        self.server.lets_answers_go().await;
        answer
    }

    fn delete_there(&self, room: &RoomId, event: &EventId) -> Result<()> {
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.require_known(room, &me.0, &me.1)?;
        server.takes_messages()?;
        server.require_joined(room, &me.0)?;
        let standing = server.require_good_standing(&me.0);
        let may_any = server.power_level(room, &me.0) >= server.required_level(room, "redact");
        let message = match server.room(room)?.positions.get(event) {
            Some(&position) => &mut server.room_mut(room)?.timeline[position],
            // Like Synapse, which does not look it up then.
            None if may_any => return server.answers_message(),
            None => return Err(not_found("event not found")),
        };
        if message.state_key.is_some() {
            return Err(UsirError::invalid_input("only messages can be deleted"));
        }
        if message.sender != me.0 {
            standing?;
            if !may_any {
                return Err(forbidden(format!(
                    "{} may not delete a message of {}",
                    me.0, message.sender
                )));
            }
        }
        if !message.deleted_by.insert(me.clone()) {
            // The server knows the repetition.
            return server.answers_message();
        }
        let sent_as = (me.1.clone(), MessageId::new(format!("redact-{event}")));
        server.take_down(room, event, &me.0, Some(sent_as))?;
        server.answers_message()
    }
}
