// SPDX-License-Identifier: AGPL-3.0-only

//! The picture of an account or of a community. Whoever sees the name sees
//! this as well, so it is not encrypted.
//!
//! It is small, and only the user waits for it. So the archive does not keep
//! it on its way to the server as it does the file of a message: when that
//! breaks off, the user begins again. How it gets to those who see it is in
//! [`copies`].

mod copies;

use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;

use futures::StreamExt;
use futures::stream::iter;
use usir_types::Result;
use usir_types::clock::timeout;
use usir_types::media::{MediaDeclaration, MediaUri, MediaUse};

pub(crate) use self::copies::Avatars;
use crate::bare::{Bare, unreadable};
use crate::claims::{Claim, release};
use crate::expected::Lane;
use crate::image::unpacked;
use crate::intake::{blocking, open, unreadable as cannot_be_read};
use crate::media::{Media, Parts};
use crate::picture::Most;
use crate::pixels::Packed;
use crate::upload::LAST_BYTES;

/// How large it is at most.
const SIZE: Most = Most {
    long: 512,
    short: 512,
    side: 512,
};

/// How much of it is kept, out of a hundred.
const QUALITY: u8 = 80;

/// A picture that is on the account's server by now. It goes within a day
/// unless an event shows it, and the server hears which one does
/// ([`ServerApi::confirm_media`]).
///
/// [`ServerApi::confirm_media`]: usir_types::ServerApi::confirm_media
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Avatar {
    /// Where it is.
    pub uri: MediaUri,
    /// By which name the server keeps space for it. Whoever has it show has
    /// to give that up one day ([`ServerApi::release_media`]).
    ///
    /// [`ServerApi::release_media`]: usir_types::ServerApi::release_media
    pub claim_id: String,
}

impl Media {
    /// Puts the picture in the file at `path` on the account's server,
    /// `used_for` an account or a community: a small one, which tells nothing
    /// of where and when it was taken, and of one that moves the first frame.
    /// The file stays where it is: whoever put it there deletes it.
    ///
    /// # Errors
    ///
    /// - `InvalidInput` when this cannot read it as a picture, and
    ///   [`codes::EMPTY`] when there is nothing in it;
    /// - what the server refuses it with ([`ServerApi::declare_media`]).
    ///
    /// The server keeps nothing of it then. That can take a day when this is
    /// dropped, or when an answer of the server is lost before it has the
    /// picture. Until then each address counts that nothing went to, and an
    /// account has few of those (`max_pending_media_uploads` of Synapse).
    ///
    /// [`codes::EMPTY`]: crate::codes::EMPTY
    /// [`ServerApi::declare_media`]: usir_types::ServerApi::declare_media
    pub async fn upload_avatar(&self, path: &Path, used_for: &MediaUse) -> Result<Avatar> {
        let path = path.to_owned();
        let Packed { bytes, picture } = {
            let _alone = self.places.picture().await;
            blocking(move || pack(open(&path)?).map_err(cannot_be_read)).await?
        };
        let Parts {
            matrix,
            server,
            archive,
            clock,
            ..
        } = &self.parts;
        let _place = self.places.of(Lane::InSight).await;
        let uri = matrix.reserve_media().await?;
        let (size, media_type) = (bytes.len() as u64, picture.kind.media_type());
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            used_for: used_for.clone(),
            size,
            media_type: Some(media_type.to_owned()),
        };
        let now = clock.now();
        let claim = Claim::new(server.declare_media(&declaration).await?, now);
        let file = iter([Ok(bytes.clone())]).boxed();
        let upload = matrix.upload_media(&uri, media_type, size, file);
        let taken = timeout(&**clock, LAST_BYTES, upload).await;
        if let Err(error) = taken.map_err(Into::into).flatten() {
            // The server may have all of it. It hears of this from `run`, or
            // drops it after a day when the archive cannot take that.
            let _ = archive.commit(vec![release(&claim)?]).await;
            return Err(error);
        }
        // This phone is the first one to show it.
        self.keep_avatar(&uri, &bytes).await;
        Ok(Avatar {
            uri,
            claim_id: claim.id,
        })
    }
}

/// The picture in `file` as it goes to the server.
fn pack(file: File) -> io::Result<Packed> {
    let mut bare = Bare::of(BufReader::new(file))?;
    let pixels = unpacked(&mut bare, SIZE).ok_or_else(|| unreadable("a picture that cannot be unpacked"))?;
    pixels.pack(QUALITY)
}
