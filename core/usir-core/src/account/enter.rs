// SPDX-License-Identifier: AGPL-3.0-only

//! [`Account::enter`] and [`Account::enter_with_key`]: logging in.
//!
//! [`Account::enter`]: super::Account::enter
//! [`Account::enter_with_key`]: super::Account::enter_with_key

use std::sync::Arc;

use usir_security::stored_key::{self, StoredKey};
use usir_types::archive::Mutation;
use usir_types::error::codes as error_codes;
use usir_types::matrix::Device;
use usir_types::server_api::{LoginResult, ServerAddress};
use usir_types::{Archive, ErrorKind, Result, UserId, UsirError};

use super::file::{AccountFile, DeviceEntry, Entry, KeyToForget, PendingTakeover};
use super::places::{Kind, Place};
use super::standing::last_known;
use super::{Inner, Known, LOGIN_IDENTITY, Login, LoginIdentity, Phase, Reason, State};
use crate::login::other_account;

/// What the server has let the user in with.
pub(super) struct Pass {
    /// The server's answer.
    pub(super) granted: LoginResult,
    /// What the user chose.
    pub(super) identity: LoginIdentity,
    /// The key of a key identity.
    pub(super) key: Option<StoredKey>,
}

impl Pass {
    /// The key when it says itself that it is the one of the account.
    fn take_known_key(&mut self) -> Option<StoredKey> {
        let user_id = &self.granted.user_id;
        self.key.take_if(|key| key.user_id() == user_id)
    }
}

/// A login that is complete except for `account.json`.
struct Entered {
    entry: Entry,
    state: State,
    /// Whether the server said if another phone has the account.
    knows_others: bool,
}

impl State {
    /// See [`super::Account::may_enter`].
    pub(super) fn may_enter(
        &self,
        server_name: &str,
        user_id: Option<&UserId>,
        identity: &LoginIdentity,
    ) -> Result<()> {
        match (self.phase, self.reason) {
            (Phase::SignedOut | Phase::ReadOnly, _) => {}
            (Phase::ArchiveUnavailable, Some(Reason::ArchiveKeyMissing | Reason::ArchiveDamaged))
                if *identity == LoginIdentity::Key => {}
            _ => return Err(UsirError::invalid_input("there is an account on this phone")),
        }
        let is_other = |known: &Known| {
            known.server.name != server_name || user_id.is_some_and(|user_id| *user_id != known.user_id)
        };
        match self.account.as_ref().is_some_and(is_other) {
            true => Err(other_account()),
            false => Ok(()),
        }
    }
}

impl Inner {
    /// See [`super::Account::enter`] and [`super::Account::enter_with_key`].
    pub(super) async fn enter(self: Arc<Self>, server: ServerAddress, mut pass: Pass) -> Result<()> {
        let mut held = self.hold().await?;
        let now = self.state.borrow().clone();
        let user_id = pass.granted.user_id.clone();
        now.may_enter(&server.name, Some(&user_id), &pass.identity)?;
        if pass.key.is_some() {
            // What an earlier logout has left to delete must not be the one
            // that comes now.
            self.forget_key(&mut held).await?;
        }
        let known_key = pass.take_known_key();
        let brings_key = match (&known_key, &pass.key) {
            (Some(key), _) => !key.is_here(&*self.secrets).await?,
            // Whether it goes with what is here comes out after the login.
            (None, Some(_)) => match stored_key::account(&*self.secrets).await? {
                Some(here) if here != user_id => return Err(stored_key::key_identity_exists()),
                here => here.is_none(),
            },
            (None, None) => false,
        };

        // Should the app be stopped before the login is complete, the server
        // has a device that is nobody else's, and this phone a key that has
        // to go. A file that cannot be read stays as it is until then.
        let mut file = held.clone().unwrap_or_default();
        file.remember(&pass.granted.device_id);
        if brings_key {
            let user_id = Some(user_id.clone());
            file.forget_key = Some(KeyToForget { user_id });
        }
        if held.is_some() {
            self.commit(&mut held, file.clone()).await?;
        }

        let mut made = Vec::new();
        let entered = async {
            if let Some(key) = known_key {
                self.keep_key(key).await?;
            }
            self.log_in(&mut made, &file, now, server, &mut pass).await
        };
        let entered = match entered.await {
            Ok(Entered {
                entry,
                state,
                knows_others,
            }) => {
                file.account = Some(entry);
                file.ended = None;
                // The key that is here now is that of this login.
                file.forget_key.take_if(|_| pass.identity == LoginIdentity::Key);
                let login = state.login.clone();
                match self.commit(&mut held, file).await {
                    Ok(()) => {
                        self.state.send_replace(state);
                        Ok(knows_others)
                    }
                    Err(e) => {
                        login.into_iter().for_each(|login| self.log_out_at_server(login));
                        Err(e)
                    }
                }
            }
            Err(e) => Err(e),
        };
        if entered.is_err() {
            for place in made {
                // What stays goes with the next sweep.
                let _ = self.places.remove(&place).await;
            }
            if brings_key {
                // The file says so as well, unless nobody can read it.
                let _ = stored_key::delete(&*self.secrets, Some(&user_id)).await;
                let _ = self.forget_key(&mut held).await;
            }
        }
        drop(held);
        let knows_others = entered?;
        self.sweep_soon();
        self.hold_takeover(knows_others);
        Ok(())
    }

    /// Puts `key`, with which the server has let the user in, into the secure
    /// storage.
    async fn keep_key(&self, mut key: StoredKey) -> Result<()> {
        key.set_registered();
        key.store(&*self.secrets).await
    }

    /// Everything of the new login, in places of its own, which go into
    /// `made`. The key that is left in `pass` is kept once it is known to be
    /// that of the account.
    async fn log_in(
        self: &Arc<Self>,
        made: &mut Vec<Place>,
        file: &AccountFile,
        now: State,
        server: ServerAddress,
        pass: &mut Pass,
    ) -> Result<Entered> {
        let key = pass.key.take();
        let Pass { granted, identity, .. } = &*pass;
        // What this phone itself could fail at comes first: once the server
        // has made the device, the other phone hears of it.
        let stores = self.places.create(Kind::Device).await?;
        made.push(stores.clone());
        let (device, store_key) = self.new_device(&server, &stores).await?;
        let had_messages = now.archive.is_some();
        let (archive_slot, archive) = match (now.archive, &file.account) {
            (Some(archive), Some(entry)) => (entry.archive.clone(), archive),
            _ => {
                let place = self.places.create(Kind::Archive).await?;
                made.push(place.clone());
                (place.slot().clone(), self.open_archive(&place).await?)
            }
        };

        let logs_in = device.matrix.login_with_token(&granted.login_token, &granted.device_id);
        let session = self.answer(logs_in).await?;
        let login = Login {
            device_id: session.device_id.clone(),
            device,
            server: self.servers.open(&server, Some(&session.access_token)),
        };
        let as_granted = session.user_id == granted.user_id && session.device_id == granted.device_id;
        let kept = async {
            if !as_granted {
                return Err(UsirError::new(
                    ErrorKind::Unavailable,
                    error_codes::M_UNKNOWN,
                    "the server logged in another account or device than it had said",
                ));
            }
            if let Some(key) = key {
                let Device { matrix, crypto, .. } = &login.device;
                let key = self
                    .answer(key.of_account(&granted.user_id, &**matrix, &**crypto))
                    .await?;
                self.keep_key(key).await?;
            }
            self.keep_device(&stores, &store_key, session, identity).await?;
            let setting = Mutation::SetSetting {
                key: LOGIN_IDENTITY.to_owned(),
                value: Some(serde_json::to_value(identity).expect("JSON")),
            };
            archive.commit(vec![setting]).await
        };
        if let Err(e) = kept.await {
            self.log_out_at_server(login);
            return Err(e);
        }

        let mut entry = Entry {
            server: server.clone(),
            user_id: granted.user_id.clone(),
            archive: archive_slot,
            device: None,
            before: file.before_the_next(now.reason),
        };
        let mut pending = granted.takeover_required;
        let listed = match pending {
            true => self.answer(self.listed(&login)).await.ok(),
            // There is no other device.
            false => Some(vec![login.device_id.clone()]),
        };
        let is_alone = listed.as_ref().map(|listed| login.is_alone(listed, &file.devices));
        match (is_alone, &listed) {
            (Some(true), Some(listed)) => entry.check_before(listed, &file.devices),
            (Some(false), _) => entry.before.clear(),
            // Whoever finds that out sees to it.
            _ => {}
        }
        if pending && is_alone == Some(true) {
            // The server counts on an earlier login of this phone.
            pending = self.answer(login.server.complete_takeover()).await.is_err();
        }
        entry.device = Some(DeviceEntry {
            id: login.device_id.clone(),
            stores: stores.slot().clone(),
            takeover: pending.then_some(PendingTakeover {
                had_messages,
                is_alone: is_alone == Some(true),
            }),
            deletion: None,
        });
        let state = State {
            phase: if pending {
                Phase::TakeoverPending
            } else {
                Phase::SignedIn
            },
            reason: None,
            account: Some(Known {
                server,
                user_id: granted.user_id.clone(),
            }),
            // From an earlier login: the server says soon whether that is
            // still so.
            suspension: last_known(&archive).await,
            report_decided: None,
            archive: Some(archive),
            login: Some(login),
            new_phone: None,
            is_damaged: now.is_damaged,
            losses: now.losses,
            before_repair: None,
        };
        Ok(Entered {
            entry,
            state,
            knows_others: is_alone.is_some(),
        })
    }
}
