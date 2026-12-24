// SPDX-License-Identifier: AGPL-3.0-only

//! What the user has begun to write in a conversation. The archive has it
//! until the app takes it away, or the conversation is deleted.

use serde::{Deserialize, Serialize};
use usir_types::archive::{Archive, Mutation, draft_record};
use usir_types::{ConversationId, UserId, UsirError};

use super::mentions::Entry;
use crate::api::conversation::Draft;

#[derive(Serialize, Deserialize)]
struct Kept {
    text: String,
    /// With the accounts of those whom the text mentions: a handle lasts only
    /// as long as the app runs.
    mentions: Vec<Entry>,
    reply_to: Option<String>,
}

/// The draft in `conversation`. `handle` gives the handle of a member.
pub(crate) async fn read(
    archive: &dyn Archive,
    conversation: &ConversationId,
    handle: impl Fn(&UserId) -> String + Send,
) -> Result<Option<Draft>, UsirError> {
    let (module, key) = draft_record(conversation);
    let record = archive.record(module, &key).await?;
    // One of a newer version may have another form.
    let kept = record.and_then(|record| serde_json::from_slice::<Kept>(&record).ok());
    Ok(kept.map(|kept| Draft {
        text: kept.text,
        mentions: kept.mentions.into_iter().map(|entry| entry.show(&handle)).collect(),
        reply_to: kept.reply_to,
    }))
}

/// Keeps `draft` for `conversation`; `None` takes away the one that is there.
/// `account` says who a member is by their handle.
pub(crate) async fn write(
    archive: &dyn Archive,
    conversation: &ConversationId,
    draft: Option<Draft>,
    account: impl Fn(&str) -> Option<UserId> + Send,
) -> Result<(), UsirError> {
    let value = draft.map(|draft| {
        // Better without a mention than not at all.
        let mentions = draft.mentions.into_iter();
        let mentions = mentions.filter_map(|mention| Entry::of(mention, &account).ok());
        let kept = Kept {
            text: draft.text,
            mentions: mentions.collect(),
            reply_to: draft.reply_to,
        };
        serde_json::to_vec(&kept).map_err(|_| UsirError::internal("a draft that cannot be written"))
    });
    let (module, key) = draft_record(conversation);
    let set = Mutation::SetRecord {
        module: module.to_owned(),
        key,
        value: value.transpose()?,
    };
    archive.commit(vec![set]).await.map(drop)
}

#[cfg(test)]
mod tests {
    use usir_testkit::archive::MemoryArchive;

    use super::*;
    use crate::api::conversation::{Mention, MentionTarget};

    fn handle(user: &UserId) -> String {
        user.as_str().replace('@', "#")
    }

    fn mention(start: u32, target: MentionTarget) -> Mention {
        let end = start + 4;
        Mention { start, end, target }
    }

    fn member(handle: &str) -> MentionTarget {
        MentionTarget::Member {
            member_id: handle.to_owned(),
        }
    }

    #[tokio::test]
    async fn a_draft_is_kept_until_another_takes_its_place() {
        let (archive, here) = (MemoryArchive::new(), ConversationId::new("c"));
        let account = |handle: &str| handle.strip_prefix('#').map(|name| UserId::new(format!("@{name}")));
        let draft = |mentions: Vec<Mention>| Draft {
            text: " @Ada @Ben @all\n".to_owned(),
            mentions,
            reply_to: None,
        };
        let mentions = vec![
            mention(1, member("#ada")),
            // Nobody knows them any more.
            mention(6, member("ben")),
            mention(11, MentionTarget::Everyone),
        ];
        write(&archive, &here, Some(draft(mentions)), account).await.unwrap();
        let mentions = vec![mention(1, member("#ada")), mention(11, MentionTarget::Everyone)];
        let kept = async || read(&archive, &here, handle).await.unwrap();
        assert_eq!(kept().await, Some(draft(mentions)));

        // A form that this version does not know is no draft, and no error.
        let (module, key) = draft_record(&here);
        let set = |value: Option<Vec<u8>>| Mutation::SetRecord {
            module: module.to_owned(),
            key: key.clone(),
            value,
        };
        archive.commit(vec![set(Some(b"{}".to_vec()))]).await.unwrap();
        assert_eq!(kept().await, None);
        let answers = Draft {
            text: String::new(),
            mentions: Vec::new(),
            reply_to: Some("$1".to_owned()),
        };
        write(&archive, &here, Some(answers.clone()), account).await.unwrap();
        assert_eq!(kept().await, Some(answers));
        write(&archive, &here, None, account).await.unwrap();
        assert_eq!(archive.record(module, &key).await.unwrap(), None);
    }
}
