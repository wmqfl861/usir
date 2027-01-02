// SPDX-License-Identifier: AGPL-3.0-only

//! What is in the files of an archive. Each lies under its ID in a directory
//! of the archive's own, encrypted as [`crate::chunks`] says.
//!
//! One thread writes and deletes them, so that nobody who writes a file holds
//! up a commit or the other way round. The threads that read the database read
//! them as well.
//!
//! A file that belongs to nothing has no row yet: only this process knows its
//! key. When it ends, nobody can ever read what is in there, and it goes the
//! next time that the archive is opened ([`Contents::sweep`]).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use rusqlite::Connection;
use usir_types::archive::{FileReader, FileWriter, codes};
use usir_types::{ErrorKind, FileId, Result, Rng, UsirError};

use super::{Commits, file_error, files};
use crate::chunks::{CHUNK_BYTES, ChunkReader, ChunkWriter, FileKey, sealed_size};
use crate::connection::error;
use crate::worker::Handle;

/// The directory inside of the archive's.
const DIRECTORY: &str = "files";

/// How much a writer keeps back, to write more at once.
const WRITE_BYTES: usize = 4 * CHUNK_BYTES;

/// How much one of the archive's threads reads before it lets others go first.
const READ_BYTES: usize = 16 * CHUNK_BYTES;

/// How many files the thread deletes before it lets others go first.
const DELETED_AT_ONCE: usize = 64;

/// How much of the phone's storage a new file leaves free: the database has
/// to go on, and so do the other apps.
pub(super) const LEFT_FREE: u64 = 64 << 20;

/// The contents of the files of one archive. A clone is the same.
#[derive(Clone)]
pub(super) struct Contents {
    dir: Arc<Path>,
    /// Writes and deletes them.
    thread: Handle<()>,
    known: Arc<Mutex<Known>>,
}

#[derive(Default)]
struct Known {
    /// The files that belong to nothing.
    loose: HashMap<FileId, Loose>,
    /// The files that somebody writes, and whether they were deleted since.
    written: HashMap<FileId, Arc<AtomicBool>>,
}

/// What it takes to read a file.
#[derive(Clone)]
pub(super) struct Loose {
    pub(super) key: FileKey,
    /// `None` as long as some of its bytes are missing.
    pub(super) size: Option<u64>,
}

pub(super) fn no_file() -> UsirError {
    UsirError::not_found("no such file")
}

impl Contents {
    /// Those of the archive in `dir`. Without a `thread` that takes jobs they
    /// can only be read.
    pub(super) fn new(dir: &Path, thread: Handle<()>) -> Self {
        Self {
            dir: dir.join(DIRECTORY).into(),
            thread,
            known: Arc::default(),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn path(&self, id: &FileId) -> PathBuf {
        self.dir.join(id.as_str())
    }

    /// A file that belongs to nothing.
    pub(super) fn loose(&self, id: &FileId) -> Option<Loose> {
        self.known().loose.get(id).cloned()
    }

    /// How much of the phone's storage a file takes so far.
    pub(super) fn written_bytes(&self, id: &FileId) -> u64 {
        fs::metadata(self.path(id)).map_or(0, |file| file.len())
    }

    /// All bytes of a file are there; `false` when it is none that belongs to
    /// nothing.
    pub(super) fn complete(&self, id: &FileId, size: u64) -> bool {
        let mut known = self.known();
        let loose = known.loose.get_mut(id);
        loose.map(|loose| loose.size = Some(size)).is_some()
    }

    /// A commit is done that gave those that are `owned` a row, and after which
    /// nobody needs those that are `gone`.
    pub(super) fn moved(&self, owned: Vec<FileId>, gone: HashSet<FileId>) {
        let mut known = self.known();
        for id in owned.iter().chain(&gone) {
            known.loose.remove(id);
        }
        for deleted in gone.iter().filter_map(|id| known.written.get(id)) {
            deleted.store(true, Ordering::Relaxed);
        }
        drop(known);
        self.delete(gone.into_iter().map(|id| self.path(&id)).collect());
    }

    /// Deletes these one of these days, at the latest when the archive is
    /// closed. When the app ends before that, they go the next time.
    fn delete(&self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.delete_after(0, paths.into());
        }
    }

    /// Deletes all but the first `done` of these, after everything that the
    /// thread has to do already. `false` when it takes no more.
    fn delete_after(&self, mut done: usize, paths: Arc<[PathBuf]>) -> bool {
        let contents = self.clone();
        self.thread.begin(move |()| {
            loop {
                let next = paths.len().min(done + DELETED_AT_ONCE);
                for path in &paths[done..next] {
                    let _ = fs::remove_file(path);
                }
                done = next;
                // While the archive is being closed nobody else wants to go
                // first.
                if done == paths.len() || contents.delete_after(done, Arc::clone(&paths)) {
                    return Ok(());
                }
            }
        })
    }

    /// Deletes what an earlier run of the app left behind: files that belonged
    /// to nothing when it ended, and those that it did not come to delete.
    ///
    /// Before the first new file, which has no row either. And only when the
    /// archive can say of every one whether it needs it: where it is damaged,
    /// somebody can still save the files.
    pub(super) fn sweep(&self, readers: &Handle<Connection>) {
        let (contents, readers) = (self.clone(), readers.clone());
        self.thread.begin(move |()| {
            let entries = fs::read_dir(&contents.dir).into_iter().flatten().flatten();
            let names: HashSet<_> = entries
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect();
            if !names.is_empty() {
                readers.begin(move |conn| {
                    let names = files::without_row(conn, names).map_err(|e| error("look for files", &e))?;
                    contents.delete(names.into_iter().map(|name| contents.dir.join(name)).collect());
                    Ok(())
                });
            }
            Ok(())
        });
    }

    /// Lets nobody else write the file; fails while somebody does.
    fn turn(&self, id: &FileId) -> Result<Turn> {
        let deleted = Arc::<AtomicBool>::default();
        let mut known = self.known();
        if known.written.contains_key(id) {
            let text = "archive: somebody writes this file";
            return Err(UsirError::new(ErrorKind::Unavailable, codes::BUSY, text));
        }
        known.written.insert(id.clone(), Arc::clone(&deleted));
        Ok(Turn {
            id: id.clone(),
            deleted,
            known: Arc::clone(&self.known),
        })
    }

    /// Opens a file to be read by `readers`.
    pub(super) async fn open(&self, id: &FileId, readers: Handle<Connection>) -> Result<SqlFileReader> {
        let (id, path) = (id.clone(), self.path(id));
        // In this order: a file gets its row before it is no longer known here.
        let loose = self.loose(&id);
        let content = readers.run(move |conn| {
            let row = |conn: &Connection| files::secret(conn, &id).map_err(|e| error("find a file", &e));
            let found = match loose {
                Some(loose) => Some(loose),
                None => row(conn)?,
            };
            let Loose { key, size } = found.ok_or_else(no_file)?;
            ChunkReader::open(&path, &key, size).map_err(|e| match row(conn) {
                // It was deleted a moment ago.
                Ok(None) if e.kind() == io::ErrorKind::NotFound => no_file(),
                _ => read_error(&e),
            })
        });
        Ok(SqlFileReader {
            content: Arc::new(content.await?),
            readers,
        })
    }
}

/// Whoever has this writes the file.
struct Turn {
    id: FileId,
    deleted: Arc<AtomicBool>,
    known: Arc<Mutex<Known>>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.written.remove(&self.id);
    }
}

// -- writing ----------------------------------------------------------------------

/// Writes a file of a [`super::SqlArchive`].
pub(super) struct SqlFileWriter {
    id: FileId,
    /// `None` after a failure, and once the file is complete.
    open: Option<Open>,
    /// What comes next, less than [`WRITE_BYTES`].
    waiting: Vec<u8>,
    size: u64,
    is_complete: bool,
    deleted: Arc<AtomicBool>,
    commits: Commits,
}

struct Open {
    content: ChunkWriter,
    _turn: Turn,
}

impl SqlFileWriter {
    /// Begins a new file, for which there has to be room for `size` bytes.
    pub(super) async fn create(commits: Commits, rng: Arc<dyn Rng>, size: Option<u64>) -> Result<Self> {
        let contents = commits.contents.clone();
        let id = new_id(&*rng);
        let key = FileKey::generate(&*rng);
        let turn = contents.turn(&id)?;
        let path = contents.path(&id);
        let loose = Loose {
            key: key.clone(),
            size: None,
        };
        contents.known().loose.insert(id.clone(), loose);
        // From here on it goes again when this is dropped.
        let writer = Self::new(id, commits, &turn);
        writer
            .opened(contents, move |dir| {
                if free_space(dir).is_ok_and(|free| !fits(size, free)) {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                let content = ChunkWriter::create(&path, &key, rng)?;
                Ok(Open { content, _turn: turn })
            })
            .await
    }

    /// Goes on with a file that has an owner and is not complete.
    pub(super) async fn resume(
        id: &FileId,
        commits: Commits,
        readers: Handle<Connection>,
        rng: Arc<dyn Rng>,
    ) -> Result<Self> {
        let contents = commits.contents.clone();
        let path = contents.path(id);
        // After what an earlier writer handed over to be written. Only then is
        // it certain whether the file is complete.
        let turn = {
            let (id, contents) = (id.clone(), contents.clone());
            contents.thread.clone().run(move |()| contents.turn(&id)).await?
        };
        let found = {
            let id = id.clone();
            readers.run(move |conn| files::secret(conn, &id).map_err(|e| error("find a file", &e)))
        };
        let Some(Loose { key, size: None }) = found.await? else {
            return Err(no_file());
        };
        let writer = Self::new(id.clone(), commits, &turn);
        writer
            .opened(contents, move |_| {
                let content = ChunkWriter::resume(&path, &key, rng)?;
                Ok(Open { content, _turn: turn })
            })
            .await
    }

    fn new(id: FileId, commits: Commits, turn: &Turn) -> Self {
        Self {
            id,
            open: None,
            waiting: Vec::new(),
            size: 0,
            is_complete: false,
            deleted: Arc::clone(&turn.deleted),
            commits,
        }
    }

    /// Opens the file with `open`, which gets the directory.
    async fn opened(
        mut self,
        contents: Contents,
        open: impl FnOnce(&Path) -> io::Result<Open> + Send + 'static,
    ) -> Result<Self> {
        let dir = Arc::clone(&contents.dir);
        let open = contents.thread.run(move |()| {
            make_directory(&dir)
                .and_then(|()| open(&dir))
                .map_err(|e| write_error("open a file", &e))
        });
        let open = open.await?;
        self.size = open.content.size();
        self.open = Some(open);
        Ok(self)
    }

    /// From now on there is no space left for what is written.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn fill_storage(&mut self) {
        let full = fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
        self.open.as_mut().unwrap().content.write_into(full);
    }

    /// The file, unless nothing more can be written.
    fn take(&mut self) -> Result<Open> {
        if self.deleted.load(Ordering::Relaxed) {
            return Err(no_file());
        }
        let open = self.open.take();
        open.ok_or_else(|| UsirError::internal("archive: this writer has ended"))
    }
}

#[async_trait]
impl FileWriter for SqlFileWriter {
    fn id(&self) -> &FileId {
        &self.id
    }

    fn size(&self) -> u64 {
        self.size
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let mut open = self.take()?;
        for part in bytes.chunks(WRITE_BYTES) {
            // Only whole chunks before the end: whoever reads them now, or goes
            // on after them, finds each as it stays.
            let (now, later) = part.split_at(part.len().min(WRITE_BYTES - self.waiting.len()));
            self.waiting.extend_from_slice(now);
            if self.waiting.len() == WRITE_BYTES {
                let content = mem::take(&mut self.waiting);
                let written = self.commits.contents.thread.run(move |()| {
                    let written = open.content.write(&content);
                    written.map_err(|e| write_error("write a file", &e))?;
                    Ok((open, content))
                });
                (open, self.waiting) = written.await?;
                self.waiting.clear();
            }
            self.waiting.extend_from_slice(later);
        }
        self.size += bytes.len() as u64;
        self.open = Some(open);
        Ok(())
    }

    async fn finish(&mut self) -> Result<()> {
        let mut open = self.take()?;
        let content = mem::take(&mut self.waiting);
        let contents = &self.commits.contents;
        let dir = Arc::clone(&contents.dir);
        let synced = contents.thread.run(move |()| {
            let synced = open.content.write(&content).and_then(|()| open.content.sync());
            synced.map_err(|e| write_error("write a file", &e))?;
            sync_directory(&dir);
            Ok(open)
        });
        let open = synced.await?;
        let (id, size) = (self.id.clone(), self.size);
        let completed = self.commits.run(move |tx, moves, changes| {
            files::complete(tx, &id, size, moves, changes)?;
            // Until it is committed nobody else may take the file for one to
            // go on with.
            Ok(open)
        });
        completed.await?;
        self.is_complete = true;
        Ok(())
    }
}

impl Drop for SqlFileWriter {
    fn drop(&mut self) {
        if self.is_complete {
            return;
        }
        let contents = self.commits.contents.clone();
        if let Some(mut open) = self.open.take()
            && contents.loose(&self.id).is_none()
        {
            // Somebody may go on from here, after the last whole chunk.
            let content = mem::take(&mut self.waiting);
            contents.thread.begin(move |()| {
                let written = open.content.write(&content);
                written.map_err(|e| write_error("write a file", &e))
            });
        }
        let (id, deleted) = (self.id.clone(), Arc::clone(&self.deleted));
        // Between two commits, one of which may give it an owner.
        self.commits.writer.begin(move |_| {
            let was_loose = contents.known().loose.remove(&id).is_some();
            if was_loose || deleted.load(Ordering::Relaxed) {
                contents.delete(vec![contents.path(&id)]);
            }
            Ok(())
        });
    }
}

/// Nothing in it says what the file is.
fn new_id(rng: &dyn Rng) -> FileId {
    let mut bytes = [0; 16];
    rng.fill_bytes(&mut bytes);
    let mut id = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        let _ = write!(id, "{byte:02x}");
    }
    FileId::new(id)
}

/// Makes the directory of the files if there is none.
fn make_directory(dir: &Path) -> io::Result<()> {
    match fs::create_dir(dir) {
        Ok(()) => {
            dir.parent().map(sync_directory);
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// Waits until the storage has the names in `dir`. Not every system can do
/// that, so nobody hears of a failure; SQLite does the same.
pub(super) fn sync_directory(dir: &Path) {
    let _ = File::open(dir).and_then(|dir| dir.sync_all());
}

/// How many bytes can still be written into `dir`.
pub(super) fn free_space(dir: &Path) -> io::Result<u64> {
    let disk = rustix::fs::statvfs(dir)?;
    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

/// Whether a new file may begin while so much is `free`. Without a `size`
/// nobody knows yet how many bytes it is going to have.
fn fits(size: Option<u64>, free: u64) -> bool {
    sealed_size(size.unwrap_or_default()).saturating_add(LEFT_FREE) <= free
}

fn write_error(step: &str, err: &io::Error) -> UsirError {
    match err.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            let text = format!("archive: {step}: no space left");
            UsirError::new(ErrorKind::Conflict, codes::STORAGE_FULL, text)
        }
        _ => file_error(step, err),
    }
}

// -- reading ----------------------------------------------------------------------

/// Reads a file of a [`super::SqlArchive`].
pub(super) struct SqlFileReader {
    content: Arc<ChunkReader>,
    readers: Handle<Connection>,
}

#[async_trait]
impl FileReader for SqlFileReader {
    fn size(&self) -> u64 {
        self.content.size()
    }

    async fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        loop {
            let (from, left) = (offset.saturating_add(bytes.len() as u64), len - bytes.len());
            if left == 0 || from >= self.size() {
                return Ok(bytes);
            }
            let content = Arc::clone(&self.content);
            let read = self.readers.run(move |_| {
                let read = content.read_at(from, left.min(READ_BYTES));
                read.map_err(|e| read_error(&e))
            });
            let mut read = read.await?;
            match bytes.is_empty() {
                true => bytes = read,
                false => bytes.append(&mut read),
            }
        }
    }
}

fn read_error(err: &io::Error) -> UsirError {
    match err.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof | io::ErrorKind::NotFound => {
            let text = "archive: a file is not what was written";
            UsirError::new(ErrorKind::Internal, codes::FILE_DAMAGED, text)
        }
        _ => file_error("read a file", err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_leaves_some_space_free() {
        assert!(fits(None, LEFT_FREE) && !fits(None, LEFT_FREE - 1));
        // On the storage it is a little longer than what is in it.
        let size = 10 << 20;
        let free = LEFT_FREE + sealed_size(size);
        assert!(free > LEFT_FREE + size);
        assert!(fits(Some(size), free) && !fits(Some(size), free - 1));
    }
}
