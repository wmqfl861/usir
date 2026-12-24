// SPDX-License-Identifier: AGPL-3.0-only

//! What a message says, as C1 shows it ([`usir_core::content`]).

use usir_core::content::Preview;
pub(crate) use usir_core::content::file_name;
pub(crate) use usir_media::content::{is_image, is_voice};
use usir_types::archive::MessageRecord;

use crate::api::chats::PreviewKind;

/// What a message is, in one line, with the beginning of a text or the name of
/// a file.
pub(crate) fn preview(message: &MessageRecord) -> (PreviewKind, Option<String>) {
    if message.recalled_by().is_some() {
        return (PreviewKind::Recalled, None);
    }
    match Preview::of(&message.content) {
        Preview::Text(text) => (PreviewKind::Text, Some(text)),
        Preview::Image => (PreviewKind::Image, None),
        Preview::Voice => (PreviewKind::Voice, None),
        Preview::Video => (PreviewKind::Video, None),
        Preview::File(name) => (PreviewKind::File, name),
        Preview::Unknown => (PreviewKind::Unknown, None),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use usir_types::archive::RecalledBy;
    use usir_types::{ConversationId, MessageId, Timestamp, UserId};

    use super::*;

    #[test]
    fn a_message_that_was_taken_back_says_only_that() {
        let mut message = MessageRecord {
            conversation: ConversationId::new("c"),
            id: MessageId::new("m"),
            sender: UserId::new("@a:s"),
            timestamp: Timestamp::from_millis(5),
            event_id: None,
            content: json!({ "msgtype": "m.text", "body": "Hello" }),
        };
        assert_eq!(preview(&message), (PreviewKind::Text, Some("Hello".to_owned())));
        message.recall(RecalledBy::Sender);
        assert_eq!(preview(&message), (PreviewKind::Recalled, None));
    }
}
