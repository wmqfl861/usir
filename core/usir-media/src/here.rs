// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages and the copies of pictures that are on this phone,
//! whole.

use std::collections::HashSet;

use usir_types::archive::{Archive, FileOwner, FileRecord, FileRole, Mutation, codes};
use usir_types::content::MAX_SMALL_BYTES;
use usir_types::media::MediaUri;
use usir_types::{ConversationId, ErrorKind, MessageId, Result, UsirError};

use crate::picture::Picture;

/// Which of `messages` have their file here.
///
/// # Errors
///
/// When the archive cannot be read.
pub async fn those_with_files(
    archive: &dyn Archive,
    conversation: &ConversationId,
    messages: &[MessageId],
) -> Result<HashSet<MessageId>> {
    let files = archive.files_of(conversation, messages).await?;
    let of = files.iter().filter_map(|file| message_of(file, false));
    Ok(of.cloned().collect())
}

/// The file of a message; `None` when it is not here.
///
/// # Errors
///
/// When the archive cannot be read.
pub async fn file(
    archive: &dyn Archive,
    conversation: &ConversationId,
    message: &MessageId,
) -> Result<Option<FileRecord>> {
    find(archive, conversation, message, false).await
}

/// Whichever of the two files of a message this is, if all of it is here.
pub(crate) async fn find(
    archive: &dyn Archive,
    conversation: &ConversationId,
    message: &MessageId,
    is_small: bool,
) -> Result<Option<FileRecord>> {
    let files = archive.files_of(conversation, std::slice::from_ref(message)).await?;
    Ok(files.into_iter().find(|file| message_of(file, is_small).is_some()))
}

/// The message whose file this is, or the small version of whose image, if
/// all of it is here.
pub(crate) fn message_of(file: &FileRecord, is_small: bool) -> Option<&MessageId> {
    match &file.owner {
        FileOwner::Message { id, role, .. } => {
            (file.size.is_some() && (*role == FileRole::Small) == is_small).then_some(id)
        }
        FileOwner::Copy { .. } => None,
    }
}

/// All bytes of a file that has at most `most`.
///
/// # Errors
///
/// `InvalidInput` when it has more, and as [`unless_damaged`].
pub async fn read(archive: &dyn Archive, file: &FileRecord, most: u64) -> Result<Vec<u8>> {
    let reader = archive.open_file(&file.id).await?;
    let too_large = || UsirError::invalid_input("a file that is too large for the memory");
    let size = Some(reader.size()).filter(|size| *size <= most);
    let size = size.and_then(|size| usize::try_from(size).ok());
    let bytes = reader.read_at(0, size.ok_or_else(too_large)?).await;
    unless_damaged(archive, file, bytes).await
}

/// Passes on what somebody got when they read `file`. If the storage has
/// damaged it, it goes: nobody can read it any more, and so it can come again.
/// One that somebody still has something to do with stays.
///
/// # Errors
///
/// Those of `read`.
pub async fn unless_damaged<T>(archive: &dyn Archive, file: &FileRecord, read: Result<T>) -> Result<T> {
    if read.as_ref().is_err_and(is_damaged) && file.notes.is_empty() {
        // Whoever comes next finds it as it is now.
        let _ = archive.commit(vec![Mutation::DeleteFile { id: file.id.clone() }]).await;
    }
    read
}

fn is_damaged(error: &UsirError) -> bool {
    error.code == codes::FILE_DAMAGED
}

/// The copy of the picture of an account or of a community at `uri`; `None`
/// when there is none here, or the storage has damaged it.
///
/// # Errors
///
/// When the archive cannot be read.
pub async fn avatar(archive: &dyn Archive, uri: &MediaUri) -> Result<Option<Vec<u8>>> {
    let Some(file) = archive.copied_file(&name_of_avatar(uri)).await? else {
        return Ok(None);
    };
    match read(archive, &file, MAX_SMALL_BYTES).await {
        // It went meanwhile.
        Err(error) if is_damaged(&error) || error.kind == ErrorKind::NotFound => Ok(None),
        bytes => bytes.map(Some),
    }
}

/// What the archive calls the copy of the picture at `uri`
/// ([`FileOwner::Copy`]).
pub(crate) fn name_of_avatar(uri: &MediaUri) -> String {
    format!("picture/{}", uri.as_str())
}

/// The small version of the image of a message: its own one, or the image
/// itself when that is no larger. `None` when neither is here, or the storage
/// has damaged it.
///
/// # Errors
///
/// When the archive cannot be read.
pub async fn small(
    archive: &dyn Archive,
    conversation: &ConversationId,
    message: &MessageId,
) -> Result<Option<Vec<u8>>> {
    for is_small in [true, false] {
        let file = find(archive, conversation, message, is_small).await?;
        let Some(file) = file.filter(|file| file.size.is_some_and(|size| size <= MAX_SMALL_BYTES)) else {
            continue;
        };
        match read(archive, &file, MAX_SMALL_BYTES).await {
            // It went meanwhile.
            Err(error) if is_damaged(&error) || error.kind == ErrorKind::NotFound => {}
            bytes => {
                let bytes = bytes?;
                if Picture::of(&bytes).is_some_and(|picture| picture.is_small()) {
                    return Ok(Some(bytes));
                }
            }
        }
    }
    Ok(None)
}
