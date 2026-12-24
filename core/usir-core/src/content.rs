// SPDX-License-Identifier: AGPL-3.0-only

//! What a message says, for a line in a list or a notification. The archive
//! has it in the format of C4, which is that of Matrix, as its sender wrote
//! it.

use serde_json::Value;
use usir_types::UserId;

/// Whom a message mentions, for whatever notifies them.
pub const MENTIONS: &str = "m.mentions";

/// How many characters of a text a preview has. A line shows fewer.
const PREVIEW_CHARS: usize = 200;

/// How long the name of a file is at most, in bytes: the file systems of the
/// phones take no longer one.
const MAX_NAME: usize = 255;

/// How long an ending is at most that says what kind of file it is.
const MAX_ENDING: usize = 20;

/// The kinds of images that the app shows.
const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/webp", "image/gif"];

/// How large an image to show is at most. The app has all of it in memory.
const MAX_IMAGE_BYTES: u64 = 50 << 20;

/// How many pixels it has at most. Some have to be unpacked whole before a
/// part of one or a smaller one can be shown.
const MAX_IMAGE_PIXELS: u64 = 110_000_000;

/// What a message is, in one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// A text, and how it begins.
    Text(String),
    /// A picture that the app shows.
    Image,
    /// A voice message.
    Voice,
    /// A film.
    Video,
    /// Any other file, and its name if it has one ([`file_name`]).
    File(Option<String>),
    /// Something that this version of the app does not know.
    Unknown,
}

impl Preview {
    /// What `content` is, that of a message which nobody has taken back.
    pub fn of(content: &Value) -> Self {
        match content["msgtype"].as_str() {
            Some("m.text") => {
                let text = content["body"].as_str().unwrap_or_default();
                Self::Text(text.chars().take(PREVIEW_CHARS).collect())
            }
            Some("m.image") if is_image(content) => Self::Image,
            Some("m.audio") if is_voice(content) => Self::Voice,
            Some("m.video") => Self::Video,
            Some("m.image" | "m.audio" | "m.file") => Self::File(file_name(content)),
            _ => Self::Unknown,
        }
    }
}

/// Whether a message mentions `user` by name.
pub fn names(content: &Value, user: &UserId) -> bool {
    let users = content[MENTIONS]["user_ids"].as_array();
    users.is_some_and(|users| users.iter().any(|named| named.as_str() == Some(user.as_str())))
}

/// Whether a message mentions everyone. Only one of the owner or an admin
/// does, whatever others write.
pub fn names_everyone(content: &Value) -> bool {
    content[MENTIONS]["room"] == true
}

/// Whether the app can show an image, by what its sender says about it: the
/// others are files like any other.
pub fn is_image(content: &Value) -> bool {
    let info = &content["info"];
    let number = |name: &str| info[name].as_u64().unwrap_or_default();
    info["mimetype"].as_str().is_none_or(|kind| IMAGE_TYPES.contains(&kind))
        && number("size") <= MAX_IMAGE_BYTES
        && number("w").saturating_mul(number("h")) <= MAX_IMAGE_PIXELS
}

/// Whether a sound is a voice message (MSC3245).
pub fn is_voice(content: &Value) -> bool {
    content.get("org.matrix.msc3245.voice").is_some()
}

/// The name of the file of a message, as its sender gave it, without a path
/// and what [`clean_name`] takes out. The middle of a long one is left out.
pub fn file_name(content: &Value) -> Option<String> {
    // With a `filename`, the `body` is what the sender says about the file.
    let name = content["filename"].as_str().or_else(|| content["body"].as_str())?;
    clean_name(name.rsplit(['/', '\\']).next()?).map(|name| shorten(&name))
}

/// `name` without line breaks and other control characters, and without
/// characters that turn the direction of the text, so that it changes nothing
/// of what stands beside it. `None` when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let breaks_or_turns =
        |c| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !breaks_or_turns(*c))
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn shorten(name: &str) -> String {
    if name.len() <= MAX_NAME {
        return name.to_owned();
    }
    let ending = name.rfind('.').map(|dot| &name[dot..]);
    let ending = ending.filter(|ending| ending.len() <= MAX_ENDING).unwrap_or_default();
    let begins = name.floor_char_boundary(MAX_NAME - "…".len() - ending.len());
    format!("{}…{ending}", &name[..begins])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn file(name: &str) -> Preview {
        Preview::File(Some(name.to_owned()))
    }

    #[test]
    fn a_preview_has_the_text_or_the_name_of_the_file() {
        for (content, expected) in [
            (
                json!({ "msgtype": "m.text", "body": "Hello\nthere" }),
                Preview::Text("Hello\nthere".into()),
            ),
            (
                json!({ "msgtype": "m.text", "body": "你".repeat(5000) }),
                Preview::Text("你".repeat(PREVIEW_CHARS)),
            ),
            (
                json!({ "msgtype": "m.file", "body": "Have a look", "filename": "plan.pdf" }),
                file("plan.pdf"),
            ),
            (json!({ "msgtype": "m.audio", "body": "song.ogg" }), file("song.ogg")),
            (
                json!({ "msgtype": "m.audio", "body": "voice.ogg", "org.matrix.msc3245.voice": {} }),
                Preview::Voice,
            ),
            (json!({ "msgtype": "m.image", "body": "me.jpg" }), Preview::Image),
            (json!({ "msgtype": "m.video", "body": "me.mp4" }), Preview::Video),
            (json!({ "msgtype": "m.location", "body": "here" }), Preview::Unknown),
            (json!({}), Preview::Unknown),
            (json!(5), Preview::Unknown),
        ] {
            assert_eq!(Preview::of(&content), expected, "{content}");
        }
        for (info, is_shown) in [
            (
                json!({ "w": 12000, "h": 9000, "size": 30_000_000, "mimetype": "image/jpeg" }),
                true,
            ),
            (json!({ "w": 12000, "h": 12000 }), false),
            (json!({ "w": u64::MAX, "h": 2 }), false),
            (json!({ "size": 60_000_000 }), false),
            (json!({ "mimetype": "image/svg+xml" }), false),
        ] {
            let image = json!({ "msgtype": "m.image", "body": "me.jpg", "info": info });
            let expected = match is_shown {
                true => Preview::Image,
                false => file("me.jpg"),
            };
            assert_eq!(Preview::of(&image), expected, "{info}");
        }
    }

    #[test]
    fn the_name_of_a_file_does_not_pretend_to_be_another_one() {
        for (given, name) in [
            ("../../etc/passwd", Some("passwd")),
            ("C:\\Users\\me\\plan.pdf", Some("plan.pdf")),
            ("invoice\u{202e}fdp.exe", Some("invoicefdp.exe")),
            ("a\nb\u{0}\u{2028}\u{2029}.txt ", Some("ab.txt")),
            ("年终总结.docx", Some("年终总结.docx")),
            ("folder/", None),
            ("\u{2066}\u{2069}", None),
        ] {
            let content = json!({ "msgtype": "m.file", "body": given });
            assert_eq!(Preview::of(&content), Preview::File(name.map(str::to_owned)));
        }
    }

    #[test]
    fn a_long_name_of_a_file_keeps_its_beginning_and_its_ending() {
        for (given, name) in [
            (format!("{}.pdf", "a".repeat(251)), format!("{}.pdf", "a".repeat(251))),
            (format!("{}.pdf", "a".repeat(252)), format!("{}….pdf", "a".repeat(248))),
            // A character of three bytes is there whole or not at all.
            (
                format!("{}.pdf", "年".repeat(9000)),
                format!("{}….pdf", "年".repeat(82)),
            ),
            (
                format!("{}.{}", "a".repeat(9), "b".repeat(300)),
                format!("{}.{}…", "a".repeat(9), "b".repeat(242)),
            ),
            ("a".repeat(300), format!("{}…", "a".repeat(252))),
        ] {
            assert!(name.len() <= MAX_NAME);
            let content = json!({ "msgtype": "m.file", "body": given });
            assert_eq!(Preview::of(&content), Preview::File(Some(name)));
        }
    }
}
