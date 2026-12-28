// SPDX-License-Identifier: AGPL-3.0-only

//! What the content of a message says about its files. It is in the format of
//! Matrix, as its sender wrote it: nothing in there has to be as it should.

use serde_json::Value;
use usir_types::archive::FileRole;
use usir_types::media::MediaUri;

use crate::cipher::{Secret, sha256};
use crate::here::MAX_SMALL_BYTES;

/// How large an image or a voice message is at most, in bytes. The app has all
/// of it in memory.
pub const MAX_SHOWN_BYTES: u64 = 50 << 20;

/// How many pixels it has at most. Some have to be unpacked whole before a
/// part of one or a smaller one can be shown.
pub const MAX_IMAGE_PIXELS: u64 = 110_000_000;

/// The field with the SHA-256 of a file, before it is encrypted for a server.
/// It is among what the message says about the file.
pub(crate) const SHA256: &str = "org.usir.sha256";

/// The kinds of images that the app shows.
const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/gif"];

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

/// A file that a message has, wherever it is, as its sender says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaidFile {
    /// What it is to the message.
    pub role: FileRole,
    /// How many bytes it has.
    pub size: u64,
    /// Their SHA-256, before they are encrypted for a server.
    pub sha256: [u8; 32],
}

/// The files that a message says it has: its own one first, and then the small
/// version of its image. It need not say where they are, so this is for those
/// that come from the other phone itself: one of which it does not say how
/// large it is, or how one knows it, is left out.
pub fn files_of(content: &Value) -> Vec<SaidFile> {
    let said = |role, info: &Value| {
        Some(SaidFile {
            role,
            size: info["size"].as_u64()?,
            sha256: sha256(&info[SHA256])?,
        })
    };
    let info = &content["info"];
    let own = role_of(content).and_then(|role| said(role, info));
    let small = said(FileRole::Small, &info["thumbnail_info"]);
    let small = small.filter(|small| is_shown_image(content) && small.size <= MAX_SMALL_BYTES);
    own.into_iter().chain(small).collect()
}

/// What the file of a message is to it; `None` for a message without one.
pub fn role_of(content: &Value) -> Option<FileRole> {
    match content["msgtype"].as_str()? {
        "m.image" | "m.video" => Some(FileRole::Picture),
        "m.audio" if is_voice(content) => Some(FileRole::Voice),
        "m.audio" | "m.file" => Some(FileRole::Document),
        _ => None,
    }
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

/// Whether the file of a message is an image, and one that the app can show.
pub(crate) fn is_shown_image(content: &Value) -> bool {
    content["msgtype"] == "m.image" && is_image(content)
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

/// Whether the app can show an image, by what its sender says about it: the
/// others are files like any other.
pub fn is_image(content: &Value) -> bool {
    let info = &content["info"];
    let side = |name: &str| info[name].as_u64().unwrap_or_default();
    info["mimetype"].as_str().is_none_or(|kind| IMAGE_TYPES.contains(&kind))
        && fits_in_memory(info)
        && side("w").saturating_mul(side("h")) <= MAX_IMAGE_PIXELS
}

/// Whether a sound is a voice message (MSC3245).
pub fn is_voice(content: &Value) -> bool {
    content.get("org.matrix.msc3245.voice").is_some() && fits_in_memory(&content["info"])
}

fn fits_in_memory(info: &Value) -> bool {
    info["size"].as_u64().is_none_or(|size| size <= MAX_SHOWN_BYTES)
}
