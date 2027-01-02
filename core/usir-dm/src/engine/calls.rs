// SPDX-License-Identifier: AGPL-3.0-only

//! What the user asks for: starting, accepting, declining and deleting chats,
//! and blocking accounts.

use futures::FutureExt;
use usir_types::{ConversationId, ErrorKind, MessageId, Result, RoomId, Timestamp, UserId, UsirError};

use super::jobs::{Done, Outcome, may_have_arrived};
use super::state::{Answer, Core, Kept, keys_where};
use super::tasks::Task;
use super::{Block, Command, NEVER_SERVER, Reply, StartChat};
use crate::chat::{Chat, ChatRequest, ChatState, Registration};
use crate::events::{Note, clock_after};
use crate::{codes, events};

impl Core {
    pub async fn on_command(&mut self, command: Command) {
        match command {
            Command::Start(start, reply) => self.start(start, reply).await,
            Command::Accept(id, hide_ip, reply) => self.accept(id, hide_ip, reply),
            Command::Decline(id, reply) => {
                let result = self.chat(&id).and_then(|chat| chat.require(ChatState::Incoming));
                if result.is_ok() {
                    self.leave(&id);
                }
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::Delete(id, reply) => {
                let result = self.chat(&id).map(|_| ());
                if result.is_ok() {
                    self.leave(&id);
                }
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::Open(id, reply) => {
                let peer = self.chat(&id).map(|chat| chat.peer.clone());
                let result = peer.map(|peer| self.check_again(&peer));
                // Nothing says when an account that is too many has left.
                self.refresh(&id).await;
                self.show_chat(&id);
                // Not with the others: the user may read the messages also
                // when nothing can be saved.
                let _ = reply.send(result);
            }
            Command::Close(id) => self.hide_chat(&id),
            Command::Send {
                chat,
                content,
                reply_to,
                files,
                reply,
            } => {
                // Nobody waits any more when the caller gave up.
                let _ = reply.send(self.send(&chat, content, reply_to, files).await);
            }
            Command::MarkRead(id, last, reply) => {
                let result = self.mark_read(&id, &last).await;
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::AnswerServerQuestion {
                chat,
                message,
                allow,
                reply,
            } => {
                let result = self.answer_server_question(&chat, &message, allow).await;
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::SendNow(id, message, reply) => {
                let result = self.send_now(&id, &message).await;
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::Recall(id, message, reply) => {
                // The same.
                let _ = reply.send(self.take_back(&id, &message).await);
            }
            Command::Nudge(id, reply) => self.nudge(id, reply),
            Command::SetNeverServer(id, choice, reply) => {
                let result = self.set_never_server(&id, choice);
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::SetHideIp(id, choice, reply) => {
                let result = self.set_hide_ip(&id, choice);
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::Block {
                user,
                name,
                shown,
                reply,
            } => {
                let result = self.block(user, name, shown).await;
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::Unblock(user, reply) => {
                self.unblock(user).await;
                self.answers.push(Answer::Unit(reply, Ok(())));
            }
            Command::Registered(user, reply) => {
                // Nobody waits any more when the caller gave up.
                let _ = reply.send(Ok(self.goes_by(&user)));
            }
            Command::ChoosePeer(id, peer, reply) => self.choose_peer(id, peer, reply),
            Command::Follow(id, watcher) => self.follow(id, watcher),
            Command::FollowFiles(id, watcher) => self.follow_files(id, watcher),
            Command::Download(id, message, reply) => {
                let result = self.download(&id, &message).await;
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::CancelDownload(id, message, reply) => {
                let result = self.cancel_download(&id, &message);
                self.answers.push(Answer::Unit(reply, result));
            }
            Command::Look(id, message, reply) => self.look(id, message, reply).await,
            Command::FileRoute(id, reply) => match self.chat(&id) {
                Ok(_) => self.asks.push((id, reply)),
                Err(error) => drop(reply.send(Err(error))),
            },
        }
    }

    pub fn chat(&self, id: &ConversationId) -> Result<&Chat> {
        self.chats
            .get(id)
            .ok_or_else(|| UsirError::not_found("no such direct chat"))
    }

    // --- Starting a chat ---------------------------------------------------

    async fn start(&mut self, start: StartChat, reply: Reply<ConversationId>) {
        match self.may_start(&start).await {
            Ok(None) => {
                let peer = start.peer.clone();
                let waiting = self.opening.entry(peer.clone()).or_default();
                waiting.push(reply);
                if waiting.len() == 1 {
                    let registered = self.goes_by(&peer);
                    let overdue = self.is_overdue(&peer);
                    let open = self.remote().open(peer, registered, overdue);
                    self.jobs.push(open.map(|outcome| Done::Opened(start, outcome)));
                }
            }
            Ok(Some(id)) => self.answers.push(Answer::Chat(reply, Ok(id))),
            Err(error) => self.answers.push(Answer::Chat(reply, Err(error))),
        }
    }

    /// Checks a new chat before anything asks the network. Gives the chat
    /// with the peer that is there already.
    async fn may_start(&self, start: &StartChat) -> Result<Option<ConversationId>> {
        let peer = &start.peer;
        self.is_another_account(peer)?;
        let note = start.note.as_deref().filter(|note| !note.trim().is_empty());
        if note.is_some_and(|note| !events::note_fits(note)) {
            return Err(UsirError::invalid_input("the note is too long"));
        }
        let existing = self
            .with_peer(peer)
            .into_iter()
            .find(|id| self.chats[id].state.is_waiting_or_active());
        if existing.is_some() {
            return Ok(existing);
        }
        if self.blocks.contains_key(peer) {
            return Err(peer_blocked());
        }
        self.unless_suspended()?;
        if note.is_some() && !start.note_via_server_confirmed {
            let never_server = self.deps.archive.setting(NEVER_SERVER).await?;
            if never_server.is_some_and(|value| value == true) {
                return Err(UsirError::new(
                    ErrorKind::InvalidInput,
                    codes::NOTE_UNCONFIRMED,
                    "the note goes through the server, which the user has not confirmed",
                ));
            }
        }
        Ok(None)
    }

    /// Fails for this account itself, and for what cannot be an account.
    fn is_another_account(&self, user: &UserId) -> Result<()> {
        if *user == self.me {
            return Err(UsirError::invalid_input("this takes another account"));
        }
        if user.localpart().is_none_or(str::is_empty) || user.server_name().is_none_or(str::is_empty) {
            return Err(UsirError::invalid_input("not an account ID"));
        }
        Ok(())
    }

    /// The room of a new chat is there, or it is not.
    pub async fn opened(&mut self, start: StartChat, outcome: Outcome<RoomId>) {
        let now = self.now();
        let peer = start.peer;
        let created = match outcome.result {
            Ok(room) if self.knows(&room) || self.can_be_chat(&room, &self.me, &peer).await == Some(false) => {
                Err(UsirError::internal("the server gave a room that is not new"))
            }
            result => result,
        };
        let result = match (created, &outcome.check) {
            (Ok(room), Some(check)) if !self.blocks.contains_key(&peer) => {
                let registration = self.registered(&peer).or_else(|| Registration::from_check(check, now));
                match registration {
                    Some(_) => {
                        let note = start.note.filter(|note| !note.trim().is_empty());
                        let clock = clock_after(Timestamp::UNIX_EPOCH, self.time());
                        let note = note.map(|text| Note {
                            id: MessageId::generate(clock, &*self.deps.rng),
                            clock,
                            text,
                        });
                        let request = ChatRequest {
                            note,
                            source: start.source,
                            at: now,
                        };
                        let (state, policy) = (ChatState::Requested, self.new_policy());
                        let mut chat = Chat::new(room, peer.clone(), state, registration, request, policy);
                        chat.name = start.name;
                        chat.record_due = true;
                        // Whoever gets the request looks at this account then.
                        chat.rotations_told = self.rotations;
                        chat.last_activity = self.time();
                        let id = self.add(chat).await;
                        self.started.insert(id.clone());
                        Ok(id)
                    }
                    None => Err(UsirError::internal("the peer lost its identity after the check")),
                }
            }
            // Blocked while the room was being created.
            (Ok(room), _) => {
                self.leave_room(room, Some(peer.clone()));
                Err(peer_blocked())
            }
            (Err(error), _) => Err(error),
        };
        for reply in self.opening.remove(&peer).unwrap_or_default() {
            self.answers.push(Answer::Chat(reply, result.clone()));
        }
    }

    // --- Accepting a request -----------------------------------------------

    fn accept(&mut self, id: ConversationId, hide_ip: bool, reply: Reply<()>) {
        let mut result = self.chat(&id).and_then(|chat| match chat.state {
            ChatState::Active => Ok(false),
            _ if self.blocks.contains_key(&chat.peer) => Err(peer_blocked()),
            _ => {
                chat.require(ChatState::Incoming)?;
                self.unless_suspended().map(|()| true)
            }
        });
        if hide_ip && result == Ok(true) {
            result = self.set_hide_ip(&id, Some(true)).map(|()| true);
        }
        match result {
            Ok(true) => {
                self.accepting.entry(id.clone()).or_default().push(reply);
                if let Some(chat) = self.chats.get_mut(&id) {
                    // In the archive before the network hears of it: the user
                    // decided, even if the app ends while joining.
                    chat.accepted = true;
                }
                self.unsaved.insert(Kept::Chat(id.clone()));
                self.tasks.schedule(Task::Accept(id), self.now());
            }
            Ok(false) => self.answers.push(Answer::Unit(reply, Ok(()))),
            Err(error) => self.answers.push(Answer::Unit(reply, Err(error))),
        }
    }

    /// This account is in the room of an accepted request.
    pub fn joined(&mut self, id: &ConversationId) {
        if let Some(chat) = self.chats.get_mut(id) {
            chat.accepted = false;
            self.activate(id, self.time());
            self.answer_accepts(id, Ok(()));
        }
    }

    /// Joining the room of an accepted request failed, and the engine does
    /// not try again on its own.
    pub fn not_joined(&mut self, id: &ConversationId, error: &UsirError) {
        if is_not_invited(error) {
            // The peer withdrew the request or left the room, or the server
            // let the invitation go: there is nothing to accept any more.
            self.leave(id);
        } else {
            if let Some(chat) = self.chats.get_mut(id) {
                chat.may_be_in |= may_have_arrived(error);
            }
            self.not_accepted(id);
            self.answer_accepts(id, Err(error.clone()));
        }
    }

    /// Nothing could be saved, so no request is accepted, except those whose
    /// rooms are being joined already.
    pub fn stop_accepting(&mut self, error: &UsirError) {
        for id in self.accepting.keys().cloned().collect::<Vec<_>>() {
            let task = Task::Accept(id.clone());
            if !self.tasks.is_running(&task) {
                self.tasks.cancel(&task);
                self.not_accepted(&id);
                self.answer_accepts(&id, Err(error.clone()));
            }
        }
    }

    fn not_accepted(&mut self, id: &ConversationId) {
        if let Some(chat) = self.chats.get_mut(id) {
            chat.accepted = false;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// Answers the calls that wait for joining the room.
    pub fn answer_accepts(&mut self, id: &ConversationId, result: Result<()>) {
        for reply in self.accepting.remove(id).unwrap_or_default() {
            self.answers.push(Answer::Unit(reply, result.clone()));
        }
    }

    // --- Blocking ----------------------------------------------------------

    pub async fn block(&mut self, user: UserId, name: Option<String>, shown: bool) -> Result<()> {
        self.is_another_account(&user)?;
        if self.blocks.contains_key(&user) {
            return Ok(());
        }
        let now = self.now();
        let block = Block {
            id: MessageId::generate(now, self.deps.rng.as_ref()).into_string(),
            user: user.clone(),
            name,
            shown,
            since: now,
        };
        self.blocks.insert(user.clone(), block);
        self.block_changed(&user);
        for id in self.with_peer(&user) {
            self.part(&id);
            self.forget_unseen(&id).await;
        }
        // Its requests that do not show yet never will.
        for room in keys_where(&self.invites, |invite| invite.inviter == user) {
            self.forget_invite(&room);
        }
        for (room, sender) in keys_where(&self.requests, |waiting| waiting.sender == user) {
            self.forget_request(&room, &sender);
        }
        // Nor do the earlier ones get an answer.
        for room in self.set_aside_of(&user) {
            self.forget_set_aside(&room);
        }
        Ok(())
    }

    /// Forgets a request that nobody has seen: the archive could not take it
    /// so far, which is where the app has the chats from.
    async fn forget_unseen(&mut self, id: &ConversationId) {
        let is_request = self.chats.get(id).is_some_and(|chat| chat.state == ChatState::Incoming);
        if is_request && let Ok(None) = self.deps.archive.conversation(id).await {
            self.remove(id);
        }
    }

    async fn unblock(&mut self, user: UserId) {
        if self.blocks.remove(&user).is_none() {
            return;
        }
        // What the peer wrote meanwhile comes once the server knows.
        self.block_changed(&user);
        // A request of this account waited meanwhile, and what the peer said
        // was not heard, nor what its server said about it.
        for id in self.with_peer(&user) {
            self.resume(&id);
            self.tell_settings(&id);
            self.deliver(&id, |line, _| line.take_up_recalls());
            self.ask_server_again(&id).await;
        }
        self.look_again(&user);
    }
}

pub(super) fn peer_blocked() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::PEER_BLOCKED,
        "the user blocked this account",
    )
}

/// The server's answer to joining a room without an invitation, or one that
/// nobody is in. Its own rules for direct chats have codes of their own.
fn is_not_invited(error: &UsirError) -> bool {
    use usir_types::error::codes::M_FORBIDDEN;
    error.code == M_FORBIDDEN || error.kind == ErrorKind::NotFound
}
