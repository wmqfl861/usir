// SPDX-License-Identifier: AGPL-3.0-only

//! How safe the account is, for the app to show (C1 `SecurityState` and
//! `OwnLink`): whether this phone holds the encryption identity of the
//! account, whether somebody else may have its keys, what brings them back
//! when the phone is lost, and the link by which others verify the account.
//!
//! This phone looks again after every sync, as the server may show another
//! identity by then; it needs no answer for that. Only what recovers a
//! regular account the server has to say. It is asked once each time that the
//! app opens, once a day, after a change of the keys, and once this phone has
//! got hold of the identity.
//!
//! What was found stays while everything rests or is made anew, so that the
//! app does not take it back in between.

use std::future::ready;
use std::sync::Arc;

use futures::StreamExt;
use futures::stream::BoxStream;
use tokio::sync::{Mutex, Notify, watch};
use usir_security::provider::{Concern, DeviceIdentity, Recovery, Replacement, SetUp, Standing};
use usir_types::{Clock, DeviceId, Result};

use super::modules::Turn;
use super::pace::{Pace, Rounds};
use super::present::{changes_only, together, values};
use super::set_up::Contact;
use super::signals::Session;
use super::{Online, Work};
use crate::account::{Account, Login, Phase, State, is_key_identity};

/// Whether this phone holds the encryption identity of the account (C1
/// `EncryptionState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encryption {
    /// Nobody knows: there is no login, or this phone has none and has not
    /// reached the server since the app was opened.
    Unknown,
    /// This phone is at it, without the user ([`DeviceIdentity::set_up`]),
    /// or has not finished what they began ([`DeviceIdentity::is_half_reset`],
    /// [`Replacement::UnderWay`]).
    SettingUp,
    /// It does.
    Ready,
    /// The account has one that this phone does not hold, and only the user
    /// can bring it here.
    NotHeld,
}

/// How safe the account on this phone is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
    /// Whether the account is a key identity; `false` without an account.
    pub is_key_identity: bool,
    /// Whether this phone holds the encryption identity of the account.
    pub encryption: Encryption,
    /// What brings the keys of a regular account back on a new phone. `None`
    /// when nobody knows, and for a key identity, which has its backup.
    pub recovery: Option<Recovery>,
    /// The user is to hear that nothing does.
    pub reminds_of_recovery: bool,
    /// How far replacing the key of a key identity is.
    pub key_replacement: Replacement,
    /// What the user has to hear about the identity of the account, the most
    /// urgent first.
    pub concerns: Vec<Concern>,
    /// The account's own user link, once this phone holds what is in it, and
    /// unless a new key is taking its place.
    pub link: Option<String>,
    /// Whether others may scan that link, which verifies the account.
    pub shows_qr_code: bool,
}

/// What was found out for a login: the device that it is of, and that.
pub(super) type Found = Option<(DeviceId, Security)>;

impl Security {
    fn unknown(is_key_identity: bool) -> Self {
        Self {
            is_key_identity,
            encryption: Encryption::Unknown,
            recovery: None,
            reminds_of_recovery: false,
            key_replacement: Replacement::None,
            concerns: Vec::new(),
            link: None,
            shows_qr_code: false,
        }
    }

    /// How safe the account in `state` is, as far as that was `found`. `None`
    /// for the moment that it takes to look after a login.
    pub(super) fn of(state: &State, found: Found) -> Option<Self> {
        let Some(login) = &state.login else {
            let account = state.account.as_ref();
            return Some(Self::unknown(account.is_some_and(|known| known.is_key_identity())));
        };
        let (_, mut security) = found.filter(|(device, _)| *device == login.device_id)?;
        // It is for the phone that has the account to say.
        security.reminds_of_recovery &= state.phase == Phase::SignedIn;
        Some(security)
    }
}

impl Online {
    /// How safe the account is: now, and every change.
    pub fn security(&self) -> BoxStream<'static, Security> {
        let states = together(values(self.account.states()), values(self.found.clone()));
        let known = states.filter_map(|(state, found)| ready(Security::of(&state, found)));
        changes_only(known.boxed())
    }

    /// Sets what brings the keys of a regular account back, as
    /// [`DeviceIdentity::set_recovery`] does. Fails as that does, and as
    /// [`Self::with`].
    pub async fn set_recovery(&self, secret: &str) -> Result<()> {
        self.with(|modules| async move {
            let changing = modules.keys_may_change();
            let done = modules.identity.set_recovery(secret).await;
            changing.is_over().await;
            done
        })
        .await
    }

    /// The user has read that nothing brings the keys back, and is not to
    /// hear of it for a while ([`DeviceIdentity::put_off_recovery`]).
    pub async fn put_off_recovery(&self) -> Result<()> {
        self.with(|modules| async move {
            modules.identity.put_off_recovery().await?;
            modules.security.look().await;
            Ok(())
        })
        .await
    }

    /// The user has read about `concern` ([`DeviceIdentity::was_read`]).
    pub async fn was_read(&self, concern: Concern) -> Result<()> {
        self.with(|modules| async move {
            modules.identity.was_read(concern).await?;
            modules.security.look().await;
            Ok(())
        })
        .await
    }
}

/// What the server was asked about it.
#[derive(Default)]
pub(super) struct Asked {
    /// When to ask it again.
    pace: Pace,
    /// This phone held the identity of the account the last time.
    was_held: bool,
}

/// Knows how safe the account is while that is logged in.
pub(super) struct SecurityKeeper {
    login: Login,
    is_key_identity: bool,
    identity: Arc<DeviceIdentity>,
    set_up: watch::Receiver<Option<SetUp>>,
    contact: watch::Receiver<Contact>,
    turn: Turn,
    account: Account,
    clock: Arc<dyn Clock>,
    says: watch::Sender<Found>,
    /// Something may be different, says somebody who cannot wait.
    differs: Notify,
    asked: Arc<Mutex<Asked>>,
    /// See [`Rounds::is_elsewhere`]. Held while this looks.
    is_elsewhere: Arc<Mutex<Option<bool>>>,
}

impl SecurityKeeper {
    pub(super) fn new(
        session: &Session,
        identity: Arc<DeviceIdentity>,
        rounds: &Rounds,
        turn: Turn,
        work: &Work,
    ) -> Self {
        Self {
            login: session.login.clone(),
            is_key_identity: is_key_identity(&session.user_id),
            identity,
            set_up: rounds.set_up.subscribe(),
            contact: rounds.contact.subscribe(),
            turn,
            account: work.account.clone(),
            clock: work.clock.clone(),
            says: work.found.clone(),
            differs: Notify::new(),
            asked: rounds.security.clone(),
            is_elsewhere: rounds.is_elsewhere.clone(),
        }
    }

    /// Looks again whenever something may have changed.
    pub(super) async fn keep_looking(self: Arc<Self>) {
        let (mut contact, mut set_up) = (self.contact.clone(), self.set_up.clone());
        loop {
            tokio::select! {
                Ok(()) = contact.changed() => {}
                Ok(()) = set_up.changed() => {}
                () = self.differs.notified() => {}
                else => return,
            }
            self.look().await;
        }
    }

    /// Has [`Self::keep_looking`] look again now.
    pub(super) fn look_soon(&self) {
        self.differs.notify_one();
    }

    /// Asks the server for what only that knows, each time that it turns out
    /// to be there and it is time to.
    pub(super) async fn keep_asking(self: Arc<Self>) {
        let (mut contact, mut set_up) = (self.contact.clone(), self.set_up.clone());
        let mut asked = self.asked.lock().await;
        loop {
            tokio::select! {
                Ok(()) = contact.changed() => {}
                Ok(()) = set_up.changed() => {}
                else => return,
            }
            let now = *contact.borrow_and_update();
            // The days without a recovery key count from the first answer that
            // this phone gets while it holds the identity.
            let is_held = self.login.device.crypto.held_master_key().await;
            let is_held = is_held.is_ok_and(|held| held.is_some());
            let is_new = is_held && !asked.was_held;
            if now.times == 0 || !is_new && !asked.pace.is_due(self.clock.uptime(), now) {
                continue;
            }
            let answer = self.ask().await;
            asked.was_held = is_held;
            asked.pace.done(&answer, self.clock.uptime(), now);
            if let Err(refusal) = &answer {
                self.account.refused(&self.login.device_id, refusal).await;
            }
            self.look().await;
        }
    }

    async fn ask(&self) -> Result<()> {
        let looked = self.look_elsewhere().await;
        self.identity.look_at_recovery().await.and(looked)
    }

    /// Finds out whether a regular account has an identity that this phone
    /// does not hold. Once the phone has the account, it hears of that from
    /// what sets it up; the user of a new phone has to know before.
    async fn look_elsewhere(&self) -> Result<()> {
        let crypto = &self.login.device.crypto;
        if self.is_key_identity || self.turn.has_come() || crypto.held_master_key().await?.is_some() {
            return Ok(());
        }
        let shown = crypto.own_cross_signing().await?;
        *self.is_elsewhere.lock().await = Some(shown.master_key.is_some() && !shown.has_private_keys);
        Ok(())
    }

    /// Finds out how it is now, and says so. Asks no server.
    pub(super) async fn look(&self) {
        let is_elsewhere = self.is_elsewhere.lock().await;
        let device = &self.login.device_id;
        let before = self.says.borrow().clone().filter(|(of, _)| of == device);
        let before = before.map(|(_, security)| security);
        let now = match self.find(before.as_ref(), *is_elsewhere).await {
            Ok(security) => security,
            // What cannot be read right now is as it was.
            Err(_) => before.unwrap_or_else(|| Security::unknown(self.is_key_identity)),
        };
        let now = Some((device.clone(), now));
        self.says.send_if_modified(|said| {
            let is_news = *said != now;
            *said = now;
            is_news
        });
    }

    async fn find(&self, before: Option<&Security>, is_elsewhere: Option<bool>) -> Result<Security> {
        let crypto = &self.login.device.crypto;
        // First of all: when it is done by now, the keys are there to find.
        let set_up = *self.set_up.borrow();
        let is_held = crypto.held_master_key().await?.is_some();
        let recovery = self.identity.known_recovery().await?;
        let remind_from = recovery.and_then(|recovery| recovery.remind_from);
        let Standing {
            concerns,
            shows_qr_code,
        } = self.identity.standing().await?;
        let key_replacement = self.identity.replacement().await?;
        let is_under_way = key_replacement == Replacement::UnderWay;
        let link = match is_under_way {
            // What is in it is about to go.
            true => None,
            false => self.identity.own_link().await?,
        };
        Ok(Security {
            is_key_identity: self.is_key_identity,
            encryption: match is_held {
                _ if is_under_way => Encryption::SettingUp,
                true if self.identity.is_half_reset().await? => Encryption::SettingUp,
                true => Encryption::Ready,
                false => self.missing(before.map(|before| before.encryption), set_up, is_elsewhere),
            },
            recovery: recovery.map(|recovery| recovery.has),
            reminds_of_recovery: remind_from.is_some_and(|from| from <= self.clock.now()),
            key_replacement,
            concerns,
            shows_qr_code: link.is_some() && shows_qr_code,
            link,
        })
    }

    /// How it stands with the encryption when this phone does not hold the
    /// identity: `before` is what this found the last time.
    fn missing(&self, before: Option<Encryption>, set_up: Option<SetUp>, is_elsewhere: Option<bool>) -> Encryption {
        let has_answer = self.is_key_identity || self.turn.has_come() || is_elsewhere.is_some();
        match set_up {
            Some(SetUp::NotReset) => Encryption::SettingUp,
            // Once it was ready, the server has shown another identity.
            Some(SetUp::NotHeld | SetUp::Ready) => Encryption::NotHeld,
            None if is_elsewhere == Some(true) => Encryption::NotHeld,
            None => match before.unwrap_or(Encryption::Unknown) {
                Encryption::Ready | Encryption::NotHeld => Encryption::NotHeld,
                _ if has_answer && self.contact.borrow().times > 0 => Encryption::SettingUp,
                before => before,
            },
        }
    }
}
