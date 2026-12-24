// SPDX-License-Identifier: AGPL-3.0-only

//! What the app knows of its newer versions, and where it asks.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::{Client, StatusCode, Url, redirect};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use usir_security::b64;
use usir_security::signing::PublicKey;
use usir_types::constants::{ANDROID_RELEASE_KEY, WEBSITE_DOMAIN};
use usir_types::{Clock, ErrorKind, Result, Timestamp, UsirError};

use crate::download::{self, Package};
use crate::list::{self, Release};
use crate::{Installed, Update, codes};

/// How long an answer counts: the app looks once a day.
const LOOK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// How long the app waits after it has looked in vain.
const LOOK_AGAIN: Duration = Duration::from_secs(60 * 60);

/// How long connecting to the website may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the website may say nothing.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How often the website may send a request somewhere else.
const MAX_REDIRECTS: usize = 5;

/// Where the app gets its updates.
struct Site {
    list: Url,
    /// The release key that the app came with.
    key: PublicKey,
    /// Packages come over `https`. Tests have no certificates.
    scheme: &'static str,
}

/// What the website said last.
struct Known {
    /// The release key that counts: the one of the app, or a later one.
    key: PublicKey,
    /// The list, as it was signed, and the version in it.
    list: Option<(String, Release)>,
    /// When the website last had a list for the app.
    looked_at: Option<Timestamp>,
    /// When the app last asked in vain, since it runs.
    failed_at: Option<Timestamp>,
}

/// [`Known`] in a file.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// The key of the app that has written this. Once an app with another one
    /// is there, `key` does not count any more.
    built_in: String,
    key: String,
    list: Option<String>,
    looked_at: Option<i64>,
}

/// Looks for updates and brings them. One for the whole app.
pub struct Updates {
    site: Site,
    installed: Installed,
    clock: Arc<dyn Clock>,
    http: Client,
    /// Where [`Kept`] is.
    kept: PathBuf,
    /// Where packages are until they are installed.
    packages: PathBuf,
    known: Mutex<Known>,
    newer: watch::Sender<Option<Update>>,
    /// One question at a time.
    looking: tokio::sync::Mutex<()>,
    /// One download at a time: whoever writes a package has this.
    writing: Arc<tokio::sync::Mutex<()>>,
}

impl Updates {
    /// `data_dir` keeps what the website said last, and `cache_dir`, which
    /// the system may clear, a package until it is installed. What an update
    /// has left there goes away.
    ///
    /// `usir_core::install_tls_provider` comes first.
    pub fn open(data_dir: &Path, cache_dir: &Path, installed: Installed, clock: Arc<dyn Clock>) -> Result<Self> {
        let list = format!("https://{WEBSITE_DOMAIN}/android/release.json");
        let site = Site {
            list: Url::parse(&list).map_err(|_| UsirError::internal("updates: no address"))?,
            key: b64::decode_array(ANDROID_RELEASE_KEY).ok_or_else(|| UsirError::internal("updates: no key"))?,
            scheme: "https",
        };
        Self::at(site, data_dir, cache_dir, installed, clock)
    }

    fn at(site: Site, data_dir: &Path, cache_dir: &Path, installed: Installed, clock: Arc<dyn Clock>) -> Result<Self> {
        let http = Client::builder()
            .https_only(site.scheme == "https")
            .redirect(redirect::Policy::limited(MAX_REDIRECTS))
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            // The SDK turns it on for every client in the app. A download that
            // goes on counts the bytes of the package itself.
            .no_gzip()
            .build()
            .map_err(|_| UsirError::internal("updates: no client"))?;
        let kept = data_dir.join("updates.json");
        let known = read_kept(&kept, &site.key);
        let newer = known.list.as_ref().and_then(|(_, release)| offer(release, installed));
        let updates = Self {
            site,
            installed,
            clock,
            http,
            kept,
            packages: cache_dir.join("updates"),
            known: Mutex::new(known),
            newer: watch::Sender::new(newer),
            looking: tokio::sync::Mutex::default(),
            writing: Arc::default(),
        };
        updates.clear_away();
        Ok(updates)
    }

    /// The newer version that the app knows of: now, and whenever that
    /// changes.
    pub fn newer(&self) -> watch::Receiver<Option<Update>> {
        self.newer.subscribe()
    }

    /// Asks the website, because the user wants to know.
    pub async fn look(&self) -> Result<()> {
        let _only = self.looking.lock().await;
        self.ask().await
    }

    /// Asks the website if it is time to: a day after the last answer, an
    /// hour after a question that got none. The app calls this whenever it
    /// comes to the front.
    pub async fn look_if_due(&self) -> Result<()> {
        let _only = self.looking.lock().await;
        if !self.is_due() {
            return Ok(());
        }
        self.ask().await
    }

    fn is_due(&self) -> bool {
        let known = self.known();
        let now = self.clock.now();
        // A clock that was set back must not keep the app from looking.
        let is_over = |since: Option<Timestamp>, pause: Duration| {
            since.is_none_or(|since| now < since || now.saturating_duration_since(since) >= pause)
        };
        is_over(known.looked_at, LOOK_EVERY) && is_over(known.failed_at, LOOK_AGAIN)
    }

    async fn ask(&self) -> Result<()> {
        let answer = self.read_list().await;
        let now = self.clock.now();
        let list = match answer {
            Ok(list) => list,
            Err(error) => {
                self.known().failed_at = Some(now);
                return Err(error);
            }
        };
        let (kept, newer) = {
            let mut known = self.known();
            // The answer may be of a server that lags behind, or an old one
            // that somebody plays again: what is known already stays. Except
            // what is dated ahead, or one mistake would be the last word.
            let is_older = |(_, last): &(String, Release)| {
                list.release.published_at < last.published_at && last.published_at <= now
            };
            if !known.list.as_ref().is_some_and(is_older) {
                known.key = list.key;
                known.list = Some((list.text, list.release));
            }
            known.looked_at = Some(now);
            known.failed_at = None;
            let newer = known
                .list
                .as_ref()
                .and_then(|(_, release)| offer(release, self.installed));
            (known.keep(&self.site.key), newer)
        };
        self.newer.send_if_modified(|before| {
            let is_new = *before != newer;
            *before = newer;
            is_new
        });
        let path = self.kept.clone();
        blocking("keep the list", move || replace(&path, &kept)).await
    }

    /// The list on the website, if the project has signed it.
    async fn read_list(&self) -> Result<Answer> {
        let step = "ask for the versions";
        let mut response = self
            .http
            .get(self.site.list.clone())
            .send()
            .await
            .map_err(|e| lost(step, &e))?;
        if response.status() != StatusCode::OK {
            return Err(refused_by_site(step, response.status()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| lost(step, &e))? {
            body.extend_from_slice(&chunk);
            if body.len() > list::MAX_BYTES {
                break;
            }
        }
        let not_ours =
            |why: &str| UsirError::new(ErrorKind::Unavailable, codes::LIST_REFUSED, format!("{step}: {why}"));
        let text = String::from_utf8(body).map_err(|_| not_ours("no text"))?;
        let trusted = self.known().key;
        let (key, release) = list::read(&text, &trusted).map_err(|refused| not_ours(refused.code()))?;
        Ok(Answer { key, text, release })
    }

    /// Brings the package of the newer version. `progress` hears how much of
    /// it is there. What has come stays when the connection is lost for good
    /// or the caller gives up, and the next call goes on from there; once all
    /// of it is there, another call does nothing.
    pub async fn download(&self, progress: impl Fn(u64)) -> Result<()> {
        let package = self.package_to_get()?;
        let only = self.writing.clone().lock_owned().await;
        download::bring(&self.http, &*self.clock, &package, only, progress).await
    }

    /// The package of the newer version, for the system to install. Its bytes
    /// are checked once more: some time may have passed.
    pub async fn package(&self) -> Result<PathBuf> {
        let package = self.package_to_get()?;
        let only = self.writing.clone().lock_owned().await;
        match package.is_there(only).await? {
            (true, _) => Ok(package.whole),
            (false, _) => Err(UsirError::not_found("updates: the package has not come yet")),
        }
    }

    fn package_to_get(&self) -> Result<Package> {
        let known = self.known();
        let release = known.list.as_ref().map(|(_, release)| release);
        let newer = release.filter(|release| offer(release, self.installed).is_some_and(|new| new.needs_sdk.is_none()));
        let release = newer.ok_or_else(|| UsirError::not_found("updates: there is no newer version"))?;
        let mut url = release.url.clone();
        // Between the two, `Url` always lets the scheme change.
        let _ = url.set_scheme(self.site.scheme);
        Ok(Package::new(url, release.size, release.sha256, &self.packages))
    }

    /// Deletes the packages that nobody installs any more.
    fn clear_away(&self) {
        let wanted = self.package_to_get().ok();
        for file in fs::read_dir(&self.packages).into_iter().flatten().flatten() {
            let path = file.path();
            if !wanted
                .as_ref()
                .is_some_and(|package| [&package.part, &package.whole].contains(&&path))
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A list by the project.
struct Answer {
    key: PublicKey,
    text: String,
    release: Release,
}

/// What `release` is to the app that is there; `None` when it is not newer:
/// an old list cannot take anybody back.
fn offer(release: &Release, installed: Installed) -> Option<Update> {
    (release.version_code > installed.version_code).then(|| Update {
        version_name: release.version_name.clone(),
        notes: release.notes.clone(),
        size: release.size,
        published_at: release.published_at,
        mandatory: installed.version_code < release.min_version_code,
        needs_sdk: release.min_sdk.filter(|needed| *needed > installed.sdk),
    })
}

impl Known {
    fn keep(&self, built_in: &PublicKey) -> Vec<u8> {
        let kept = Kept {
            built_in: b64::encode(built_in),
            key: b64::encode(&self.key),
            list: self.list.as_ref().map(|(text, _)| text.clone()),
            looked_at: self.looked_at.map(Timestamp::as_millis),
        };
        serde_json::to_vec(&kept).unwrap_or_default()
    }
}

/// What the file at `path` still says to an app that came with the key
/// `built_in`. The app can always do without: it asks again.
fn read_kept(path: &Path, built_in: &PublicKey) -> Known {
    let nothing = Known {
        key: *built_in,
        list: None,
        looked_at: None,
        failed_at: None,
    };
    let kept: Option<Kept> = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let Some(kept) = kept.filter(|kept| kept.built_in == b64::encode(built_in)) else {
        return nothing;
    };
    let Some(key) = b64::decode_array(&kept.key) else {
        return nothing;
    };
    let list = kept.list.and_then(|text| {
        let (_, release) = list::read(&text, &key).ok()?;
        Some((text, release))
    });
    Known {
        key,
        looked_at: kept.looked_at.filter(|_| list.is_some()).map(Timestamp::from_millis),
        list,
        failed_at: None,
    }
}

/// Puts `bytes` in the place of the file at `path`, whole or not at all.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&new, path)
}

/// Runs `work`, which waits for the disk, where that holds nothing up. `step`
/// is for the message of an error.
pub(crate) async fn blocking<T: Send + 'static>(
    step: &'static str,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    match done.map_err(|_| UsirError::internal(format!("{step}: stopped")))? {
        Ok(done) => Ok(done),
        // As the archive says it, which the app has a text for.
        Err(e) if e.kind() == io::ErrorKind::StorageFull => {
            let code = usir_types::archive::codes::STORAGE_FULL;
            Err(UsirError::new(
                ErrorKind::Conflict,
                code,
                format!("{step}: no space left"),
            ))
        }
        // The path stays out.
        Err(e) => Err(UsirError::internal(format!("{step}: {}", e.kind()))),
    }
}

/// The error of a request without an answer, or with half of one. The text of
/// `error` has the address in it, so only what kind of error it was goes on.
pub(crate) fn lost(step: &str, error: &reqwest::Error) -> UsirError {
    let what = match (error.is_timeout(), error.is_connect(), error.is_redirect()) {
        (true, _, _) => "no answer in time",
        (_, true, _) => "no connection",
        (_, _, true) => "sent around",
        _ => "the connection was lost",
    };
    UsirError::network(format!("{step}: {what}"))
}

/// The error of an answer that has nothing for the app.
pub(crate) fn refused_by_site(step: &str, status: StatusCode) -> UsirError {
    let message = format!("{step}: HTTP {}", status.as_u16());
    // Whatever it is, it is up to the website, and may be over later.
    UsirError::new(ErrorKind::Unavailable, usir_types::error::codes::M_UNKNOWN, message)
}

#[cfg(test)]
mod tests;
