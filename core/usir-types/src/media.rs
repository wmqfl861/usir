// SPDX-License-Identifier: AGPL-3.0-only

//! Files on homeservers: their addresses, what an account says that its own
//! are for, and their bytes on the way.
//!
//! Whatever an account puts on its server, a file in a message or the picture
//! of somebody, goes there in four steps (docs/adr/0038):
//!
//! 1. [`MatrixGateway::reserve_media`] gives an address;
//! 2. [`ServerApi::declare_media`] says what will be there and how large it
//!    is. Here the server checks its limits, and sets the space aside;
//! 3. [`MatrixGateway::upload_media`] takes the file there;
//! 4. [`ServerApi::confirm_media`] says which event shows it, once that is
//!    sent. What nobody confirms within a day the server deletes.
//!
//! [`ServerApi::release_media`] gives up what no event shows (any more).
//!
//! [`MatrixGateway::reserve_media`]: crate::MatrixGateway::reserve_media
//! [`MatrixGateway::upload_media`]: crate::MatrixGateway::upload_media
//! [`ServerApi::declare_media`]: crate::ServerApi::declare_media
//! [`ServerApi::confirm_media`]: crate::ServerApi::confirm_media
//! [`ServerApi::release_media`]: crate::ServerApi::release_media

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::archive::Mutation;
use crate::{CommunityRef, ConversationId, EventId, MessageId, Result, RoomId};

const SCHEME: &str = "mxc://";

/// The most bytes of an address.
const MAX_BYTES: usize = 255;

/// The address of a file on a homeserver: `mxc://<server>/<ID>`.
///
/// `Debug` does not show it, as an address does not belong in a log: whoever
/// has it can ask their server for the file.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MediaUri(String);

impl MediaUri {
    /// `None` when `uri` is not one. Anybody can have written it, and it goes
    /// into the paths of requests: nothing that means something there gets
    /// through.
    pub fn parse(uri: &str) -> Option<Self> {
        let (server, id) = uri.strip_prefix(SCHEME)?.split_once('/')?;
        let of_a_server = |b: u8| b.is_ascii_alphanumeric() || b".-:[]".contains(&b);
        let of_an_id = |b: u8| b.is_ascii_alphanumeric() || b"_-".contains(&b);
        let is_valid = uri.len() <= MAX_BYTES
            && server.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')
            && server.bytes().all(of_a_server)
            && !id.is_empty()
            && id.bytes().all(of_an_id);
        is_valid.then(|| Self(uri.to_owned()))
    }

    /// The whole address.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The server that has the file.
    pub fn server_name(&self) -> &str {
        self.parts().0
    }

    /// The name of the file there.
    pub fn media_id(&self) -> &str {
        self.parts().1
    }

    fn parts(&self) -> (&str, &str) {
        let parts = self.0[SCHEME.len()..].split_once('/');
        parts.unwrap_or_default()
    }
}

impl fmt::Debug for MediaUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MediaUri")
    }
}

impl TryFrom<String> for MediaUri {
    type Error = &'static str;

    fn try_from(uri: String) -> std::result::Result<Self, Self::Error> {
        Self::parse(&uri).ok_or("not the address of a file")
    }
}

impl From<MediaUri> for String {
    fn from(uri: MediaUri) -> Self {
        uri.0
    }
}

/// What a file on the account's server is for: whose space it takes, and how
/// long the server keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaUse {
    /// It takes the space of a community.
    Community(CommunityRef, InCommunity),
    /// A message of a direct chat.
    DirectChat,
    /// The picture of the account's global profile.
    Profile,
}

/// What a file in the space of a community is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InCommunity {
    /// A message of the channel with this key. What the channel is for says
    /// how long the server keeps it.
    Channel(String),
    /// The picture of the community.
    Picture,
    /// The picture that a member shows in this community only, in place of the
    /// one of their global profile.
    MemberPicture,
}

/// What an account says about a file before it uploads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaDeclaration {
    /// Its address, which nobody has uploaded to yet.
    pub uri: MediaUri,
    /// What it is for.
    pub used_for: MediaUse,
    /// How many bytes will be uploaded. The server takes no more and no fewer.
    pub size: u64,
    /// Its media type. `None` for an encrypted file: what it is concerns only
    /// those who have the key.
    pub media_type: Option<String>,
}

/// What a server keeps space for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaClaim {
    /// Its name.
    pub id: String,
    /// How long it counts unless it is confirmed.
    pub valid_for: Duration,
}

/// The bytes of a file, in order. None come after an error.
pub type MediaStream = BoxStream<'static, Result<Vec<u8>>>;

/// A file that comes from a server.
pub struct MediaDownload {
    /// How many bytes the server says that there are. It can be wrong: whoever
    /// reads them stops at the most that they take.
    pub size: Option<u64>,
    /// The bytes.
    pub bytes: MediaStream,
}

/// Takes the files of direct chats to the account's server, always encrypted.
///
/// A message of a direct chat can go there more than once, for one because the
/// peer has a new phone, and each event that shows it has files of its own:
/// the server keeps a file for as long as the event. The archive has with the
/// files how far they are on their way, so that this can end anywhere, also
/// with the app.
#[async_trait]
pub trait Uploads: Send + Sync {
    /// Has the files of a message of the user on the server, and gives the
    /// content of the message with where they are. The archive has to have
    /// that before the message goes out.
    ///
    /// This goes on from where it was the last time. It can be dropped
    /// anywhere, but not be there twice for the same message.
    ///
    /// # Errors
    ///
    /// - `NotFound` when the message or its file is not on this phone any
    ///   more;
    /// - what the server refuses it with ([`ServerApi::declare_media`]);
    /// - what the archive fails with.
    ///
    /// [`ServerApi::declare_media`]: crate::ServerApi::declare_media
    async fn upload(&self, conversation: &ConversationId, message: &MessageId) -> Result<Value>;

    /// What [`Self::upload`] gives when it has nothing to do any more; `None`
    /// when it has, also because the server does not keep the files any
    /// longer without an event that shows them. Never waits for the network.
    ///
    /// # Errors
    ///
    /// `NotFound` when the message or its file is not on this phone any more,
    /// and what the archive fails with.
    async fn uploaded(&self, conversation: &ConversationId, message: &MessageId) -> Result<Option<Value>>;

    /// What notes that `event` in `room` shows the files that the server has
    /// of a message: for the commit that notes the same about the message.
    /// The next [`Self::upload`] begins anew.
    ///
    /// # Errors
    ///
    /// When the archive cannot be read.
    async fn shown(
        &self,
        conversation: &ConversationId,
        message: &MessageId,
        room: &RoomId,
        event: &EventId,
    ) -> Result<Vec<Mutation>>;

    /// What has the server delete what it has of the files of a message, and
    /// no event shows: the message got to the peer in another way, or goes
    /// nowhere any more. For the commit that says so about the message.
    /// Whoever was at [`Self::upload`] with it has dropped that before. The
    /// next one begins anew.
    ///
    /// # Errors
    ///
    /// When the archive cannot be read.
    async fn let_go(&self, conversation: &ConversationId, message: &MessageId) -> Result<Vec<Mutation>>;

    /// How many bytes of the file of a message have gone so far, without the
    /// small version of an image; 0 while others are before it, and when it is
    /// not on its way.
    fn went(&self, conversation: &ConversationId, message: &MessageId) -> u64;
}

/// Brings the files of direct chats that a server has: what [`Uploads`] has
/// taken there.
#[async_trait]
pub trait Downloads: Send + Sync {
    /// Has the file of a message come to this phone, and returns once the
    /// archive has it: the image itself, the voice message or any other file.
    /// Without a network this waits for one. The file comes as well when this
    /// is dropped.
    ///
    /// # Errors
    ///
    /// - `NotFound` when it does not come from there, however often anybody
    ///   asks: there is no such message, it does not say where the file is, no
    ///   server has that any more, or what is there is not what the message
    ///   says;
    /// - `Cancelled` when it need not come any more: after [`Self::cancel`],
    ///   and when the message went meanwhile;
    /// - what kept it from coming otherwise. It can help to ask again later.
    async fn download(&self, conversation: &ConversationId, message: &MessageId) -> Result<()>;

    /// How many bytes of the file of a message have come so far; 0 while
    /// others are before it, and when it is not on its way.
    fn came(&self, conversation: &ConversationId, message: &MessageId) -> u64;

    /// The file of a message need not come any more.
    fn cancel(&self, conversation: &ConversationId, message: &MessageId);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_only_what_it_should_be() {
        for (uri, server, id) in [
            ("mxc://a.usir.test/Abc_-9", "a.usir.test", "Abc_-9"),
            ("mxc://a.usir.test:8448/x", "a.usir.test:8448", "x"),
            ("mxc://[2001:db8::1]:8448/x", "[2001:db8::1]:8448", "x"),
        ] {
            let parsed = MediaUri::parse(uri).expect(uri);
            assert_eq!(
                (parsed.as_str(), parsed.server_name(), parsed.media_id()),
                (uri, server, id)
            );
            let json = serde_json::to_string(&parsed).unwrap();
            assert_eq!(serde_json::from_str::<MediaUri>(&json).unwrap(), parsed);
            assert!(!format!("{parsed:?}").contains(id));
        }
        let long = |id: usize| format!("mxc://a.usir.test/{}", "x".repeat(id));
        assert!(MediaUri::parse(&long(237)).is_some_and(|uri| uri.as_str().len() == MAX_BYTES));
        for uri in [
            "",
            "https://a.usir.test/x",
            "mxc://a.usir.test",
            "mxc://a.usir.test/",
            "mxc:///x",
            "mxc://../x",
            "mxc://a.usir.test/x/y",
            "mxc://a.usir.test/..",
            "mxc://a.usir.test/x?y=1",
            "mxc://a.usir.test/x%2e",
            "mxc://a.usir.test/x\n",
            "mxc://a@b/x",
            "mxc://例子/x",
            "MXC://a.usir.test/x",
            &long(238),
        ] {
            assert_eq!(MediaUri::parse(uri), None, "{uri:?}");
            assert!(serde_json::from_value::<MediaUri>(uri.into()).is_err());
        }
    }
}
