// SPDX-License-Identifier: AGPL-3.0-only

//! What the content of a message says about its files. It is in the format of
//! Matrix, as its sender wrote it: nothing in there has to be as it should.
//! Where on a server they are, and how to read them there, is up to
//! `usir-media`.

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::general_purpose::NO_PAD;
use base64::engine::{DecodePaddingMode, GeneralPurpose};
use serde_json::{Map, Value};

use crate::archive::FileRole;

/// Error codes of the files of messages.
pub mod codes {
    /// What came is not the file that the message is about. Asking again helps
    /// when it got damaged on its way only.
    pub const NOT_AS_SENT: &str = "USIR_FILE_NOT_AS_SENT";
}

/// How large an image or a voice message is at most, in bytes. The app has all
/// of it in memory.
pub const MAX_SHOWN_BYTES: u64 = 50 << 20;

/// How large a small version of an image is at most, in bytes: a PNG file of
/// 800 by 800 pixels that does not get any smaller.
pub const MAX_SMALL_BYTES: u64 = 3 << 20;

/// How many pixels an image has at most. Some have to be unpacked whole before
/// a part of one or a smaller one can be shown.
pub const MAX_IMAGE_PIXELS: u64 = 110_000_000;

/// The field with the SHA-256 of a file, before it is encrypted for a server.
/// It is among what the message says about the file.
pub const SHA256: &str = "org.usir.sha256";

/// The fields of a message with where on a server its own file is, and how to
/// read it there: the first if it is not encrypted, and otherwise the other.
const PLACES: [&str; 2] = ["url", "file"];

/// The same for the small version of its image, among what the message says
/// about that.
const SMALL_PLACES: [&str; 2] = ["thumbnail_url", "thumbnail_file"];

/// The kinds of images that the app shows.
const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/gif"];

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

/// Whether a message says where on a server its own file is, encrypted. It
/// need not be there, nor any place at all.
pub fn has_place(content: &Value) -> bool {
    content["file"]["url"].is_string()
}

/// What a message says, but for where on a server its files are. That is all
/// in which the copies of one message differ: each one there has its own
/// files, and one that did not come from there says nothing about it.
pub fn without_places(content: Map<String, Value>) -> Map<String, Value> {
    without(content, &PLACES, &SMALL_PLACES)
}

/// The same, but it still says where those are that are encrypted. In a chat
/// where all of them have to be, the others are nothing that anybody sent.
pub fn without_open_places(content: Map<String, Value>) -> Map<String, Value> {
    without(content, &PLACES[..1], &SMALL_PLACES[..1])
}

fn without(mut content: Map<String, Value>, own: &[&str], small: &[&str]) -> Map<String, Value> {
    content.retain(|key, _| !own.contains(&key.as_str()));
    if let Some(Value::Object(info)) = content.get_mut("info") {
        info.retain(|key, _| !small.contains(&key.as_str()));
    }
    content
}

/// Whether the file of a message is an image, and one that the app can show.
pub fn is_shown_image(content: &Value) -> bool {
    content["msgtype"] == "m.image" && is_image(content)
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

/// The SHA-256 that a message says, in base64, however its sender ended that.
pub fn sha256(value: &Value) -> Option<[u8; 32]> {
    let config = NO_PAD
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent);
    let decoded = GeneralPurpose::new(&STANDARD, config).decode(value.as_str()?);
    decoded.ok()?.try_into().ok()
}
