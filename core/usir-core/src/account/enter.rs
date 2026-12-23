// SPDX-License-Identifier: AGPL-3.0-only

//! [`Account::enter`]: logging in.
//!
//! [`Account::enter`]: super::Account::enter

use std::sync::Arc;

use usir_types::archive::Mutation;
use usir_types::error::codes as error_codes;
use usir_types::server_api::{LoginResult, ServerAddress};
use usir_types::{Archive, ErrorKind, Result, UserId, UsirError};

use super::file::{AccountFile, DeviceEntry, Entry, PendingTakeover};
use super::places::{Kind, Place};
use super::{Inner, Known, LOGIN_IDENTITY, Login, LoginIdentity, Phase, Reason, State};
use crate::login::codes;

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
        server: &ServerAddress,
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
            known.server.name != server.name || user_id.is_some_and(|user_id| *user_id != known.user_id)
        };
        match self.account.as_ref().is_some_and(is_other) {
            true => Err(UsirError::new(
                ErrorKind::Conflict,
                codes::OTHER_ACCOUNT,
                "the login is for another account than the one on this phone",
            )),
            false => Ok(()),
        }
    }
}

impl Inner {
    /// See [`super::Account::enter`].
    pub(super) async fn enter(
        self: Arc<Self>,
        server: ServerAddress,
        granted: LoginResult,
        identity: LoginIdentity,
    ) -> Result<()> {
        let mut held = self.file.lock().await;
        let now = self.state.borrow().clone();
        now.may_enter(&server, Some(&granted.user_id), &identity)?;

        // Should the app be stopped before the login is complete, the server
        // has a device that is nobody else's. A file that cannot be read
        // stays as it is until then.
        let mut file = held.clone().unwrap_or_default();
        file.remember(&granted.device_id);
        // The key that is here now is that of this login.
        file.forget_key.take_if(|_| identity == LoginIdentity::Key);
        if held.is_some() {
            self.commit(&mut held, file.clone()).await?;
        }

        let mut made = Vec::new();
        let entered = match self.log_in(&mut made, &file, now, server, &granted, &identity).await {
            Ok(Entered {
                entry,
                state,
                knows_others,
            }) => {
                file.account = Some(entry);
                file.ended = None;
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
        }
        drop(held);
        let knows_others = entered?;
        self.sweep_soon();
        self.hold_takeover(knows_others);
        Ok(())
    }

    /// Everything of the new login, in places of its own, which go into
    /// `made`.
    async fn log_in(
        self: &Arc<Self>,
        made: &mut Vec<Place>,
        file: &AccountFile,
        now: State,
        server: ServerAddress,
        granted: &LoginResult,
        identity: &LoginIdentity,
    ) -> Result<Entered> {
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
                (place.slot().clone(), self.places.open_archive(&place).await?)
            }
        };

        let session = device
            .matrix
            .login_with_token(&granted.login_token, &granted.device_id)
            .await?;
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
            self.keep_device(&stores, &store_key, session).await?;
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

        let mut pending = granted.takeover_required;
        let mut knows_others = true;
        if pending {
            match self.is_alone(&login, &file.devices).await {
                // The server counts on an earlier login of this phone.
                Ok(true) => pending = login.server.complete_takeover().await.is_err(),
                Ok(false) => {}
                Err(_) => knows_others = false,
            }
        }
        let entry = Entry {
            server: server.clone(),
            user_id: granted.user_id.clone(),
            archive: archive_slot,
            device: Some(DeviceEntry {
                id: login.device_id.clone(),
                stores: stores.slot().clone(),
                takeover: pending.then_some(PendingTakeover { had_messages }),
            }),
        };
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
            archive: Some(archive),
            login: Some(login),
            new_phone: None,
        };
        Ok(Entered {
            entry,
            state,
            knows_others,
        })
    }
}
