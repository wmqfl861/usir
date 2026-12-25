// SPDX-License-Identifier: AGPL-3.0-only

//! Takes in what the user sends: the file goes into the archive, an image
//! without what it tells of where it was taken, and the message gets what it
//! says about it.

use std::fs::File;
use std::io::{self, BufReader, Cursor, Read};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::task::spawn_blocking;
use usir_types::archive::{FileOwner, FileRole, FileWriter, Mutation};
use usir_types::{ConversationId, ErrorKind, FileId, MessageId, Result, UsirError};

use crate::codes::EMPTY;
use crate::content::SHA256;
use crate::image::{Image, ImageFile};
use crate::media::Media;
use crate::names::{media_type, of_picture};
use crate::upload::begin;

/// How much of a file is in memory at a time.
const PIECE: u64 = 256 << 10;

/// How many values the loudness of a voice message has at most.
const MAX_WAVEFORM: usize = 100;

/// What Matrix has for the loudest, which is 100 for the app.
const LOUDEST: u64 = 1024;

/// What the user sends besides text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewFile {
    /// An image.
    Image {
        /// Its pixels stay as they are, however many it has.
        original: bool,
        /// Its name for the others. When the image goes in another format the
        /// name gets the ending of that.
        name: Option<String>,
    },
    /// A voice message, which is AAC in an MP4 container.
    Voice {
        /// How long it is.
        duration_ms: u32,
        /// How loud it is over that time, each from 0 to 100.
        waveform: Vec<u8>,
    },
    /// Any other file. It goes as it is.
    Other {
        /// Its name for the others.
        name: String,
    },
}

/// What the user sends, with its files in the archive. They belong to nobody
/// before a commit has said that they are those of the message; the archive
/// throws them away the next time that it is opened.
#[must_use]
pub struct TakenIn {
    /// What the message says: everything but where on a server the files are.
    pub content: Value,
    files: Vec<(FileId, FileRole)>,
}

impl TakenIn {
    /// Gives the files to the message, which has to be there by then: this
    /// belongs into the same commit, after the message.
    pub fn belong_to(&self, conversation: &ConversationId, message: &MessageId) -> Vec<Mutation> {
        let put = |(file, role): &(FileId, FileRole)| Mutation::PutFile {
            id: file.clone(),
            owner: FileOwner::Message {
                conversation: conversation.clone(),
                id: message.clone(),
                role: *role,
            },
        };
        self.files.iter().map(put).collect()
    }

    /// Notes that the files are still to go to the server, so that nobody
    /// clears them before that. For the same commit, after
    /// [`Self::belong_to`].
    pub fn to_upload(&self) -> Vec<Mutation> {
        self.files.iter().map(|(file, _)| begin(file.clone())).collect()
    }

    /// Deletes the files, when nobody sends them after all.
    pub fn throw_away(&self) -> Vec<Mutation> {
        self.files.iter().map(|(file, _)| delete(file.clone())).collect()
    }
}

/// A file that is in the archive, all but its end.
struct Copied {
    writer: Box<dyn FileWriter>,
    sha256: String,
}

impl Copied {
    /// What a message says about a file of this type.
    fn info(&self, media_type: &str) -> Value {
        json!({ "mimetype": media_type, "size": self.writer.size(), SHA256: self.sha256 })
    }
}

impl Media {
    /// Takes in the file at `path`, for a message that the user sends. It
    /// stays where it is: whoever put it there deletes it.
    ///
    /// # Errors
    ///
    /// - `InvalidInput` when it is said to be an image and is none that this
    ///   can read, and [`EMPTY`] when there is nothing in it;
    /// - what the archive fails with, for one when there is no space left.
    ///
    /// Nothing is left of it in the archive then.
    pub async fn take_in(&self, path: &Path, what: NewFile) -> Result<TakenIn> {
        let path = path.to_owned();
        match what {
            NewFile::Image { original, name } => {
                let image = {
                    let _alone = self.places.picture().await;
                    let unpack = move || Image::of(BufReader::new(open(&path)?), original).map_err(unreadable);
                    blocking(unpack).await?
                };
                self.take_in_image(image, name).await
            }
            NewFile::Voice { duration_ms, waveform } => {
                let file = self.copy_all(blocking(move || open(&path)).await?).await?;
                let mut info = file.info("audio/mp4");
                info["duration"] = duration_ms.into();
                let content = json!({
                    "msgtype": "m.audio",
                    "body": "voice.m4a",
                    "info": info,
                    "org.matrix.msc1767.audio": { "duration": duration_ms, "waveform": loudness(&waveform) },
                    "org.matrix.msc3245.voice": {},
                });
                self.finish(content, vec![(file, FileRole::Voice)]).await
            }
            NewFile::Other { name } => {
                let file = self.copy_all(blocking(move || open(&path)).await?).await?;
                let info = file.info(media_type(&name));
                let content = json!({ "msgtype": "m.file", "body": name, "info": info });
                self.finish(content, vec![(file, FileRole::Document)]).await
            }
        }
    }

    async fn take_in_image(&self, image: Image<BufReader<File>>, name: Option<String>) -> Result<TakenIn> {
        let is_shown = image.is_shown();
        let Image { file, picture, small } = image;
        let name = match (name, &file) {
            (None, _) => of_picture("image", picture.kind),
            (Some(name), ImageFile::Original(_)) => name,
            (Some(name), ImageFile::Smaller(_)) => of_picture(&name, picture.kind),
        };
        let size = file.size();
        let file = self.copy(file, size).await?;
        let mut info = file.info(picture.kind.media_type());
        if !is_shown {
            // For whoever gets it this is a file like any other.
            let content = json!({ "msgtype": "m.file", "body": name, "info": info });
            return self.finish(content, vec![(file, FileRole::Document)]).await;
        }
        (info["w"], info["h"]) = (picture.width.into(), picture.height.into());
        let mut files = vec![(file, FileRole::Picture)];
        if let Some(small) = small {
            let size = small.bytes.len() as u64;
            let file = self.copy(Cursor::new(small.bytes), size).await?;
            let mut says = file.info(small.picture.kind.media_type());
            (says["w"], says["h"]) = (small.picture.width.into(), small.picture.height.into());
            info["thumbnail_info"] = says;
            files.push((file, FileRole::Small));
        }
        let content = json!({ "msgtype": "m.image", "body": name, "info": info });
        self.finish(content, files).await
    }

    async fn copy_all(&self, file: File) -> Result<Copied> {
        let size = file.metadata().map_err(unreadable)?.len();
        self.copy(file, size).await
    }

    /// Copies the `size` bytes of `file` into the archive, a piece at a time.
    async fn copy<F: Read + Send + 'static>(&self, file: F, size: u64) -> Result<Copied> {
        let mut writer = self.parts.archive.create_file(Some(size)).await?;
        let mut reading = (file, Sha256::new());
        loop {
            let read = move || {
                let (mut file, mut sha256) = reading;
                let mut piece = Vec::new();
                file.by_ref().take(PIECE).read_to_end(&mut piece).map_err(unreadable)?;
                sha256.update(&piece);
                Ok((piece, (file, sha256)))
            };
            let (piece, rest) = blocking(read).await?;
            reading = rest;
            if piece.is_empty() {
                break;
            }
            writer.write(&piece).await?;
        }
        let sha256 = STANDARD_NO_PAD.encode(reading.1.finalize());
        Ok(Copied { writer, sha256 })
    }

    /// Completes the files of a message with this content.
    async fn finish(&self, content: Value, copied: Vec<(Copied, FileRole)>) -> Result<TakenIn> {
        let mut taken_in = TakenIn {
            content,
            files: Vec::new(),
        };
        for (Copied { mut writer, .. }, role) in copied {
            if let Err(error) = writer.finish().await {
                // Those that are not complete go by themselves.
                let _ = self.parts.archive.commit(taken_in.throw_away()).await;
                return Err(error);
            }
            taken_in.files.push((writer.id().clone(), role));
        }
        Ok(taken_in)
    }
}

fn delete(id: FileId) -> Mutation {
    Mutation::DeleteFile { id }
}

/// Opens a file of the app that has something in it.
fn open(path: &Path) -> Result<File> {
    let file = File::open(path).map_err(unreadable)?;
    match file.metadata().map_err(unreadable)?.len() {
        0 => Err(UsirError::new(
            ErrorKind::InvalidInput,
            EMPTY,
            "a file without anything in it",
        )),
        _ => Ok(file),
    }
}

/// Runs `work`, which waits for the disk or takes long, where that holds
/// nothing up.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let done = spawn_blocking(work).await;
    done.map_err(|_| UsirError::internal("read a file of the app: stopped"))?
}

fn unreadable(error: io::Error) -> UsirError {
    match error.kind() {
        // What `Image` says about a file that is none.
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
            UsirError::invalid_input("no image of a kind that this can read")
        }
        // The path stays out.
        kind => UsirError::internal(format!("read a file of the app: {kind}")),
    }
}

/// The loudness of a voice message as Matrix has it. Of too many values the
/// loudest of each few stay.
fn loudness(waveform: &[u8]) -> Vec<u64> {
    let at_once = waveform.len().div_ceil(MAX_WAVEFORM).max(1);
    let loudest = |some: &[u8]| some.iter().copied().max().unwrap_or_default().min(100);
    // Rounded up, as the app rounds down.
    let as_matrix_has_it = |loud: u8| (u64::from(loud) * LOUDEST).div_ceil(100);
    waveform.chunks(at_once).map(loudest).map(as_matrix_has_it).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudness_comes_back_as_it_was() {
        let every: Vec<u8> = (0..=100).step_by(1).collect();
        let some = &every[1..];
        let back = |loud: &u64| (loud * 100 / LOUDEST) as u8;
        assert_eq!(loudness(some).iter().map(back).collect::<Vec<_>>(), some);
        assert_eq!(loudness(&[0, 100, 255]), [0, LOUDEST, LOUDEST]);
        assert!(loudness(&[]).is_empty());
        // Two become one.
        let many: Vec<u8> = (0..200).map(|number| number % 2 * 50).collect();
        assert_eq!(loudness(&many), [LOUDEST / 2; 100]);
        assert_eq!(loudness(&[1; 101]).len(), 51);
    }
}
