// SPDX-License-Identifier: AGPL-3.0-only

//! The files of a backup on their way to the messages on this phone.

use std::sync::Arc;

use usir_types::archive::{Archive, ConversationKind, FileOwner, FileRole, FileWriter, MessageRecord, Mutation};
use usir_types::{ErrorKind, Result};

use super::BYTES;
use crate::backup::files::{FileItem, Unproven, counted};

/// How many files go to their messages at a time, unless they have [`BYTES`]
/// together before that.
const FILES: usize = 32;
/// How many bytes stay free on the phone's storage: the app has to go on with
/// something.
const SPARE_BYTES: u64 = 200 * 1024 * 1024;

/// Takes the files of one backup in. Their messages are here before them.
pub(super) struct Files {
    archive: Arc<dyn Archive>,
    /// Whatever a file says about its message, it goes to none of which this
    /// phone is more certain.
    at_least: Option<Unproven>,
    /// `None` between two files, and while one passes that is not taken.
    open: Option<OpenFile>,
    /// Those that are whole and wait to go to their messages, as
    /// [`Mutation::PutFile`]s.
    whole: Vec<Mutation>,
    whole_bytes: u64,
    /// How many are on this phone now, without the small ones of pictures.
    there: u64,
}

/// The file whose content comes in.
struct OpenFile {
    writer: Box<dyn FileWriter>,
    owner: FileOwner,
    /// How many of its bytes are still to come.
    missing: u64,
}

impl Files {
    pub(super) fn new(archive: Arc<dyn Archive>, at_least: Option<Unproven>) -> Self {
        Self {
            archive,
            at_least,
            open: None,
            whole: Vec::new(),
            whole_bytes: 0,
            there: 0,
        }
    }

    /// A file begins. The one before it is over: when it is not whole, what
    /// there is of it goes with its writer.
    pub(super) async fn begin(&mut self, file: FileItem) -> Result<()> {
        self.open = None;
        let Some(message) = message_of(&file, &*self.archive).await? else {
            return Ok(());
        };
        // It may be made up where nobody vouches for the message, and on this
        // phone nothing would say so.
        let is_more_certain = Unproven::of(&message) < file.unproven.max(self.at_least);
        if message.recalled_by().is_some() || is_more_certain {
            return Ok(());
        }
        if has_file(&message, file.role, &*self.archive).await? {
            self.there += counted(file.role);
            return Ok(());
        }
        let size = file.size.saturating_add(SPARE_BYTES);
        self.open = Some(OpenFile {
            writer: self.archive.create_file(Some(size)).await?,
            owner: FileOwner::Message {
                conversation: message.conversation,
                id: message.id,
                role: file.role,
            },
            missing: file.size,
        });
        self.finish_when_whole().await
    }

    /// The next bytes of the file.
    pub(super) async fn piece(&mut self, bytes: &[u8]) -> Result<()> {
        if let Some(file) = &mut self.open {
            file.writer.write(bytes).await?;
            file.missing -= bytes.len() as u64;
        }
        self.finish_when_whole().await
    }

    async fn finish_when_whole(&mut self) -> Result<()> {
        let Some(mut file) = self.open.take_if(|file| file.missing == 0) else {
            return Ok(());
        };
        file.writer.finish().await?;
        self.whole_bytes += file.writer.size();
        self.whole.push(Mutation::PutFile {
            id: file.writer.id().clone(),
            owner: file.owner,
        });
        if self.whole.len() >= FILES || self.whole_bytes >= BYTES as u64 {
            self.put().await?;
        }
        Ok(())
    }

    /// Those that are whole go to their messages. Gives how many files are
    /// here now, also those that were here before, and without the small ones
    /// of pictures.
    pub(super) async fn put(&mut self) -> Result<u64> {
        let puts = std::mem::take(&mut self.whole);
        self.whole_bytes = 0;
        if !puts.is_empty() {
            match self.archive.commit(puts.clone()).await {
                Ok(_) => self.there += puts.iter().map(brings).sum::<u64>(),
                // The message of one of them is gone by now.
                Err(error) if error.kind == ErrorKind::NotFound => {
                    for put in puts {
                        self.there += self.put_one(put).await?;
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(self.there)
    }

    /// Does `put`, and gives how many files that brings. When its message is
    /// gone, the file goes too.
    async fn put_one(&mut self, put: Mutation) -> Result<u64> {
        let delete = match &put {
            Mutation::PutFile { id, .. } => Mutation::DeleteFile { id: id.clone() },
            _ => return Ok(0),
        };
        let brings = brings(&put);
        match self.archive.commit(vec![put]).await {
            Ok(_) => Ok(brings),
            Err(error) if error.kind == ErrorKind::NotFound => {
                self.archive.commit(vec![delete]).await?;
                Ok(0)
            }
            Err(error) => Err(error),
        }
    }
}

/// How many files the user has with `put`, once it is done.
fn brings(put: &Mutation) -> u64 {
    match put {
        Mutation::PutFile {
            owner: FileOwner::Message { role, .. },
            ..
        } => counted(*role),
        _ => 0,
    }
}

/// The message on this phone that `file` belongs to.
async fn message_of(file: &FileItem, archive: &dyn Archive) -> Result<Option<MessageRecord>> {
    let message = archive.message(&file.conversation, &file.message).await?;
    if message.is_some() {
        return Ok(message);
    }
    // As with Archive::import: a channel may have it under another ID. In a
    // direct chat the server could move files about with that.
    let conversation = archive.conversation(&file.conversation).await?;
    match (conversation, &file.event_id) {
        (Some(conversation), Some(event_id)) if conversation.kind == ConversationKind::Channel => {
            archive.message_of_event(&file.conversation, event_id).await
        }
        _ => Ok(None),
    }
}

/// Whether `message` has a whole file already where one with this role goes.
async fn has_file(message: &MessageRecord, role: FileRole, archive: &dyn Archive) -> Result<bool> {
    let is_small = |role: FileRole| role == FileRole::Small;
    let is_there = |owner: &FileOwner| match owner {
        FileOwner::Message { role: other, .. } => is_small(*other) == is_small(role),
        FileOwner::Copy { .. } => false,
    };
    let files = archive.files_of(&message.conversation, std::slice::from_ref(&message.id));
    Ok(files
        .await?
        .iter()
        .any(|file| file.size.is_some() && is_there(&file.owner)))
}
