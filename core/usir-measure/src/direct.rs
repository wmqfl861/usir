// SPDX-License-Identifier: AGPL-3.0-only

//! How often two phones connect directly, and how long that takes
//! (docs/verification/02). One of them waits ([`answer`]); on the other one
//! the tester types in the account that the first one shows ([`rounds`]).
//!
//! They connect as direct chats do, with the same [`Connector`]. The room that
//! this is about is made up, so the chats of both phones take no notice. Only
//! what is tried while both are there counts, so before each round the phone
//! asks the other one.

use std::collections::HashMap;
use std::future::ready;
use std::pin::pin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::stream::select;
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_types::clock::timeout;
use usir_types::matrix::{DeviceTarget, SyncItem, ToDeviceEvent};
use usir_types::signaling::{IncomingSignal, SignalBody, Signaling};
use usir_types::transport::{ConnectRequest, Connector};
use usir_types::{
    Clock, ConnectionKind, DeviceKey, ErrorKind, MasterKey, MatrixGateway, Result, RoomId, Timestamp, UserId, UsirError,
};

use crate::{Measurement, Record, Word, timed};

/// The error codes of this module.
pub mod codes {
    /// The other phone does not answer: it is not waiting, or there is no such
    /// account.
    pub const NOBODY_THERE: &str = "USIR_DIAGNOSTICS_NOBODY_THERE";
}

/// Asks a phone whether it is waiting, in an encrypted message to the device.
/// It says nothing.
const HELLO: &str = "org.usir.measure.hello";
/// The answer, the same way: a [`Network`].
const HERE: &str = "org.usir.measure.here";
/// The direct chat that the channels are for. There is none.
const ROOM: &str = "!measure:usir.invalid";

/// How long the other phone has to answer.
const PATIENCE: Duration = Duration::from_secs(30);
/// After this the phone asks again: the other one may only just have begun to
/// wait.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// Between two rounds. The relays have let go of the last channel by then.
const PAUSE: Duration = Duration::from_secs(2);
/// How long a frame may take there and back.
const THERE_AND_BACK: Duration = Duration::from_secs(10);
/// How much a waiting phone does at once. One phone after the other asks, but
/// anyone who knows the account can.
const MOST_AT_ONCE: usize = 10;
/// What counts of the name of a network, in characters.
const LONGEST_NAME: usize = 40;

/// The network that a phone is in, as its tester describes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    /// Such as `移动-5G-广州`.
    pub name: String,
    /// Whether it is in mainland China: when both are, the results count by
    /// themselves too.
    pub in_mainland: bool,
}

/// One side: what a phone connects with.
#[derive(Clone, Copy)]
pub struct Side<'a> {
    /// Takes messages to other devices.
    pub matrix: &'a dyn MatrixGateway,
    /// Brings the offers.
    pub signaling: &'a dyn Signaling,
    /// Makes the channels.
    pub connector: &'a dyn Connector,
    /// The time.
    pub clock: &'a dyn Clock,
}

/// Another phone.
#[derive(Clone)]
struct Other {
    device: DeviceTarget,
    key: DeviceKey,
    /// Of the identity that vouches for the device. The testers have only just
    /// made the accounts, so nobody knows it from before.
    master_key: MasterKey,
}

enum Heard {
    Hello(ToDeviceEvent),
    Signal(IncomingSignal),
}

/// Waits for other phones, tells them about `network` and sends back whatever
/// comes through a channel that they ask for. `came_up` hears of each channel.
/// Goes on until it is dropped, or the phone's account logs out.
pub async fn answer(side: Side<'_>, network: &Network, came_up: &(dyn Fn() + Sync)) {
    let known = &Mutex::new(HashMap::new());
    let hellos = side.heard(HELLO).map(Heard::Hello);
    let signals = side.signaling.subscribe().map(Heard::Signal);
    let answer = |heard| async move {
        // A phone that hears nothing asks again, and one whose channel does not
        // come up writes that down.
        let _ = match heard {
            Heard::Hello(hello) => side.say_here(&hello, network, known).await,
            Heard::Signal(signal) => side.take(signal, known, came_up).await,
        };
    };
    select(hellos, signals).for_each_concurrent(MOST_AT_ONCE, answer).await;
}

/// Asks the phone of `user` for its network. Fails with
/// [`codes::NOBODY_THERE`] when it does not answer.
pub async fn meet(side: Side<'_>, user: &UserId) -> Result<Network> {
    side.ask(user).await.map(|(_, network)| network)
}

/// Connects to the phone of `user` `rounds` times. `record` gets the number of
/// the round, from 1, with each result:
///
/// - `p2p_answer`: from the offer to its answer;
/// - `p2p_candidates`: from then until the phone knows all its addresses, left
///   out when the channel is up before that;
/// - `p2p_handshake`: from the answer until the channel is up;
/// - `p2p_direct` or `p2p_relayed`: all of it, for a channel that is up, by the
///   way that it takes;
/// - `p2p_direct_rtt` or `p2p_relayed_rtt`: a frame there and back;
/// - `p2p`: how long it took until it failed.
///
/// Fails with [`codes::NOBODY_THERE`] when the other phone is not there any
/// more.
pub async fn rounds(
    side: Side<'_>,
    user: &UserId,
    rounds: u32,
    record: &mut (dyn FnMut(u32, Measurement) + Send),
) -> Result<()> {
    for number in 1..=rounds {
        if number > 1 {
            side.clock.sleep(PAUSE).await;
        }
        let (other, _) = side.ask(user).await?;
        side.connect(&other, &mut |result| record(number, result)).await;
    }
    Ok(())
}

type Known = Mutex<HashMap<DeviceKey, Other>>;

fn lock(known: &Known) -> MutexGuard<'_, HashMap<DeviceKey, Other>> {
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Side<'_> {
    /// The messages of this type that come from now on.
    fn heard(&self, event_type: &'static str) -> impl Stream<Item = ToDeviceEvent> + use<> {
        self.matrix.subscribe().filter_map(move |item| {
            ready(match item {
                SyncItem::ToDevice(event) if event.event_type == event_type => Some(event),
                _ => None,
            })
        })
    }

    /// The phone of `user`: the one with this key, or else the first one that
    /// the account's identity vouches for.
    async fn find(&self, user: &UserId, key: Option<&DeviceKey>) -> Result<Option<Other>> {
        let devices = self.matrix.devices(user).await?;
        Ok(devices.into_iter().find_map(|device| {
            let found = Other {
                key: device.key?,
                master_key: device.signed_by?,
                device: DeviceTarget {
                    user_id: device.user_id,
                    device_id: device.device_id,
                },
            };
            key.is_none_or(|key| found.key == *key).then_some(found)
        }))
    }

    async fn send(&self, to: &Other, event_type: &str, content: Value) -> Result<()> {
        let to_it = std::slice::from_ref(&to.device);
        self.matrix
            .send_to_device(event_type, to_it, &to.master_key, content)
            .await
            .map(drop)
    }

    // -- waiting ----------------------------------------------------------------

    /// Answers a [`HELLO`].
    async fn say_here(&self, hello: &ToDeviceEvent, network: &Network, known: &Known) -> Result<()> {
        let Some(key) = &hello.sender_key else {
            return Ok(());
        };
        let before = lock(known).get(key).cloned();
        let other = match before {
            Some(other) => other,
            None => match self.find(&hello.sender, Some(key)).await? {
                Some(other) => other,
                None => return Ok(()),
            },
        };
        lock(known).insert(key.clone(), other.clone());
        self.send(&other, HERE, json!(network)).await
    }

    /// Takes the channel that a phone offers which has said hello, and sends
    /// back what comes until it is closed.
    async fn take(&self, signal: IncomingSignal, known: &Known, came_up: &(dyn Fn() + Sync)) -> Result<()> {
        let is_offer = matches!(signal.signal.body, SignalBody::Offer(_)) && signal.signal.room_id.as_str() == ROOM;
        let known = lock(known).get(&signal.sender_key).cloned();
        let (true, Some(other)) = (is_offer, known) else {
            return Ok(());
        };
        let offer = IncomingSignal {
            // This phone may not have known it when the offer came.
            sender_master_key: signal.sender_master_key.or(Some(other.master_key.clone())),
            ..signal
        };
        let attempt = self.connector.accept(&offer, &other.master_key, false).await?;
        let channel = attempt.connected().await?;
        came_up();
        let back = async {
            while let Some(frame) = channel.recv().await? {
                channel.send(frame).await?;
            }
            Ok(())
        };
        let ended = back.await;
        // The relay gets its ports back at once. Those of a phone that only
        // forgets a channel stay taken for ten minutes.
        channel.close().await;
        ended
    }

    // -- connecting -------------------------------------------------------------

    /// Asks the phone of `user` until it answers.
    async fn ask(&self, user: &UserId) -> Result<(Other, Network)> {
        let mut answers = pin!(self.heard(HERE));
        let asking = async {
            loop {
                let other = self.find(user, None).await?;
                if let Some(other) = &other {
                    self.send(other, HELLO, json!({})).await?;
                }
                let answer = async {
                    while let Some(answer) = answers.next().await {
                        let network = Network::from_other(&answer.content);
                        match (&other, network) {
                            (Some(other), Some(network)) if answer.sender_key.as_ref() == Some(&other.key) => {
                                return Ok((other.clone(), network));
                            }
                            _ => {}
                        }
                    }
                    Err(UsirError::closed("the account has logged out"))
                };
                if let Ok(answer) = timeout(self.clock, ASK_AGAIN, answer).await {
                    return answer;
                }
            }
        };
        timeout(self.clock, PATIENCE, asking)
            .await
            .unwrap_or_else(|_| Err(nobody_there()))
    }

    /// Connects to `other` once. See [`rounds`] for the results.
    async fn connect(&self, other: &Other, record: Record<'_>) {
        let begin = self.clock.now();
        let request = ConnectRequest {
            room_id: RoomId::new(ROOM),
            peer: other.device.clone(),
            master_key: other.master_key.clone(),
            relay_only: false,
        };
        let failed = |error: UsirError| Measurement {
            error: Some(error.word()),
            ..span("p2p", begin, self.clock.now())
        };
        let attempt = match self.connector.connect(request).await {
            Ok(attempt) => attempt,
            Err(error) => return record(failed(error)),
        };
        let channel = attempt.connected().await;
        let times = attempt.timings();
        if let Some(answered) = times.answered {
            record(span("p2p_answer", times.started, answered));
            if let Some(gathered) = times.gathered {
                record(span("p2p_candidates", answered, gathered));
            }
        }
        let channel = match channel {
            Ok(channel) => channel,
            Err(error) => return record(failed(error)),
        };
        let connected = times.connected.unwrap_or_else(|| self.clock.now());
        if let Some(answered) = times.answered {
            record(span("p2p_handshake", answered, connected));
        }
        let (all, rtt) = match times.kind.unwrap_or_else(|| channel.connection_kind()) {
            ConnectionKind::Direct => ("p2p_direct", "p2p_direct_rtt"),
            ConnectionKind::Relayed => ("p2p_relayed", "p2p_relayed_rtt"),
        };
        record(span(all, times.started, connected));
        let there_and_back = async {
            channel.send(b"there and back".to_vec()).await?;
            let back = channel.recv().await?;
            back.ok_or_else(|| UsirError::closed("the other phone has closed the channel"))
        };
        let there_and_back = async { timeout(self.clock, THERE_AND_BACK, there_and_back).await? };
        // What stopped it is on record.
        let _ = timed(self.clock, record, rtt, None, there_and_back).await;
        channel.close().await;
    }
}

impl Network {
    /// The network in an answer, which can say anything.
    fn from_other(content: &Value) -> Option<Self> {
        let mut network = Self::deserialize(content).ok()?;
        if let Some((end, _)) = network.name.char_indices().nth(LONGEST_NAME) {
            network.name.truncate(end);
        }
        Some(network)
    }
}

fn span(step: &'static str, begin: Timestamp, end: Timestamp) -> Measurement {
    Measurement {
        step,
        ms: end.saturating_duration_since(begin).as_secs_f64() * 1000.0,
        at: end,
        family: None,
        error: None,
    }
}

fn nobody_there() -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::NOBODY_THERE,
        "the other phone does not answer",
    )
}
