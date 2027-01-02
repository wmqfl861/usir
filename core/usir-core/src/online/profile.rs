// SPDX-License-Identifier: AGPL-3.0-only

//! The profile of the account: its name and its picture, which everybody sees
//! who knows its ID. The server has it, and this phone remembers it for when
//! that does not answer. As long as the phone is logged in, nobody else
//! changes it, so the phone asks for it once each time that the app opens.
//!
//! A new name shows on this phone at once. The server gets it as soon as it is
//! there, also when the app was closed in between. So does a new picture, once
//! its file is on the server: the user waits for that.
//!
//! The server deletes such a file after a day unless it hears that the account
//! shows it. From then on it keeps it until the app gives it up, and nothing
//! there says which ones it keeps. So the archive has a record of each, which
//! goes along to the next phone.

use std::collections::{BTreeMap, BTreeSet};
use std::future::ready;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::{BoxStream, once};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::select;
use tokio::sync::{Mutex, Notify, watch};
use usir_media::Avatar;
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::media::MediaUse;
use usir_types::{Archive, Clock, DeviceId, ErrorKind, MediaUri, Result, UserId, UsirError};

use super::Online;
use super::pace::Rounds;
use super::present::{Kept, Present, changes_only, values};
use super::set_up::Contact;
use crate::account::{Account, Login};

/// Where it is in the archive.
const MODULE: &str = "profile";
const KEY: &str = "own";

/// What the key of the record of a file begins with. The name of its claim
/// follows.
const PICTURE: &str = "picture/";

/// The longest name, in characters.
const MAX_NAME: usize = 64;

/// How long the server has for it all.
const LIMIT: Duration = Duration::from_secs(10);

/// How long to wait when it could not do it, although it was there.
const PAUSE: Duration = Duration::from_secs(60);

/// Not before something changes.
const NEVER: Duration = Duration::MAX;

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
    /// The same about the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pictured_by: Option<DeviceId>,
}

/// The file of a picture of the account, for which its server keeps space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    uri: MediaUri,
    /// The server has heard that the account shows it.
    #[serde(default)]
    confirmed: bool,
}

/// These files by the names of their claims.
type Files = BTreeMap<String, File>;

impl Look {
    /// Whether the server may not have all of it.
    fn is_to_be_told(&self) -> bool {
        self.named_by.is_some() || self.pictured_by.is_some()
    }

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

    /// Gives the account the picture in the file at `path`, or takes it away
    /// with `None`. The communities where it has another one keep that. This
    /// uploads the picture ([`usir_media::Media::upload_avatar`]) and fails
    /// when that does. From then on it is as with a name ([`Self::set_name`]).
    /// Only when the server is not there for a day after the upload, it has no
    /// file any more to show: then the picture from before comes back as well.
    pub async fn set_avatar(&self, path: Option<&Path>) -> Result<()> {
        self.with(|modules| async move {
            if modules.suspended {
                return Err(UsirError::suspended());
            }
            let avatar = match path {
                Some(path) => Some(modules.media.upload_avatar(path, &MediaUse::Profile).await?),
                None => None,
            };
            modules.profile.set_avatar(avatar).await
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

async fn files(archive: &SqlArchive) -> Files {
    let kept = archive.records(MODULE, PICTURE).await.unwrap_or_default();
    let files = kept.into_iter().filter_map(|(key, value)| {
        let claim = key.strip_prefix(PICTURE)?.to_owned();
        Some((claim, serde_json::from_slice(&value).ok()?))
    });
    files.collect()
}

/// Knows the profile of the account while that is logged in.
pub(super) struct ProfileKeeper {
    user_id: UserId,
    login: Login,
    archive: Arc<SqlArchive>,
    clock: Arc<dyn Clock>,
    /// As it is in the archive.
    look: watch::Sender<Look>,
    /// These as well. Held while either of them changes.
    files: Mutex<Files>,
    /// The user has given the account another name or picture.
    changed: Notify,
}

impl ProfileKeeper {
    pub(super) async fn new(user_id: UserId, login: Login, archive: Arc<SqlArchive>, clock: Arc<dyn Clock>) -> Self {
        let mut look = last_known(&archive).await;
        // What the user gave it before this login does not count any more: the
        // account may have been on another phone since, with another name.
        for by in [&mut look.named_by, &mut look.pictured_by] {
            by.take_if(|device| *device != login.device_id);
        }
        let files = files(&archive).await;
        Self {
            user_id,
            login,
            archive,
            clock,
            look: watch::Sender::new(look),
            files: Mutex::new(files),
            changed: Notify::new(),
        }
    }

    /// Settles with the server: at once when the user has given the account
    /// another name or picture, else when the server turns out to be `there`,
    /// until that has worked once.
    pub(super) async fn keep_up(
        self: Arc<Self>,
        mut there: watch::Receiver<Contact>,
        rounds: Rounds,
        account: Account,
    ) {
        let mut due = rounds.profile.lock().await;
        // Whoever saw to it before this may not have heard of that any more.
        if self.look.borrow().is_to_be_told() {
            *due = Duration::ZERO;
        }
        loop {
            let is_there = select! {
                still_open = there.changed() => match still_open {
                    Ok(()) => true,
                    Err(_) => return,
                },
                () = self.changed.notified() => {
                    *due = Duration::ZERO;
                    false
                }
            };
            if self.clock.uptime() < *due {
                continue;
            }
            let settled = timeout(&*self.clock, LIMIT, self.settle(&account)).await;
            if let Ok(Err(e)) = &settled {
                account.refused(&self.login.device_id, e).await;
            }
            *due = match settled {
                Ok(Ok(())) => NEVER,
                _ if is_there => self.clock.uptime().saturating_add(PAUSE),
                _ => Duration::ZERO,
            };
        }
    }

    /// Tells the server what the user has given the account, and then takes
    /// over what it shows to others. `account` hears why it refuses.
    async fn settle(&self, account: &Account) -> Result<()> {
        let refusal = self.tell().await?;
        let settled = match self.take_over().await {
            Ok(shown) => self.settle_files(shown.as_deref()).await,
            Err(e) => Err(e),
        };
        // Last: when the account turns out to be suspended, everything that
        // works for it is made anew, and this with it.
        if let Some(refusal) = refusal {
            account.refused(&self.login.device_id, &refusal).await;
        }
        settled
    }

    /// Tells the server the name and the picture that the user has given the
    /// account. When it refuses one of them this says why, and
    /// [`Self::take_over`] brings back the one that it has.
    async fn tell(&self) -> Result<Option<UsirError>> {
        let refused = |answer: Result<()>| match answer {
            Ok(()) => Ok(None),
            Err(e) if matches!(e.kind, ErrorKind::Forbidden | ErrorKind::InvalidInput) => Ok(Some(e)),
            Err(e) => Err(e),
        };
        let matrix = &self.login.device.matrix;
        let look = self.look.borrow().clone();
        let mut refusal = None;
        if look.named_by.is_some() {
            refusal = refused(matrix.set_global_name(look.name.as_deref()).await)?;
            self.change(|now, _| {
                // Unless the user has given it yet another one since.
                if now.name == look.name {
                    now.named_by = None;
                }
            })
            .await?;
        }
        if look.pictured_by.is_some() {
            let uri = look.avatar.as_deref().and_then(MediaUri::parse);
            let shown = matrix.set_global_avatar(uri.as_ref()).await;
            refusal = refused(shown)?.or(refusal);
            self.change(|now, _| {
                if now.avatar == look.avatar {
                    now.pictured_by = None;
                }
            })
            .await?;
        }
        Ok(refusal)
    }

    /// Takes over what the server shows to others, and says which picture
    /// that is.
    async fn take_over(&self) -> Result<Option<String>> {
        let shown = self.ask().await?;
        let picture = shown.avatar.clone();
        self.change(|now, _| {
            if now.named_by.is_none() {
                now.name = shown.name;
            }
            if now.pictured_by.is_none() {
                now.avatar = shown.avatar;
            }
        })
        .await?;
        Ok(picture)
    }

    /// Has the server keep the file that others see, `shown`, and delete
    /// those that nobody gets to see any more.
    async fn settle_files(&self, shown: Option<&str>) -> Result<()> {
        let server = &self.login.server;
        let files = self.files.lock().await.clone();
        let is_shown = |file: &File| shown == Some(file.uri.as_str());
        // First, so that the one from before is still there if it is too late
        // for this one.
        if let Some((claim, _)) = files.iter().find(|(_, file)| is_shown(file) && !file.confirmed) {
            match server.confirm_media(claim, None).await {
                Err(e) if e.is_file_gone() => return self.bring_back(claim, shown).await,
                answer => answer?,
            }
            self.change(|_, files| {
                if let Some(file) = files.get_mut(claim) {
                    file.confirmed = true;
                }
            })
            .await?;
        }
        for (claim, file) in &files {
            // The user may have chosen it since.
            let is_next = self.look.borrow().avatar.as_deref() == Some(file.uri.as_str());
            if is_shown(file) || is_next {
                continue;
            }
            match server.release_media(claim).await {
                Err(e) if !e.is_file_gone() => return Err(e),
                _ => {}
            }
            self.change(|_, files| {
                files.remove(claim);
            })
            .await?;
        }
        Ok(())
    }

    /// The file of the picture that the account shows, `shown`, is gone: the
    /// server has waited a day to hear of it. So the account shows the one
    /// from before, if there is one.
    async fn bring_back(&self, claim: &str, shown: Option<&str>) -> Result<()> {
        self.change(|look, files| {
            files.remove(claim);
            // Unless the user has given it yet another one since.
            if look.avatar.as_deref() == shown {
                let before = files.values_mut().find(|file| file.confirmed);
                look.avatar = before.map(|file| {
                    // The server is asked once more: this phone may know of it
                    // from an old backup.
                    file.confirmed = false;
                    file.uri.as_str().to_owned()
                });
                look.pictured_by = Some(self.login.device_id.clone());
            }
        })
        .await?;
        self.changed.notify_one();
        Ok(())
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
            ..Look::default()
        })
    }

    async fn set_name(&self, name: Option<String>) -> Result<()> {
        self.change(|look, _| {
            look.name = name;
            look.named_by = Some(self.login.device_id.clone());
        })
        .await?;
        self.changed.notify_one();
        Ok(())
    }

    pub(super) async fn set_avatar(&self, avatar: Option<Avatar>) -> Result<()> {
        self.change(|look, files| {
            look.avatar = avatar.as_ref().map(|avatar| avatar.uri.as_str().to_owned());
            look.pictured_by = Some(self.login.device_id.clone());
            files.extend(avatar.map(|Avatar { uri, claim_id }| {
                let confirmed = false;
                (claim_id, File { uri, confirmed })
            }));
        })
        .await?;
        self.changed.notify_one();
        Ok(())
    }

    /// Does `change` to what this phone remembers: all of it, or nothing.
    async fn change(&self, change: impl FnOnce(&mut Look, &mut Files)) -> Result<()> {
        let mut files = self.files.lock().await;
        let (mut look, mut others) = (self.look.borrow().clone(), files.clone());
        change(&mut look, &mut others);
        let is_new = *self.look.borrow() != look;
        let mut mutations = Vec::new();
        if is_new {
            mutations.push(record(KEY.to_owned(), Some(&look))?);
        }
        for claim in files.keys().chain(others.keys()).collect::<BTreeSet<_>>() {
            let file = others.get(claim);
            if files.get(claim) != file {
                mutations.push(record(format!("{PICTURE}{claim}"), file)?);
            }
        }
        if mutations.is_empty() {
            return Ok(());
        }
        self.archive.commit(mutations).await?;
        *files = others;
        if is_new {
            self.look.send_replace(look);
        }
        Ok(())
    }
}

/// Keeps `value` under `key`, or nothing any more.
fn record(key: String, value: Option<&impl Serialize>) -> Result<Mutation> {
    let value = value.map(serde_json::to_vec).transpose();
    Ok(Mutation::SetRecord {
        module: MODULE.to_owned(),
        key,
        value: value.map_err(|_| UsirError::internal("a profile is always JSON"))?,
    })
}
