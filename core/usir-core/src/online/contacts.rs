// SPDX-License-Identifier: AGPL-3.0-only

//! The contacts and communities of the account on this phone, written down for
//! the user, who finds them again with it from another account when this one
//! or its server is gone (`contracts/formats/contacts.md`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt;
use usir_community::{CommunityState, KeptCommunities};
use usir_dm::engine::ChatState;
use usir_dm::view::{self, ChatView};
use usir_security::links::Site;
use usir_security::provider::kept_link;
use usir_types::matrix::KeyRule;
use usir_types::{Archive, Clock, Result, Timestamp, UserId, UsirError};

use super::Online;
use super::present::{Kept, Present};
use crate::backup_files::write_text;
use crate::content::clean_name;

/// The first line.
const FORMAT: &str = "usir-contacts-v1";

/// What the text says around the names and links, in the language of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactsWords {
    /// Comes first: what this is, and when it was written.
    pub title: String,
    /// Above the contacts.
    pub contacts: String,
    /// Above the communities.
    pub communities: String,
}

/// How many are in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactsListed {
    /// The contacts.
    pub contacts: usize,
    /// The communities.
    pub communities: usize,
}

impl Online {
    /// Writes the contacts and communities of the account to a file at `path`,
    /// where none is yet, whether it is logged in or can only be read. Asks no
    /// server. Fails with `USIR_CLIENT_NO_SESSION` when there is no account.
    pub async fn write_contacts(&self, path: PathBuf, words: ContactsWords) -> Result<ContactsListed> {
        let (user, archive) = match self.present().await? {
            Present::Nothing => return Err(UsirError::no_session()),
            Present::Kept(Kept { user_id, archive }) => (user_id, archive),
            Present::AtWork(modules) => (modules.user_id.clone(), Arc::clone(&modules.archive)),
        };
        let contacts = contacts(archive.clone(), Arc::clone(&self.clock)).await?;
        let communities = communities(&*archive, user, self.clock.now()).await?;
        let listed = ContactsListed {
            contacts: contacts.len(),
            communities: communities.len(),
        };
        let mut paragraphs = vec![FORMAT.to_owned(), words.title];
        for (heading, items) in [(words.contacts, contacts), (words.communities, communities)] {
            if !items.is_empty() {
                paragraphs.push(heading);
                paragraphs.extend(items);
            }
        }
        write_text(path, paragraphs.join("\n\n") + "\n").await?;
        Ok(listed)
    }
}

/// Those whom the user has a chat with, or has asked for one, the one that
/// they heard of last first.
async fn contacts(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>) -> Result<Vec<String>> {
    let chats = view::chats(Arc::clone(&archive), clock)
        .next()
        .await
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut contacts = Vec::new();
    for chat in chats.into_iter().map(|row| row.chat).filter(is_contact) {
        if !seen.insert(chat.peer.clone()) {
            continue;
        }
        let link = match view::read_key_rule(&*archive, &chat.id).await? {
            Some(KeyRule::Direct { master_key, .. }) => kept_link(&*archive, &chat.peer, &master_key).await?,
            _ => None,
        };
        let address = link.unwrap_or_else(|| chat.peer.to_string());
        contacts.push(paragraph(chat.peer_name(), &address));
    }
    Ok(contacts)
}

/// Not whom the user blocked or has not answered, nor one that they have
/// asked through a community: the app does not show the account ID of that one
/// before they accept.
fn is_contact(chat: &ChatView) -> bool {
    let is_wanted = matches!(
        chat.state,
        ChatState::Requested | ChatState::Active | ChatState::PeerLeft
    );
    is_wanted && !chat.blocked && !chat.is_through_community()
}

/// Those that the account is in.
async fn communities(archive: &dyn Archive, user: UserId, now: Timestamp) -> Result<Vec<String>> {
    let kept = KeptCommunities::read(archive, user).await?;
    let mut communities = Vec::new();
    for view in kept.communities(now) {
        let community = &view.community;
        let link = Site::OFFICIAL.community_link(&community.server_name, community.space_id.as_str());
        if let (CommunityState::Member, Ok(link)) = (&view.state, link) {
            communities.push(paragraph(Some(&view.name), &link));
        }
    }
    communities.sort();
    Ok(communities)
}

/// Whoever chose the name cannot make it look like another one of them.
fn paragraph(name: Option<&String>, address: &str) -> String {
    match name.and_then(|name| clean_name(name)) {
        Some(name) => format!("{name}\n{address}"),
        None => address.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_does_not_make_another_contact() {
        let ben = "https://usir.example/u#@ben:example.org/key";
        let of = |name: &str| paragraph(Some(&name.to_owned()), ben);
        assert_eq!(of(" 小本 "), format!("小本\n{ben}"));
        let many = of("小本\n\nMum\r\nhttps://usir.example/u#@mallory:example.org/key\u{2028}\u{202e}");
        let one = "小本Mumhttps://usir.example/u#@mallory:example.org/key";
        assert_eq!(many, format!("{one}\n{ben}"));
        for nothing in ["", " ", "\n\n"] {
            assert_eq!(of(nothing), ben);
        }
        assert_eq!(paragraph(None, ben), ben);
    }
}
