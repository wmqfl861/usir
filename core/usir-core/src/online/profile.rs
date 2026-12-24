// SPDX-License-Identifier: AGPL-3.0-only

//! The profile of the account: its name and its picture, which everybody sees
//! who knows its ID. The server has it, and this phone remembers it for when
//! that does not answer. As long as the phone is logged in, nobody else
//! changes it, so the phone asks for it once each time that the app opens.
//!
//! A new name shows on this phone at once. The server gets it as soon as it is
//! there, also when the app was closed in between.

use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::{BoxStream, once};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::select;
use tokio::sync::{Mutex, Notify, watch};
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::{Archive, Clock, DeviceId, ErrorKind, Result, UserId, UsirError};

use super::Online;
use super::present::{Kept, Present, changes_only, values};
use super::set_up::Contact;
use crate::account::{Account, Login};

/// Where it is in the archive.
const MODULE: &str = "profile";
const KEY: &str = "own";

/// The longest name, in characters.
const MAX_NAME: usize = 64;

/// How long the server has for it all.
const LIMIT: Duration = Duration::from_secs(10);

/// How long to wait when it could not do it, although it was there.
const PAUSE: Duration = Duration::from_secs(60);

/// The profile of the account on this phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnProfile {
    /// The account.
    pub user_id: UserId,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// Its picture, an `mxc://` URI.
    pub avatar: Option<String>,
}

/// The same as this phone remembers it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Look {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    avatar: Option<String>,
    /// The device on which the user has given the account this name, as long
    /// as the server may not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    named_by: Option<DeviceId>,
}

impl Look {
    fn of(self, user_id: UserId) -> OwnProfile {
        let Self { name, avatar, .. } = self;
        OwnProfile { user_id, name, avatar }
    }
}

impl Online {
    /// The profile of the account: what this phone last heard of it first,
    /// then every change; `None` without an account.
    pub fn own_profile(&self) -> BoxStream<'static, Option<OwnProfile>> {
        changes_only(self.follow(|present| match present {
            Present::Nothing => once(ready(None)).boxed(),
            Present::Kept(Kept { user_id, archive }) => {
                let last = async move { Some(last_known(&archive).await.of(user_id)) };
                once(last).boxed()
            }
            Present::AtWork(modules) => {
                let user_id = modules.user_id;
                let looks = values(modules.profile.look.subscribe());
                looks.map(move |look| Some(look.of(user_id.clone()))).boxed()
            }
        }))
    }

    /// Gives the account another name, or takes it away with `None`. The
    /// communities where it has a nickname keep that one. This phone shows it
    /// at once, and the server gets it as soon as it can; should it refuse,
    /// the name that it shows to others comes back. Fails with
    /// `USIR_CLIENT_INVALID_INPUT` when `name` is empty or longer than 64
    /// characters, both without the white space around it, with
    /// `M_USER_SUSPENDED` while the account is suspended, and as
    /// [`Self::with`] does.
    pub async fn set_name(&self, name: Option<&str>) -> Result<()> {
        let name = name.map(checked).transpose()?.map(ToOwned::to_owned);
        self.with(|modules| async move {
            if modules.suspended {
                return Err(UsirError::suspended());
            }
            modules.profile.set_name(name).await
        })
        .await
    }
}

fn checked(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(UsirError::invalid_input(format!(
            "a name has 1 to {MAX_NAME} characters"
        )));
    }
    Ok(name)
}

async fn last_known(archive: &SqlArchive) -> Look {
    let kept = archive.record(MODULE, KEY).await.ok().flatten();
    // Another version of the app may have written it.
    let look = kept.and_then(|kept| serde_json::from_slice(&kept).ok());
    look.unwrap_or_default()
}

/// Knows the profile of the account while that is logged in.
pub(super) struct ProfileKeeper {
    user_id: UserId,
    login: Login,
    archive: Arc<SqlArchive>,
    clock: Arc<dyn Clock>,
    /// As it is in the archive.
    look: watch::Sender<Look>,
    /// Held while that changes.
    changing: Mutex<()>,
    /// The user has given the account another name.
    named: Notify,
}

impl ProfileKeeper {
    pub(super) async fn new(user_id: UserId, login: Login, archive: Arc<SqlArchive>, clock: Arc<dyn Clock>) -> Self {
        let mut look = last_known(&archive).await;
        // One that the user gave it before this login does not count any more:
        // the account may have been on another phone since, with another name.
        look.named_by.take_if(|device| *device != login.device_id);
        Self {
            user_id,
            login,
            archive,
            clock,
            look: watch::Sender::new(look),
            changing: Mutex::default(),
            named: Notify::new(),
        }
    }

    /// Settles with the server: at once when the user has given the account
    /// another name, else when the server turns out to be `there`, until that
    /// has worked once.
    pub(super) async fn keep_up(self: Arc<Self>, mut there: watch::Receiver<Contact>, account: Account) {
        let mut due = Some(self.clock.now());
        loop {
            let is_there = select! {
                still_open = there.changed() => match still_open {
                    Ok(()) => true,
                    Err(_) => return,
                },
                () = self.named.notified() => {
                    due = Some(self.clock.now());
                    false
                }
            };
            if due.is_none_or(|due| self.clock.now() < due) {
                continue;
            }
            let settled = timeout(&*self.clock, LIMIT, self.settle(&account)).await;
            if let Ok(Err(e)) = &settled {
                account.refused(&self.login.device_id, e).await;
            }
            due = match settled {
                Ok(Ok(())) => None,
                _ if is_there => Some(self.clock.now().saturating_add(PAUSE)),
                _ => Some(self.clock.now()),
            };
        }
    }

    /// Tells the server the name that the user has given the account, and then
    /// takes over what it shows to others. `account` hears why it refuses.
    async fn settle(&self, account: &Account) -> Result<()> {
        let look = self.look.borrow().clone();
        let mut refusal = None;
        if look.named_by.is_some() {
            let named = self.login.device.matrix.set_global_name(look.name.as_deref()).await;
            if let Err(e) = named {
                if !matches!(e.kind, ErrorKind::Forbidden | ErrorKind::InvalidInput) {
                    return Err(e);
                }
                // The name that it has comes back below.
                refusal = Some(e);
            }
            self.change(|now| {
                // Unless the user has given it yet another one since.
                if now.name == look.name {
                    now.named_by = None;
                }
            })
            .await?;
        }
        let taken_over = self.take_over().await;
        // Last: when the account turns out to be suspended, everything that
        // works for it is made anew, and this with it.
        if let Some(refusal) = refusal {
            account.refused(&self.login.device_id, &refusal).await;
        }
        taken_over
    }

    /// Takes over what the server shows to others.
    async fn take_over(&self) -> Result<()> {
        let shown = self.ask().await?;
        self.change(|now| {
            now.avatar = shown.avatar;
            if now.named_by.is_none() {
                now.name = shown.name;
            }
        })
        .await
    }

    async fn ask(&self) -> Result<Look> {
        let matrix = &self.login.device.matrix;
        let ask = async |field| {
            let value = matrix.profile_field(&self.user_id, field).await?;
            Ok::<_, UsirError>(value.as_ref().and_then(Value::as_str).map(ToOwned::to_owned))
        };
        let (name, avatar) = futures::try_join!(ask("displayname"), ask("avatar_url"))?;
        Ok(Look {
            name: name.filter(|name| !name.trim().is_empty()),
            avatar: avatar.filter(|avatar| avatar.starts_with("mxc://")),
            named_by: None,
        })
    }

    async fn set_name(&self, name: Option<String>) -> Result<()> {
        self.change(|look| {
            look.name = name;
            look.named_by = Some(self.login.device_id.clone());
        })
        .await?;
        self.named.notify_one();
        Ok(())
    }

    async fn change(&self, change: impl FnOnce(&mut Look)) -> Result<()> {
        let _held = self.changing.lock().await;
        let mut look = self.look.borrow().clone();
        change(&mut look);
        if *self.look.borrow() == look {
            return Ok(());
        }
        let value = serde_json::to_vec(&look).map_err(|_| UsirError::internal("a profile is always JSON"))?;
        let kept = Mutation::SetRecord {
            module: MODULE.to_owned(),
            key: KEY.to_owned(),
            value: Some(value),
        };
        self.archive.commit(vec![kept]).await?;
        self.look.send_replace(look);
        Ok(())
    }
}
