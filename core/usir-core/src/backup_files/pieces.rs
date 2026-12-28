// SPDX-License-Identifier: AGPL-3.0-only

//! The bytes of a backup file after its header, piece by piece, for whoever
//! reads all of it.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::PathBuf;

use usir_security::backup::body::BackupReader;
use usir_security::backup::file::HEADER_BYTES;
use usir_types::{Result, UsirError};

use super::{BackupFile, Progress, Stage, on_disk};

/// How much of a file is read at once.
const PIECE_BYTES: u64 = 1 << 20;

pub(crate) struct Pieces {
    /// `None` after a failure.
    file: Option<File>,
    done: u64,
    size: u64,
}

impl BackupFile {
    /// Reads what [`Self::pieces`] give.
    pub(crate) fn reader(&self) -> BackupReader {
        BackupReader::from_file(self.unlocked.again())
    }

    /// The file from its beginning.
    pub(crate) async fn pieces(&self) -> Result<Pieces> {
        Pieces::of(self.path.clone()).await
    }
}

impl Pieces {
    async fn of(path: PathBuf) -> Result<Self> {
        on_disk("open a backup file", move || {
            let mut file = File::open(path)?;
            let size = file.metadata()?.len();
            let done = file.seek(SeekFrom::Start(HEADER_BYTES as u64))?;
            Ok(Self {
                file: Some(file),
                done,
                size,
            })
        })
        .await
    }

    /// The next one; `None` at the end. Others have their turn before it, even
    /// when reading takes no time: whoever has the writing pause, for one.
    pub(crate) async fn next(&mut self) -> Result<Option<Vec<u8>>> {
        tokio::task::yield_now().await;
        let file = self.file.take();
        let mut file = file.ok_or_else(|| UsirError::internal("a file that could not be read"))?;
        let read = on_disk("read a backup file", move || {
            let mut piece = Vec::new();
            (&mut file).take(PIECE_BYTES).read_to_end(&mut piece)?;
            Ok((file, piece))
        });
        let (file, piece) = read.await?;
        self.file = Some(file);
        self.done += piece.len() as u64;
        Ok((!piece.is_empty()).then_some(piece))
    }

    /// How far it is with them, at `stage`.
    pub(crate) fn progress(&self, stage: Stage) -> Progress {
        Progress {
            stage,
            done: self.done,
            total: Some(self.size),
        }
    }
}
