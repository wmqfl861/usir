// SPDX-License-Identifier: AGPL-3.0-only

//! What a message says, as C1 shows it. The archive has it in the format of
//! C4, which is that of Matrix, as its sender wrote it.

use serde_json::Value;
use usir_types::archive::MessageRecord;

use crate::api::chats::PreviewKind;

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

/// What a message is, in one line, with the beginning of a text or the name of
/// a file.
pub(crate) fn preview(message: &MessageRecord) -> (PreviewKind, Option<String>) {
    if message.recalled_by().is_some() {
        return (PreviewKind::Recalled, None);
    }
    let content = &message.content;
    match content["msgtype"].as_str() {
        Some("m.text") => {
            let text = content["body"].as_str().unwrap_or_default();
            (PreviewKind::Text, Some(text.chars().take(PREVIEW_CHARS).collect()))
        }
        Some("m.image") if is_image(content) => (PreviewKind::Image, None),
        Some("m.audio") if is_voice(content) => (PreviewKind::Voice, None),
        Some("m.video") => (PreviewKind::Video, None),
        Some("m.image" | "m.audio" | "m.file") => (PreviewKind::File, file_name(content)),
        _ => (PreviewKind::Unknown, None),
    }
}

/// Whether the app can show an image, by what its sender says about it: the
/// others are files like any other.
pub(crate) fn is_image(content: &Value) -> bool {
    let info = &content["info"];
    let number = |name: &str| info[name].as_u64().unwrap_or_default();
    info["mimetype"].as_str().is_none_or(|kind| IMAGE_TYPES.contains(&kind))
        && number("size") <= MAX_IMAGE_BYTES
        && number("w").saturating_mul(number("h")) <= MAX_IMAGE_PIXELS
}

/// Whether a sound is a voice message (MSC3245).
pub(crate) fn is_voice(content: &Value) -> bool {
    content.get("org.matrix.msc3245.voice").is_some()
}

/// The name of the file of a message, as its sender gave it, without a path,
/// line breaks and other control characters, and characters that turn the
/// direction of the text. The middle of a long one is left out.
pub(crate) fn file_name(content: &Value) -> Option<String> {
    // With a `filename`, the `body` is what the sender says about the file.
    let name = content["filename"].as_str().or_else(|| content["body"].as_str())?;
    let name = name.rsplit(['/', '\\']).next()?;
    let breaks_or_turns =
        |c| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !breaks_or_turns(*c))
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| shorten(name))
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
    use usir_types::archive::RecalledBy;
    use usir_types::{ConversationId, MessageId, Timestamp, UserId};

    use super::*;

    fn message(content: Value) -> MessageRecord {
        MessageRecord {
            conversation: ConversationId::new("c"),
            id: MessageId::new("m"),
            sender: UserId::new("@a:s"),
            timestamp: Timestamp::from_millis(5),
            event_id: None,
            content,
        }
    }

    fn shown(content: Value) -> (PreviewKind, Option<String>) {
        preview(&message(content))
    }

    #[test]
    fn a_preview_has_the_text_or_the_name_of_the_file() {
        let some = |text: &str| Some(text.to_owned());
        let text = json!({ "msgtype": "m.text", "body": "Hello\nthere" });
        assert_eq!(shown(text.clone()), (PreviewKind::Text, some("Hello\nthere")));
        let long = json!({ "msgtype": "m.text", "body": "你".repeat(5000) });
        assert_eq!(shown(long), (PreviewKind::Text, Some("你".repeat(PREVIEW_CHARS))));
        let file = json!({ "msgtype": "m.file", "body": "Have a look", "filename": "plan.pdf" });
        assert_eq!(shown(file), (PreviewKind::File, some("plan.pdf")));
        let song = json!({ "msgtype": "m.audio", "body": "song.ogg" });
        assert_eq!(shown(song), (PreviewKind::File, some("song.ogg")));
        let voice = json!({ "msgtype": "m.audio", "body": "voice.ogg", "org.matrix.msc3245.voice": {} });
        assert_eq!(shown(voice), (PreviewKind::Voice, None));
        let image = json!({ "msgtype": "m.image", "body": "me.jpg" });
        assert_eq!(shown(image), (PreviewKind::Image, None));
        let video = json!({ "msgtype": "m.video", "body": "me.mp4" });
        assert_eq!(shown(video), (PreviewKind::Video, None));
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
                true => (PreviewKind::Image, None),
                false => (PreviewKind::File, some("me.jpg")),
            };
            assert_eq!(shown(image), expected, "{info}");
        }
        for odd in [json!({ "msgtype": "m.location", "body": "here" }), json!({}), json!(5)] {
            assert_eq!(shown(odd), (PreviewKind::Unknown, None));
        }
        let mut recalled = message(text);
        recalled.recall(RecalledBy::Sender);
        assert_eq!(preview(&recalled), (PreviewKind::Recalled, None));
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
            assert_eq!(shown(content), (PreviewKind::File, name.map(str::to_owned)));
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
            assert_eq!(shown(content), (PreviewKind::File, Some(name)));
        }
    }
}
