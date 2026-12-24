// SPDX-License-Identifier: AGPL-3.0-only

//! Brings a package: over many connections if it has to be, as phones lose
//! theirs all the time. Nothing of it counts before the last byte is there
//! and the whole is what the list says.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek as _, Write as _};
use std::mem;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Client, Response, StatusCode, Url};
use sha2::{Digest as _, Sha256};
use tokio::sync::OwnedMutexGuard;
use usir_types::{Clock, ErrorKind, Result, UsirError};

use crate::codes;
use crate::website::{blocking, lost, refused_by_site};

const STEP: &str = "download the update";

/// How long to wait before the next connection, after so many in a row that
/// have come no further. After one more somebody has to ask again.
const PAUSES: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// How much is written at once.
const PIECE: usize = 512 * 1024;

/// How much space stays free: the archive needs some for the messages that
/// come meanwhile, and the system for its own copy of the package.
const LEFT_FREE: u64 = 200 * 1024 * 1024;

/// Whoever has this deals with the files of packages, and nobody else does. A
/// write goes on when nobody waits for it any more, so it keeps this too.
pub(crate) type Only = OwnedMutexGuard<()>;

/// The package of a version, and where it is while it comes and after.
#[derive(Clone)]
pub(crate) struct Package {
    url: Url,
    size: u64,
    sha256: [u8; 32],
    /// What has come so far.
    pub(crate) part: PathBuf,
    /// The package. A file of this name was checked when it got it.
    pub(crate) whole: PathBuf,
}

impl Package {
    pub(crate) fn new(url: Url, size: u64, sha256: [u8; 32], dir: &Path) -> Self {
        // Another package has another name, also one of the same version.
        let name: String = sha256.iter().map(|byte| format!("{byte:02x}")).collect();
        Self {
            url,
            size,
            sha256,
            part: dir.join(format!("{name}.part")),
            whole: dir.join(format!("{name}.apk")),
        }
    }

    /// Whether all of it is there and as it should be. What is not goes away.
    pub(crate) async fn is_there(&self, only: Only) -> Result<(bool, Only)> {
        let package = self.clone();
        blocking(STEP, move || {
            let mut hash = Sha256::new();
            let size = match File::open(&package.whole) {
                Ok(file) => read_into(&mut hash, file)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((false, only)),
                Err(e) => return Err(e),
            };
            let is_it = size == package.size && hash.finalize()[..] == package.sha256;
            if !is_it {
                fs::remove_file(&package.whole)?;
            }
            Ok((is_it, only))
        })
        .await
    }
}

/// What has come so far.
struct Part {
    package: Package,
    file: File,
    hash: Sha256,
    len: u64,
    _only: Only,
}

impl Part {
    /// Goes on with what is there, or starts.
    fn open(package: Package, only: Only) -> io::Result<Self> {
        if let Some(dir) = package.part.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut options = OpenOptions::new();
        let mut file = options
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&package.part)?;
        let mut hash = Sha256::new();
        let len = read_into(&mut hash, &mut file)?;
        let mut part = Self {
            package,
            file,
            hash,
            len,
            _only: only,
        };
        if part.len > part.package.size {
            part.start_over()?;
        }
        let to_come = part.package.size - part.len;
        if to_come > 0 && space(&part.package.part)? < to_come.saturating_add(LEFT_FREE) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(part)
    }

    fn start_over(&mut self) -> io::Result<()> {
        self.file.set_len(0)?;
        self.file.rewind()?;
        self.hash = Sha256::new();
        self.len = 0;
        Ok(())
    }

    fn add(&mut self, piece: &[u8]) -> io::Result<()> {
        if let Err(e) = self.file.write_all(piece) {
            // It must not keep the last of the space from everybody else.
            let _ = fs::remove_file(&self.package.part);
            return Err(e);
        }
        self.hash.update(piece);
        self.len += piece.len() as u64;
        Ok(())
    }

    /// Whether the package is there now. If this is not it, nothing is.
    fn finish(self) -> io::Result<bool> {
        let is_it = self.len == self.package.size && self.hash.finalize()[..] == self.package.sha256;
        if is_it {
            self.file.sync_all()?;
            fs::rename(&self.package.part, &self.package.whole)?;
        } else {
            fs::remove_file(&self.package.part)?;
        }
        Ok(is_it)
    }

    /// This is not the package, and nobody needs it.
    fn refuse(self, why: &str) -> UsirError {
        let _ = fs::remove_file(&self.package.part);
        not_the_package(why)
    }

    /// Runs `work` where it holds nothing up.
    async fn after(mut self, work: impl FnOnce(&mut Self) -> io::Result<()> + Send + 'static) -> Result<Self> {
        blocking(STEP, move || work(&mut self).map(|()| self)).await
    }
}

/// Brings `package`, unless it is there. `progress` hears how much of it is.
pub(crate) async fn bring(
    http: &Client,
    clock: &dyn Clock,
    package: &Package,
    only: Only,
    progress: impl Fn(u64),
) -> Result<()> {
    let (is_there, only) = package.is_there(only).await?;
    if is_there {
        progress(package.size);
        return Ok(());
    }
    let package = package.clone();
    let mut part = blocking(STEP, move || Part::open(package, only)).await?;
    progress(part.len);
    let mut furthest = part.len;
    let mut in_vain = 0;
    while part.len < part.package.size {
        let ended_by;
        (part, ended_by) = go_on(http, part, &progress).await?;
        let Some(error) = ended_by else { break };
        // Not what one connection has brought: some start from the beginning
        // each time.
        if part.len > furthest {
            furthest = part.len;
            in_vain = 0;
        }
        let pause = PAUSES.get(in_vain).ok_or(error)?;
        in_vain += 1;
        clock.sleep(*pause).await;
    }
    match blocking(STEP, move || part.finish()).await? {
        true => Ok(()),
        false => Err(not_the_package("another hash")),
    }
}

/// Brings as much as one connection does, and what ended it too early.
async fn go_on(http: &Client, mut part: Part, progress: &impl Fn(u64)) -> Result<(Part, Option<UsirError>)> {
    let mut request = http.get(part.package.url.clone());
    if part.len > 0 {
        request = request.header(RANGE, format!("bytes={}-", part.len));
    }
    let mut response = match request.send().await {
        Ok(response) => response,
        Err(error) => return Ok((part, Some(lost(STEP, &error)))),
    };
    match response.status() {
        StatusCode::PARTIAL_CONTENT if starts_at(&response) == Some(part.len) => {}
        // All of it, whatever was asked for.
        StatusCode::OK => part = part.after(Part::start_over).await?,
        // There is no more of it than what has come.
        StatusCode::RANGE_NOT_SATISFIABLE => return Err(part.refuse("too short")),
        // Another part. The next one who asks gets all of it.
        status @ StatusCode::PARTIAL_CONTENT => {
            part.after(Part::start_over).await?;
            return Err(refused_by_site(STEP, status));
        }
        status if status.is_server_error() => return Ok((part, Some(refused_by_site(STEP, status)))),
        status => return Err(refused_by_site(STEP, status)),
    }
    let mut piece = Vec::with_capacity(PIECE);
    let ended_by = loop {
        match response.chunk().await {
            Ok(Some(chunk)) => piece.extend_from_slice(&chunk),
            Ok(None) => break None,
            Err(error) => break Some(lost(STEP, &error)),
        }
        let come = part.len + piece.len() as u64;
        if come > part.package.size {
            return Err(part.refuse("too long"));
        }
        progress(come);
        if piece.len() >= PIECE {
            let piece = mem::take(&mut piece);
            part = part.after(move |part| part.add(&piece)).await?;
        }
    };
    part = part.after(move |part| part.add(&piece)).await?;
    let is_short = part.len < part.package.size;
    let too_early = || UsirError::network(format!("{STEP}: the connection was lost"));
    Ok((part, is_short.then(|| ended_by.unwrap_or_else(too_early))))
}

/// The first byte of an answer that has a part of the file.
fn starts_at(response: &Response) -> Option<u64> {
    let range = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
    range.strip_prefix("bytes ")?.split_once('-')?.0.parse().ok()
}

/// How much space there still is where `path` is, for an app.
fn space(path: &Path) -> io::Result<u64> {
    let disk = rustix::fs::statvfs(path)?;
    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

/// Reads all of `file` into `hash`, and how much that was.
fn read_into(hash: &mut Sha256, mut file: impl io::Read) -> io::Result<u64> {
    let mut piece = vec![0; PIECE];
    let mut len = 0;
    loop {
        let read = file.read(&mut piece)?;
        if read == 0 {
            return Ok(len);
        }
        hash.update(&piece[..read]);
        len += read as u64;
    }
}

fn not_the_package(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Unavailable, codes::PACKAGE_REFUSED, format!("{STEP}: {why}"))
}
