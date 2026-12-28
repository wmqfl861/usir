// SPDX-License-Identifier: AGPL-3.0-only

//! What takes up space on this phone, and how the user makes room. Nothing of
//! the account is ever deleted unless they say so.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use tokio::try_join;
use usir_types::archive::{FileRole, FileSpace, Mutation};
use usir_types::error::codes;
use usir_types::{Archive, ConversationId, Result, UsirError};

use super::present::{Calls, Present};
use super::{Modules, Online};

/// What takes up space on this phone, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageUse {
    /// The messages, and all that goes with them but pictures and files: voice
    /// messages and the small versions of images, and what this phone's device
    /// has to have so that it can read them.
    pub messages: u64,
    /// The pictures and files of the conversations that have any, the one with
    /// the most first.
    pub conversations: Vec<ConversationUse>,
    /// Copies of what the server has as well
    /// ([`FileOwner::Copy`](usir_types::archive::FileOwner::Copy)).
    pub copies: u64,
}

/// What the pictures and files of a conversation take, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationUse {
    /// The conversation.
    pub conversation: ConversationId,
    /// Those that are [`FileRole::Picture`].
    pub pictures: u64,
    /// Those that are [`FileRole::Document`].
    pub files: u64,
}

impl StorageUse {
    /// `messages` is what they take without any file.
    fn of(spaces: Vec<FileSpace>, mut messages: u64, copies: u64) -> Self {
        let mut conversations = BTreeMap::<_, (u64, u64)>::new();
        for space in spaces {
            let bytes = space.bytes + space.begun_bytes;
            let (pictures, files) = conversations.entry(space.conversation).or_default();
            match space.role {
                FileRole::Picture => *pictures += bytes,
                FileRole::Document => *files += bytes,
                FileRole::Voice | FileRole::Small => messages += bytes,
            }
        }
        let conversations = conversations.into_iter();
        let conversations = conversations.map(|(conversation, (pictures, files))| ConversationUse {
            conversation,
            pictures,
            files,
        });
        let bytes = |of: &ConversationUse| of.pictures + of.files;
        let mut conversations: Vec<_> = conversations.filter(|of| bytes(of) > 0).collect();
        conversations.sort_by_key(|of| Reverse(bytes(of)));
        Self {
            messages,
            conversations,
            copies,
        }
    }
}

/// Deletes what the user does not need on this phone any more
/// ([`Online::making_room`]). It does not hold on to the app.
///
/// This works as well for an account whose login is over. It fails with
/// `USIR_CLIENT_NO_SESSION` when there is none, as [`Online::with`] does while
/// everything rests, and when the archive does.
pub struct MakingRoom(Calls);

impl Online {
    /// What takes up space on this phone. Fails with `USIR_CLIENT_NO_SESSION`
    /// when there is no account.
    pub async fn storage_use(&self) -> Result<StorageUse> {
        let present = self.present().await?;
        let archive = present.archive().ok_or_else(UsirError::no_session)?;
        let (files, messages, copies, device) = try_join!(
            archive.file_space(),
            archive.bytes(),
            archive.copied_bytes(),
            self.account.device_bytes(),
        )?;
        Ok(StorageUse::of(files, messages + device, copies))
    }

    /// For somebody who makes room on this phone.
    pub fn making_room(&self) -> MakingRoom {
        MakingRoom(self.calls())
    }
}

impl MakingRoom {
    /// Deletes the files of these roles in these conversations, but for those
    /// that a module still needs ([`Mutation::ClearFiles`]). Now and then
    /// `step` hears how many it has been through, and of how many. When it
    /// fails, the rest stays, and this fails with the same.
    pub async fn clear_files(
        &self,
        conversations: &[ConversationId],
        roles: &[FileRole],
        step: impl Fn(u64, u64) -> Result<()>,
    ) -> Result<()> {
        let present = self.0.present().await?;
        let mut spaces = match present.archive() {
            Some(archive) => archive.file_space().await?,
            None => return Err(UsirError::no_session()),
        };
        // Nobody should keep it for longer.
        drop(present);
        spaces.retain(|space| roles.contains(&space.role) && conversations.contains(&space.conversation));
        let all = spaces.iter().map(|space| space.files).sum();
        let mut done = 0;
        for FileSpace {
            conversation,
            role,
            files,
            ..
        } in spaces
        {
            step(done, all)?;
            self.commit(Mutation::ClearFiles { conversation, role }).await?;
            done += files;
        }
        Ok(())
    }

    /// Deletes the copies of what the server has as well.
    pub async fn clear_copies(&self) -> Result<()> {
        self.commit(Mutation::TrimCopies { bytes: 0 }).await
    }

    async fn commit(&self, mutation: Mutation) -> Result<()> {
        let mutations = vec![mutation];
        let work = |modules: Modules| {
            let mutations = mutations.clone();
            async move { modules.archive.commit(mutations).await.map(drop) }
        };
        match self.0.clone().with(work).await {
            Err(error) if error.code == codes::NO_SESSION => match self.0.present().await? {
                Present::Kept(kept) => kept.archive.commit(mutations).await.map(drop),
                Present::Nothing | Present::AtWork(_) => Err(error),
            },
            done => done,
        }
    }
}
