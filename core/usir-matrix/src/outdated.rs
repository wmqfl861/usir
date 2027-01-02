// SPDX-License-Identifier: AGPL-3.0-only

//! A message waits for the devices of an account no longer than the server
//! takes to answer.
//!
//! The SDK keeps the devices of everybody in an encrypted room up to date. It
//! marks an account that is new there, or whose devices have changed as a sync
//! says, and asks the server for those of everybody marked right before and
//! right after a sync. When it knows no device of somebody who is marked and in
//! the room, a message waits for that answer, up to five seconds. This phone
//! does not count, and an account has one phone. So the SDK never knows a
//! device of its own account, and the syncs mark that one often: Synapse says
//! that its devices may have changed when it shows its member event, and that
//! comes with a message of its own after one in another room.
//!
//! The message that waits holds a lock, and the SDK wants the same one before
//! it asks. So nobody asks, the message goes out after five seconds, and until
//! then no sync goes on. It is the same without the lock for somebody who has
//! no device at all and has just come, while the sync waits for news.
//!
//! So whoever sends a message asks when nobody else does
//! ([`Outdated::ask_during`]). That changes nothing about who gets room keys:
//! the question, and what becomes of the answer, are the SDK's own. It takes in
//! only the last questions that it has made. So a message does not ask while
//! the SDK does: after a while away there can be hundreds of accounts, and over
//! a slow network they would be asked for again with every message.
//!
//! To be checked with every upgrade of the SDK, which the tests in
//! `tests/requests.rs` do: that it stores the accounts that it marks with
//! `save_tracked_users`, and that `outgoing_requests` has the questions and
//! reads `get_unsent_secret_requests` after it has made them.

use std::convert::Infallible;
use std::pin::pin;

use futures::future::{self, Either};
use futures::lock::Mutex as AsyncMutex;
use futures::stream::{FuturesUnordered, StreamExt};
use matrix_sdk::Client;
use matrix_sdk::ruma::api::client::keys::get_keys;
use matrix_sdk_base::BaseClient;
use matrix_sdk_base::crypto::types::requests::AnyOutgoingRequest;
use tokio::sync::watch;

/// Whether somebody asks for the devices of the accounts that the SDK has
/// marked.
pub(crate) struct Outdated {
    /// An account may be marked, and nobody asks for it.
    unasked: watch::Sender<bool>,
    /// One message asks at a time.
    turn: AsyncMutex<()>,
}

impl Default for Outdated {
    /// The app may have ended the last time before it had an answer.
    fn default() -> Self {
        Self {
            unasked: watch::Sender::new(true),
            turn: AsyncMutex::default(),
        }
    }
}

/// Somebody asks as long as this is there.
pub(crate) struct Asking<'a> {
    outdated: &'a Outdated,
    /// Everybody is known now.
    is_answered: bool,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        if !self.is_answered {
            self.outdated.marked();
        }
    }
}

impl Outdated {
    /// The SDK has marked an account.
    pub(crate) fn marked(&self) {
        self.unasked.send_replace(true);
    }

    /// The SDK has made questions for everybody who is marked.
    pub(crate) fn asked(&self) {
        self.unasked.send_replace(false);
    }

    /// For as long as the questions that the SDK makes may get an answer.
    pub(crate) fn asking(&self) -> Asking<'_> {
        Asking {
            outdated: self,
            is_answered: false,
        }
    }

    /// Does `work`, in which the SDK may wait for the devices of somebody who
    /// is marked. Meanwhile this asks for them whenever nobody else does.
    pub(crate) async fn ask_during<T>(&self, client: &Client, base: &BaseClient, work: impl Future<Output = T>) -> T {
        let asks = async {
            let mut unasked = self.unasked.subscribe();
            // `self` has the other end, so this does not fail.
            while unasked.wait_for(|unasked| *unasked).await.is_ok() {
                let _turn = self.turn.lock().await;
                // Another message may have asked before it was this one's turn.
                let is_unasked = *self.unasked.borrow();
                if is_unasked && !self.ask(client, base).await {
                    // `work` hardly gets through either.
                    break;
                }
            }
            future::pending::<Infallible>().await
        };
        match future::select(pin!(work), pin!(asks)).await {
            Either::Left((done, _)) => done,
            Either::Right((never, _)) => match never {},
        }
    }

    /// Asks the server for the devices of everybody who is marked, as the SDK
    /// does it itself. Whether all questions were answered.
    async fn ask(&self, client: &Client, base: &BaseClient) -> bool {
        let Some(machine) = base.olm_machine().await.clone() else {
            return false;
        };
        let mut asking = self.asking();
        let Ok(requests) = machine.outgoing_requests().await else {
            return false;
        };
        // The other requests go out with the next sync.
        let mut answers = FuturesUnordered::new();
        for request in &requests {
            if let AnyOutgoingRequest::KeysQuery(query) = request.request() {
                let mut question = get_keys::v3::Request::new();
                question.device_keys = query.device_keys.clone();
                answers.push(async {
                    match client.send(question).await {
                        Ok(answer) => machine
                            .mark_request_as_sent(request.request_id(), &answer)
                            .await
                            .is_ok(),
                        Err(_) => false,
                    }
                });
            }
        }
        let mut all = true;
        while let Some(answered) = answers.next().await {
            all &= answered;
        }
        asking.is_answered = all;
        asking.is_answered
    }
}
