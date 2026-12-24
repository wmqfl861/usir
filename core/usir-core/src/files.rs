// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages on their way out of the archive, for the user to
//! keep or for another app.

use std::path::PathBuf;

use usir_media::here;
use usir_types::archive::FileRecord;
use usir_types::{Archive, Result};

use crate::disk::{NewFile, blocking};

/// How much of a file is in the memory at a time.
const PIECE_BYTES: usize = 1 << 20;

/// Writes `file` to `path`, where no file is yet, for whoever has the phone
/// to read. After an error, or when this is dropped, there is none.
///
/// # Errors
///
/// With `USIR_ARCHIVE_STORAGE_FULL` when the phone has no space for it, and as
/// [`here::unless_damaged`] when it cannot be read.
pub async fn export(archive: &dyn Archive, file: &FileRecord, path: PathBuf) -> Result<()> {
    let reader = archive.open_file(&file.id).await?;
    let mut written = blocking("begin a file", move || NewFile::create(path)).await?;
    let mut done = 0;
    while done < reader.size() {
        let piece = reader.read_at(done, PIECE_BYTES).await;
        let piece = here::unless_damaged(archive, file, piece).await?;
        done += piece.len() as u64;
        let write = move || {
            written.write(&piece)?;
            Ok(written)
        };
        written = blocking("write a file", write).await?;
    }
    blocking("end a file", move || written.keep()).await
}

#[cfg(test)]
mod tests {
    use std::fs;

    use usir_testkit::archive::MemoryArchive;
    use usir_types::archive::{FileOwner, Mutation, codes};

    use super::*;

    /// A copy of so many bytes in the archive, no two pieces of it the same.
    async fn file(archive: &MemoryArchive, length: usize) -> (FileRecord, Vec<u8>) {
        let bytes: Vec<u8> = (0..length).map(|at| (at / 1000 % 251) as u8).collect();
        let mut writer = archive.create_file(None).await.unwrap();
        writer.write(&bytes).await.unwrap();
        writer.finish().await.unwrap();
        let (id, name) = (writer.id().clone(), "picture".to_owned());
        let owner = FileOwner::Copy { name: name.clone() };
        archive.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();
        (archive.copied_file(&name).await.unwrap().unwrap(), bytes)
    }

    #[test]
    fn a_file_is_written_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let (path, archive) = (dir.path().join("1"), MemoryArchive::new());
        let left = || fs::read_dir(dir.path()).unwrap().count();
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            for length in [0, 1, PIECE_BYTES, 2 * PIECE_BYTES + 1] {
                let (file, bytes) = file(&archive, length).await;
                export(&archive, &file, path.clone()).await.unwrap();
                assert!(fs::read(&path).unwrap() == bytes, "{length}");
                // What is there already nobody writes over.
                assert!(export(&archive, &file, path.clone()).await.is_err());
                assert_eq!(fs::metadata(&path).unwrap().len(), length as u64);
                fs::remove_file(&path).unwrap();
            }

            let (file, _) = file(&archive, PIECE_BYTES).await;
            archive.damage_file(&file.id);
            let failed = export(&archive, &file, path.clone()).await.unwrap_err();
            assert_eq!((failed.code.as_str(), left()), (codes::FILE_DAMAGED, 0));
            // It can come from the server again.
            assert!(archive.copied_file("picture").await.unwrap().is_none());
        });
    }
}
