// SPDX-License-Identifier: AGPL-3.0-only

//! Chats whose peer the user names: this phone found them on the server, and
//! more than one account can be the peer.

use futures::FutureExt;
use usir_types::{ConversationId, Result, UserId, UsirError, identity};

use super::Reply;
use super::jobs::{Done, Finding, Outcome, unavailable};
use super::state::{Answer, Core, Kept};
use crate::chat::{Registration, Standing, wrong_state};

impl Core {
    /// The user says who the peer of a chat is.
    pub fn choose_peer(&mut self, id: ConversationId, peer: UserId, reply: Reply<()>) {
        match self.can_be_peer(&id, &peer) {
            Ok(()) => {
                let check = self.remote().check_peer(peer.clone());
                self.jobs
                    .push(check.map(|outcome| Done::Chosen(id, peer, outcome, reply)));
            }
            Err(error) => self.answers.push(Answer::Unit(reply, Err(error))),
        }
    }

    fn can_be_peer(&self, id: &ConversationId, user: &UserId) -> Result<()> {
        let chat = self.chat(id)?;
        if chat.has_peer() {
            return Err(wrong_state());
        }
        if !chat.others.iter().any(|other| other.user_id == *user) {
            return Err(UsirError::not_found("no such account in the room of the chat"));
        }
        Ok(())
    }

    /// The account that the user chose is checked, or it is not.
    pub async fn chosen(&mut self, id: ConversationId, peer: UserId, outcome: Outcome<Finding>, reply: Reply<()>) {
        let result = match (outcome.result, outcome.check) {
            (Err(error), _) => Err(error),
            (Ok(_), None) => Err(UsirError::internal("the check of the peer found nothing")),
            (Ok(_), Some(check)) if check.master_key.is_none() => Err(unavailable()),
            // The chat may have changed since.
            (Ok(_), Some(check)) => self.can_be_peer(&id, &peer).map(|()| check),
        };
        let result = match result {
            Ok(check) => {
                // Another chat may go by an identity of this account. If not,
                // the one counts that its server shows, as at the first
                // contact; one that fails its check stays out.
                let is_fine = Standing::of(&check, identity::Registration::None, false) == Standing::Proceed;
                let shown = || Registration::from_check(&check, self.now()).filter(|_| is_fine);
                let registration = self.registered(&peer).or_else(shown);
                self.take_peer(&id, peer, registration).await;
                Ok(())
            }
            Err(error) => Err(error),
        };
        self.answers.push(Answer::Unit(reply, result));
    }

    /// The peer of a chat that had none is `peer`, and goes by `registration`
    /// if anything is known.
    async fn take_peer(&mut self, id: &ConversationId, peer: UserId, registration: Option<Registration>) {
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        chat.peer = peer.clone();
        chat.others.retain(|other| other.user_id != peer);
        self.unsaved.insert(Kept::Chat(id.clone()));
        if let Some(line) = self.lines.get_mut(id) {
            line.set_peer(peer.clone());
        }
        if let Some(registration) = registration {
            self.identified(id, registration);
        }
        self.fit_together_with(&peer);
        for id in self.with_peer(&peer) {
            self.apply_settings(&id);
        }
        self.recall(&peer).await;
        self.refresh(id).await;
    }
}
