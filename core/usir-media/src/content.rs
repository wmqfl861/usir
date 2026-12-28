// SPDX-License-Identifier: AGPL-3.0-only

//! What the content of a message says about its files. It is in the format of
//! Matrix, as its sender wrote it: nothing in there has to be as it should.

use serde_json::Value;
use usir_types::content::is_shown_image;
pub use usir_types::content::{MAX_IMAGE_PIXELS, MAX_SHOWN_BYTES, SaidFile, files_of, is_image, is_voice, role_of};
use usir_types::media::MediaUri;

use crate::cipher::Secret;

/// A file on a server, as a message tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFile {
    /// Its address.
    pub uri: MediaUri,
    /// How to read it; `None` for one that is not encrypted.
    pub secret: Option<Secret>,
    /// How many bytes it has, as the sender says.
    pub size: Option<u64>,
}

/// The file of a message, if it says where on a server that is.
pub fn file_of(content: &Value) -> Option<RemoteFile> {
    role_of(content)?;
    remote(content, ["url", "file"], &content["info"]["size"])
}

/// The small version of the image of a message, if there is one on a server.
pub fn small_of(content: &Value) -> Option<RemoteFile> {
    let info = &content["info"];
    let size = &info["thumbnail_info"]["size"];
    is_shown_image(content).then(|| remote(info, ["thumbnail_url", "thumbnail_file"], size))?
}

/// The file that `says` has the address of in the first of these fields, or
/// all about in the second one if it is encrypted.
fn remote(says: &Value, [open, encrypted]: [&str; 2], size: &Value) -> Option<RemoteFile> {
    let (uri, secret) = match &says[encrypted] {
        Value::Null => (&says[open], None),
        file => (&file["url"], Some(Secret::read(file)?)),
    };
    Some(RemoteFile {
        uri: MediaUri::parse(uri.as_str()?)?,
        secret,
        size: size.as_u64(),
    })
}
