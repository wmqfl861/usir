// SPDX-License-Identifier: AGPL-3.0-only

//! What a message says, between the archive and C1. The archive has it in the
//! format of C4, which is that of Matrix, as its sender wrote it: nothing in
//! there has to be as it should.

use std::collections::BTreeSet;

use serde_json::Value;
use usir_media::{NewFile, VOICE_TYPE};
use usir_types::UsirError;
use usir_types::archive::{Doubt, MessageRecord, RecalledBy, Unreadable};

use crate::api::conversation::{
    self as c1, AttachmentInfo, AttachmentState, Mention, MentionTarget, MessageContent, QuotedMessage, UnprovenReason,
    UnreadableReason, UnvouchedReason,
};
use crate::content::{file_name, is_image, is_voice, preview};

/// How long a text may be, in Unicode scalar values.
const MAX_TEXT_CHARS: usize = 10_000;

/// How many members a text may mention, besides everyone.
const MAX_MENTIONS: usize = 50;

/// What a voice message is loud at most, as Matrix has it (MSC3246).
const LOUDEST: u64 = 1024;

/// How many values of loudness the app gets at most.
const MAX_WAVEFORM: usize = 100;

/// The most pixels that a side of an image has: a JPEG cannot say more.
const LONGEST_SIDE: u32 = 65_535;

/// What `message` says. What the record alone does not tell is left to the
/// caller: whom a text mentions, and where a file is, which is
/// [`AttachmentState::Remote`] here.
pub(crate) fn content(message: &MessageRecord) -> MessageContent {
    if let Some(by) = message.recalled_by() {
        return MessageContent::Recalled { by: by.into() };
    }
    if let Some(why) = message.marks().unreadable {
        return MessageContent::Unreadable { reason: why.into() };
    }
    let said = said(&message.content);
    match unvouched(message) {
        Some(reason) => MessageContent::Unvouched {
            reason,
            text: match said {
                MessageContent::Text { text, .. } => Some(text),
                _ => None,
            },
        },
        None => said,
    }
}

/// Why nobody vouches for who wrote it, if that is so.
pub(crate) fn unvouched(message: &MessageRecord) -> Option<UnvouchedReason> {
    match message.marks().doubt? {
        Doubt::NotEncrypted => Some(UnvouchedReason::NotEncrypted),
        Doubt::UnknownDevice => Some(UnvouchedReason::UnknownDevice),
        Doubt::HandedOver => None,
    }
}

/// Why it is less certain who wrote it, if that is so and the message shows
/// all the same.
pub(crate) fn unproven(message: &MessageRecord) -> Option<UnprovenReason> {
    match message.marks().doubt {
        _ if message.is_from_old_backup() => Some(UnprovenReason::OldBackup),
        Some(Doubt::HandedOver) => Some(UnprovenReason::HandedOver),
        _ => None,
    }
}

fn said(content: &Value) -> MessageContent {
    let info = &content["info"];
    match content["msgtype"].as_str() {
        Some("m.text") => match content["body"].as_str() {
            Some(text) => MessageContent::Text {
                text: text.to_owned(),
                mentions: Vec::new(),
            },
            None => MessageContent::Unreadable {
                reason: UnreadableReason::Damaged,
            },
        },
        Some("m.image") if is_image(content) => {
            let (width, height) = size_of(info).unzip();
            MessageContent::Image {
                file: attachment(content),
                width,
                height,
            }
        }
        Some("m.audio") if is_voice(content) => {
            let audio = &content["org.matrix.msc1767.audio"];
            let duration = info["duration"].as_u64().or_else(|| audio["duration"].as_u64());
            MessageContent::Voice {
                file: attachment(content),
                duration_ms: duration.and_then(|ms| ms.try_into().ok()),
                waveform: waveform(&audio["waveform"]),
            }
        }
        Some("m.image" | "m.audio" | "m.video" | "m.file") => MessageContent::File {
            file: attachment(content),
        },
        _ => MessageContent::Unknown,
    }
}

/// What somebody sends on of a message.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Forwarded {
    Text(String),
    /// Its file, as this.
    File(NewFile),
}

/// What `message` says, for another conversation: without whom it mentions
/// and what it answers, which nobody knows there.
pub(super) fn to_forward(message: &MessageRecord) -> Result<Forwarded, UsirError> {
    match content(message) {
        MessageContent::Text { text, .. } => Ok(Forwarded::Text(text)),
        MessageContent::Image { file, .. } => {
            let (original, name) = (true, file.name);
            Ok(Forwarded::File(NewFile::Image { original, name }))
        }
        // Other phones may not play one of another kind.
        MessageContent::Voice {
            file,
            duration_ms: Some(duration_ms),
            waveform,
        } if file.media_type.as_deref() == Some(VOICE_TYPE) => {
            Ok(Forwarded::File(NewFile::Voice { duration_ms, waveform }))
        }
        MessageContent::Voice { file, .. } | MessageContent::File { file } => {
            let name = file.name.unwrap_or_default();
            Ok(Forwarded::File(NewFile::Other { name }))
        }
        MessageContent::Recalled { .. } => Err(UsirError::not_found("the message was taken back")),
        MessageContent::Unreadable { .. } | MessageContent::Unvouched { .. } | MessageContent::Unknown => {
            Err(UsirError::invalid_input("not a message to send on"))
        }
    }
}

/// The file that belongs to it.
pub(crate) fn file_of(content: &mut MessageContent) -> Option<&mut AttachmentInfo> {
    match content {
        MessageContent::Image { file, .. } | MessageContent::Voice { file, .. } | MessageContent::File { file } => {
            Some(file)
        }
        _ => None,
    }
}

/// What the answer to `message` shows of it.
pub(crate) fn quoted(message: &MessageRecord, sender_name: Option<String>, outgoing: bool) -> QuotedMessage {
    let (kind, text) = preview(message);
    QuotedMessage {
        sender_name,
        outgoing,
        kind,
        text,
    }
}

fn attachment(content: &Value) -> AttachmentInfo {
    let info = &content["info"];
    AttachmentInfo {
        name: file_name(content),
        size: info["size"].as_u64(),
        media_type: info["mimetype"]
            .as_str()
            .filter(|name| is_media_type(name))
            .map(str::to_owned),
        state: AttachmentState::Remote,
    }
}

/// Whether it reads like one (RFC 6838), without parameters.
fn is_media_type(name: &str) -> bool {
    let is_name = |part: &str| {
        let is_known = |c: char| c.is_ascii_alphanumeric() || "!#$&-^_.+".contains(c);
        (1..=127).contains(&part.len()) && part.chars().all(is_known)
    };
    name.split_once('/')
        .is_some_and(|(kind, subtype)| is_name(kind) && is_name(subtype))
}

/// The width and the height of an image, if they make sense.
fn size_of(info: &Value) -> Option<(u32, u32)> {
    let side = |name: &str| {
        let side = info[name].as_u64()?.try_into().ok()?;
        (1..=LONGEST_SIDE).contains(&side).then_some(side)
    };
    Some((side("w")?, side("h")?))
}

/// The loudness over the length from 0 to 100, of what Matrix has from 0 to
/// [`LOUDEST`].
fn waveform(values: &Value) -> Vec<u8> {
    let Some(values) = values.as_array() else {
        return Vec::new();
    };
    let loudness = |value: &Value| {
        let loud = value.as_u64().unwrap_or_default().min(LOUDEST);
        u8::try_from(loud * 100 / LOUDEST).unwrap_or(100)
    };
    // The loudest of those that become one.
    let at_once = values.len().div_ceil(MAX_WAVEFORM).max(1);
    let loudest = |some: &[Value]| some.iter().map(loudness).max().unwrap_or_default();
    values.chunks(at_once).map(loudest).collect()
}

/// A text as it is sent: without the white space around it, and with the
/// mentions where they are in it then.
pub(crate) fn text_to_send(text: &str, mentions: Vec<Mention>) -> Result<(String, Vec<Mention>), UsirError> {
    let refuse = |why| Err(UsirError::invalid_input(why));
    let trimmed = text.trim();
    if !(1..=MAX_TEXT_CHARS).contains(&trimmed.chars().count()) {
        return refuse("a text of 1 to 10,000 characters");
    }
    let before = text.len() - text.trim_start().len();
    let gone = utf16_len(&text[..before]);
    let ends = char_ends(trimmed);
    let mut sent: Vec<Mention> = Vec::with_capacity(mentions.len());
    for mention in mentions {
        let (Some(start), Some(end)) = (mention.start.checked_sub(gone), mention.end.checked_sub(gone)) else {
            return refuse("a mention before the text");
        };
        // A name can end in white space.
        let end = end.min(utf16_len(trimmed));
        let follows = sent.last().is_none_or(|last| last.end <= start);
        if start >= end || !follows || !ends.contains(&start) || !ends.contains(&end) {
            return refuse("mentions one after the other, each of whole characters of the text");
        }
        let target = mention.target;
        sent.push(Mention { start, end, target });
    }
    let members: BTreeSet<_> = sent
        .iter()
        .filter_map(|mention| match &mention.target {
            MentionTarget::Member { member_id } => Some(member_id),
            MentionTarget::Everyone | MentionTarget::Me => None,
        })
        .collect();
    if members.len() > MAX_MENTIONS {
        return refuse("at most 50 members are mentioned");
    }
    Ok((trimmed.to_owned(), sent))
}

/// Where a character of `text` begins or ends, in UTF-16 code units.
pub(crate) fn char_ends(text: &str) -> BTreeSet<u32> {
    let mut end = 0;
    let ends = text.chars().map(|c| {
        end += utf16_len(c.encode_utf8(&mut [0; 4]));
        end
    });
    [0].into_iter().chain(ends).collect()
}

fn utf16_len(text: &str) -> u32 {
    text.encode_utf16().count().try_into().unwrap_or(u32::MAX)
}

impl From<RecalledBy> for c1::RecalledBy {
    fn from(by: RecalledBy) -> Self {
        match by {
            RecalledBy::Sender => Self::Sender,
            RecalledBy::Admin => Self::Admin,
            RecalledBy::Operator => Self::Operator,
        }
    }
}

impl From<Unreadable> for UnreadableReason {
    fn from(why: Unreadable) -> Self {
        match why {
            Unreadable::KeyMissing => Self::KeyMissing,
            Unreadable::Damaged => Self::Damaged,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use usir_types::archive::Marks;
    use usir_types::error::codes;
    use usir_types::{ConversationId, MessageId, Timestamp, UserId};

    use super::*;
    use crate::api::chats::PreviewKind;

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

    fn shown(value: Value) -> MessageContent {
        content(&message(value))
    }

    fn file(name: &str) -> AttachmentInfo {
        AttachmentInfo {
            name: Some(name.to_owned()),
            size: None,
            media_type: None,
            state: AttachmentState::Remote,
        }
    }

    #[test]
    fn a_text_shows_as_it_is() {
        let text = shown(json!({ "msgtype": "m.text", "body": " <b>Hi</b>\n", "formatted_body": "<b>Hi</b>" }));
        let expected = MessageContent::Text {
            text: " <b>Hi</b>\n".to_owned(),
            mentions: Vec::new(),
        };
        assert_eq!(text, expected);
        let damaged = MessageContent::Unreadable {
            reason: UnreadableReason::Damaged,
        };
        assert_eq!(shown(json!({ "msgtype": "m.text", "body": 5 })), damaged);
        assert_eq!(shown(json!({ "msgtype": "m.text" })), damaged);
        for odd in [json!({ "msgtype": "m.poll", "body": "?" }), json!({}), json!(null)] {
            assert_eq!(shown(odd), MessageContent::Unknown);
        }
    }

    #[test]
    fn only_what_a_message_says_goes_on() {
        let text = to_forward(&message(json!({
            "msgtype": "m.text",
            "body": "@Ada Hi",
            "m.mentions": { "user_ids": ["@ada:s"] },
            "org.usir.mentions": { "v": 1, "places": [{ "start": 0, "end": 4, "user_id": "@ada:s" }] },
            "m.relates_to": { "m.in_reply_to": { "event_id": "$1" } },
        })));
        assert_eq!(text.unwrap(), Forwarded::Text("@Ada Hi".to_owned()));

        let refusal = |message: &MessageRecord| to_forward(message).unwrap_err().code;
        let mut recalled = message(json!({ "msgtype": "m.text", "body": "Hi" }));
        recalled.recall(RecalledBy::Sender);
        assert_eq!(refusal(&recalled), codes::NOT_FOUND);
        let mut unvouched = message(json!({ "msgtype": "m.text", "body": "Hi" }));
        assert!(unvouched.set_marks(&Marks {
            doubt: Some(Doubt::NotEncrypted),
            ..Marks::default()
        }));
        for odd in [unvouched, message(json!({ "msgtype": "m.text" })), message(json!({}))] {
            assert_eq!(refusal(&odd), codes::INVALID_INPUT);
        }
    }

    #[test]
    fn a_file_goes_on_as_what_it_is() {
        let other = |name: &str| NewFile::Other { name: name.to_owned() };
        let voice = |kind: &str, info: Value| {
            let audio = json!({ "waveform": [0, 1024, 512] });
            let content = json!({
                "msgtype": "m.audio",
                "body": format!("voice.{kind}"),
                "url": "mxc://s/a",
                "info": info,
                "org.matrix.msc1767.audio": audio,
                "org.matrix.msc3245.voice": {},
            });
            message(content)
        };
        for (message, expected) in [
            (
                message(json!({ "msgtype": "m.image", "body": "camp.jpg", "url": "mxc://s/a" })),
                NewFile::Image {
                    original: true,
                    name: Some("camp.jpg".to_owned()),
                },
            ),
            (
                voice("m4a", json!({ "mimetype": "audio/mp4", "duration": 1500 })),
                NewFile::Voice {
                    duration_ms: 1500,
                    waveform: vec![0, 100, 50],
                },
            ),
            // Nobody knows whether every phone plays these.
            (
                voice("ogg", json!({ "mimetype": "audio/ogg", "duration": 1500 })),
                other("voice.ogg"),
            ),
            (voice("m4a", json!({ "mimetype": "audio/mp4" })), other("voice.m4a")),
            (
                message(
                    json!({ "msgtype": "m.file", "body": "Read this", "filename": "plan.pdf", "url": "mxc://s/a" }),
                ),
                other("plan.pdf"),
            ),
            (message(json!({ "msgtype": "m.file", "url": "mxc://s/a" })), other("")),
        ] {
            assert_eq!(to_forward(&message).unwrap(), Forwarded::File(expected));
        }
    }

    #[test]
    fn a_message_that_was_taken_back_says_only_by_whom() {
        for (by, shown) in [
            (RecalledBy::Sender, c1::RecalledBy::Sender),
            (RecalledBy::Admin, c1::RecalledBy::Admin),
            (RecalledBy::Operator, c1::RecalledBy::Operator),
        ] {
            let mut recalled = message(json!({ "msgtype": "m.text", "body": "Hi" }));
            recalled.recall(by);
            assert_eq!(content(&recalled), MessageContent::Recalled { by: shown });
            let quoted = quoted(&recalled, Some("Ada".to_owned()), false);
            assert_eq!((quoted.kind, quoted.text), (PreviewKind::Recalled, None));
        }
        // Nobody else can say so.
        let pretends = json!({ "msgtype": "m.text", "body": "Hi", "org.usir.recalled": "operator" });
        assert!(matches!(shown(pretends), MessageContent::Text { .. }));
    }

    #[test]
    fn a_file_says_what_its_sender_said_of_it() {
        let info = json!({ "size": 1_234_567_u64, "mimetype": "application/pdf" });
        let pdf = shown(json!({ "msgtype": "m.file", "body": "Read this", "filename": "a/plan.pdf", "info": info }));
        let expected = AttachmentInfo {
            size: Some(1_234_567),
            media_type: Some("application/pdf".to_owned()),
            ..file("plan.pdf")
        };
        assert_eq!(pdf, MessageContent::File { file: expected });
        for kind in ["m.video", "m.audio"] {
            let other = shown(json!({ "msgtype": kind, "body": "a.bin", "info": { "size": -1, "mimetype": "a b/c" } }));
            assert_eq!(other, MessageContent::File { file: file("a.bin") });
        }
        for (name, is_one) in [
            ("image/svg+xml", true),
            (
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                true,
            ),
            ("text/plain; charset=utf-8", false),
            ("text", false),
            ("/", false),
            ("a/b/c", false),
        ] {
            assert_eq!(is_media_type(name), is_one, "{name}");
        }
    }

    #[test]
    fn an_image_has_a_size_that_makes_sense_or_none() {
        for (info, size) in [
            (json!({ "w": 640, "h": 480 }), Some((640, 480))),
            (json!({ "w": 640 }), None),
            (json!({ "w": 0, "h": 480 }), None),
            (json!({ "w": 1, "h": 70_000 }), None),
            (json!({ "w": "640", "h": 1.5 }), None),
            (json!(null), None),
        ] {
            let (width, height) = size.unzip();
            let expected = MessageContent::Image {
                file: file("me.jpg"),
                width,
                height,
            };
            let image = shown(json!({ "msgtype": "m.image", "body": "me.jpg", "info": info }));
            assert_eq!(image, expected, "{info}");
        }
        let huge = json!({ "msgtype": "m.image", "body": "me.jpg", "info": { "w": 30_000, "h": 30_000 } });
        let expected = MessageContent::File { file: file("me.jpg") };
        assert_eq!(shown(huge), expected);
    }

    #[test]
    fn a_voice_message_has_its_length_and_its_loudness() {
        let voice = |info: Value, audio: Value| {
            let content = json!({
                "msgtype": "m.audio",
                "body": "voice.m4a",
                "info": info,
                "org.matrix.msc1767.audio": audio,
                "org.matrix.msc3245.voice": {},
            });
            match shown(content) {
                MessageContent::Voice {
                    duration_ms, waveform, ..
                } => (duration_ms, waveform),
                other => panic!("{other:?}"),
            }
        };
        let audio = json!({ "duration": 7, "waveform": [0, 512, 1024, 2000, u64::MAX, -3, "x"] });
        assert_eq!(
            voice(json!({ "duration": 1500 }), audio.clone()),
            (Some(1500), vec![0, 50, 100, 100, 100, 0, 0])
        );
        assert_eq!(voice(json!({}), audio).0, Some(7));
        assert_eq!(voice(json!({ "duration": u64::MAX }), json!(null)), (None, Vec::new()));
        // Of many each value stands for a few.
        let many: Vec<u32> = (0..1000).collect();
        let (_, waveform) = voice(json!({}), json!({ "waveform": many }));
        assert_eq!(waveform.len(), 100);
        assert_eq!((waveform[0], waveform[50], waveform[99]), (0, 49, 97));
        let (_, waveform) = voice(json!({}), json!({ "waveform": vec![1024; 101] }));
        assert_eq!(waveform, [100; 51]);
    }

    fn mention(start: u32, end: u32, who: &str) -> Mention {
        let target = MentionTarget::Member {
            member_id: who.to_owned(),
        };
        Mention { start, end, target }
    }

    #[test]
    fn a_text_goes_without_the_white_space_around_it() {
        let sent = |text: &str, mentions: &[Mention]| text_to_send(text, mentions.to_vec());
        assert_eq!(sent(" Hi\n there \n", &[]).unwrap(), ("Hi\n there".to_owned(), vec![]));
        // An emoji is two code units, as in Dart.
        let (text, mentions) = sent("\n 👍 @小波 @Ada ", &[mention(5, 8, "b"), mention(9, 14, "a")]).unwrap();
        assert_eq!(text, "👍 @小波 @Ada");
        assert_eq!(mentions, [mention(3, 6, "b"), mention(7, 11, "a")]);

        let refused = |text: &str, mentions: &[Mention]| {
            assert_eq!(
                sent(text, mentions).unwrap_err().kind,
                usir_types::ErrorKind::InvalidInput,
                "{text} {mentions:?}"
            );
        };
        refused(" \n\u{3000}", &[]);
        assert!(sent(&"👍".repeat(10_000), &[]).is_ok());
        refused(&"a".repeat(10_001), &[]);
        refused(" @a", &[mention(0, 3, "a")]);
        refused("@a", &[mention(1, 1, "a")]);
        refused("@a", &[mention(2, 5, "a")]);
        refused("👍@a", &[mention(1, 4, "a")]);
        refused("@a👍", &[mention(0, 3, "a")]);
        refused("@a@b", &[mention(0, 3, "a"), mention(2, 4, "b")]);
        refused("@a@b", &[mention(2, 4, "b"), mention(0, 2, "a")]);
    }

    #[test]
    fn a_text_mentions_50_members_at_most() {
        let text = "@a".repeat(120);
        let mentions = |count: u32, members: u32| -> Vec<Mention> {
            let one = |n: u32| mention(2 * n, 2 * n + 2, &(n % members).to_string());
            (0..count).map(one).collect()
        };
        assert!(text_to_send(&text, mentions(120, 50)).is_ok());
        assert!(text_to_send(&text, mentions(51, 51)).is_err());
        let mut everyone = mentions(51, 50);
        everyone[50].target = MentionTarget::Everyone;
        assert!(text_to_send(&text, everyone).is_ok());
    }
}
