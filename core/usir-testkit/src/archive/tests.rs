// SPDX-License-Identifier: AGPL-3.0-only

//! The conformance suite against `MemoryArchive`, and what only that can play.

use usir_types::Archive as _;
use usir_types::archive::{FileOwner, Mutation, codes};

use super::{MemoryArchive, MemoryArchiveHarness};
use crate::block_on;

crate::archive_conformance_tests!(MemoryArchiveHarness);

#[test]
fn a_storage_that_is_full_or_broken_can_be_played() {
    block_on(async {
        let archive = MemoryArchive::new();
        let mut writer = archive.create_file(None).await.unwrap();
        writer.write(b"plan").await.unwrap();
        writer.finish().await.unwrap();
        assert_eq!(archive.files_of_nobody(), 1);
        let id = writer.id().clone();
        let owner = FileOwner::Copy {
            name: "plan".to_owned(),
        };
        let put = Mutation::PutFile { id: id.clone(), owner };
        archive.commit(vec![put]).await.unwrap();
        assert_eq!(archive.files_of_nobody(), 0);

        let read = async || archive.open_file(&id).await.unwrap().read_at(0, 4).await;
        assert_eq!(read().await.unwrap(), b"plan");
        archive.damage_file_from(&id, 4);
        assert_eq!(read().await.unwrap(), b"plan");
        archive.damage_file(&id);
        assert_eq!(read().await.unwrap_err().code, codes::FILE_DAMAGED);

        archive.set_space(Some(3));
        assert_eq!(
            archive.create_file(Some(4)).await.err().unwrap().code,
            codes::STORAGE_FULL
        );
        let mut writer = archive.create_file(Some(3)).await.unwrap();
        writer.write(b"so").await.unwrap();
        archive.fill_up();
        assert_eq!(writer.write(b"x").await.unwrap_err().code, codes::STORAGE_FULL);
        archive.set_space(None);
        assert!(writer.write(b"x").await.is_err(), "it has ended");
    });
}
