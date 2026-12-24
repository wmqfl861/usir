// SPDX-License-Identifier: AGPL-3.0-only

//! From a push to what its notification says.

use std::fmt;
use std::time::Duration;

use futures::future::BoxFuture;
use serde::Serialize;
use serde_json::Value;
use usir_core::Language;
use usir_core::channels::KeptChannel;
use usir_core::content::{Preview, clean_name};
use usir_core::online::{AccountSettings, NotificationContent};
use usir_dm::delivery::IncomingMsg;
use usir_dm::engine::ChatState;
use usir_dm::view::{ChatView, read_chat, read_key_rule};
use usir_types::clock::timeout;
use usir_types::matrix::{EventEncryption, EventReader, KeyRule, NUDGE, RoomEvent};
use usir_types::secret_store::codes::LOCKED;
use usir_types::{Archive, Clock, ConversationId, ErrorKind, EventId, Result, RoomId, UserId, UsirError};

/// How many characters of a name a notification has. A phone shows fewer.
const NAME_CHARS: usize = 100;

/// What the app keeps on the phone and a notification needs.
pub struct AppData {
    /// The account that is logged in.
    pub me: UserId,
    /// The language that the user chose for the app; `None` follows the phone.
    pub language: Option<Language>,
    /// The conversations of the account. `None` while there is nothing that
    /// others than the app could read, after an update for example.
    pub archive: Option<Box<dyn Archive>>,
    /// Opens what reads events, with the login and the room keys of the app.
    pub reader: BoxFuture<'static, Result<Box<dyn EventReader>>>,
}

/// What a notification says of an event. The app on the phone has the words
/// for it (Kotlin, Swift).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// How far reading the event got.
    pub outcome: Outcome,
    /// Whether the user is to hear of it at all. A phone that has to show
    /// something all the same says only that there is a message.
    pub is_news: bool,
    /// What the notification can say.
    #[serde(flatten)]
    pub text: Text,
}

/// What a notification can say of a message besides that there is one. All of
/// it is private.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct Text {
    /// The language of the app; `None` follows the phone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    /// The name of the conversation: of the peer, or of the channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The name of the community that the channel belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub community: Option<String>,
    /// Who wrote the message, in a channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    /// What came.
    pub kind: Kind,
    /// How a text begins, or the name of a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What came, as far as a notification may say so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A message, and nothing more of it is known or to be shown.
    #[default]
    Message,
    /// The peer asks the user to come online.
    Nudge,
    /// A text.
    Text,
    /// A picture.
    Image,
    /// A voice message.
    Voice,
    /// A film.
    Video,
    /// Any other file.
    File,
}

/// How far reading an event got. It says nothing about the event, so it may go
/// into a log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The message is there, and its sender is one that the rule of the room
    /// takes.
    Read,
    /// Nobody is logged in, or the app has no such room yet, or the user has
    /// not said yet whether it is a chat with somebody they know.
    NotSetUp,
    /// The app has to be opened once before others can read what it keeps,
    /// after an update for example.
    AppFirst,
    /// The phone was started, and its user has not unlocked it since.
    Locked,
    /// The server could not be reached, or it cannot answer right now.
    NoServer,
    /// The server does not take the login any more.
    LoggedOut,
    /// The server has no such event for this account. Or the message was taken
    /// back, or a third account wrote it into a direct chat.
    NoEvent,
    /// There is nothing new for the user: they saw the message in the app, it
    /// is their own or that of somebody whom they blocked, or it is none.
    NoNews,
    /// The phone does not have the room key yet.
    NoKey,
    /// The server says who sent it, and nothing else does.
    NotVouched,
    /// The time was up.
    TimedOut,
    /// Something that should not happen.
    Failed,
}

impl From<&UsirError> for Outcome {
    fn from(error: &UsirError) -> Self {
        match error.kind {
            _ if error.code == LOCKED => Self::Locked,
            ErrorKind::Network | ErrorKind::Unavailable | ErrorKind::RateLimited => Self::NoServer,
            ErrorKind::Unauthorized => Self::LoggedOut,
            ErrorKind::Forbidden | ErrorKind::NotFound => Self::NoEvent,
            ErrorKind::Conflict => Self::AppFirst,
            _ => Self::Failed,
        }
    }
}

impl Notice {
    pub(crate) fn new(outcome: Outcome, mut text: Text) -> Self {
        let is_news = !matches!(outcome, Outcome::NoEvent | Outcome::NoNews);
        if !is_news {
            // Whoever wrote it, it is not the message that the names promise.
            let language = text.language;
            text = Text {
                language,
                ..Text::default()
            };
        }
        Self { outcome, is_news, text }
    }
}

/// Only what may go into a log.
impl fmt::Debug for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Notice");
        shown.field("outcome", &self.outcome).finish_non_exhaustive()
    }
}

/// Reads `event` of `room`, and says what its notification may show: as much
/// of that as it found out within `limit`. It takes no longer, and has closed
/// what is in `app` when it returns.
pub async fn notice(
    app: impl Future<Output = Result<Option<AppData>>>,
    clock: &dyn Clock,
    room: &RoomId,
    event: &EventId,
    limit: Duration,
) -> Notice {
    let mut text = Text::default();
    let outcome = match timeout(clock, limit, read(app, room, event, &mut text)).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => Outcome::from(&error),
        Err(_) => Outcome::TimedOut,
    };
    Notice::new(outcome, text)
}

/// Writes into `text` whatever the notification may show, once it knows it.
async fn read(
    app: impl Future<Output = Result<Option<AppData>>>,
    room: &RoomId,
    event: &EventId,
    text: &mut Text,
) -> Result<Outcome> {
    let Some(app) = app.await? else {
        return Ok(Outcome::NotSetUp);
    };
    text.language = app.language;
    let Some(archive) = app.archive.as_deref() else {
        return Ok(Outcome::AppFirst);
    };
    let Some(conversation) = Conversation::find(archive, room).await? else {
        return Ok(Outcome::NotSetUp);
    };
    if conversation.is_blocked() {
        return Ok(Outcome::NoNews);
    }
    let Some(rule) = conversation.rule() else {
        return Ok(Outcome::NotSetUp);
    };
    (text.title, text.community) = conversation.names(room);

    let settings = AccountSettings::read(archive).await;
    let reader = app.reader.await?;
    let event = reader.event(room, event, rule).await?;
    if event.event_type == NUDGE {
        let is_welcome = settings.accept_nudges && conversation.takes_nudge_of(&event.sender);
        text.kind = Kind::Nudge;
        return Ok(if is_welcome { Outcome::Read } else { Outcome::NoNews });
    }
    if event.encryption == EventEncryption::UnableToDecrypt {
        return Ok(Outcome::NoKey);
    }
    if !vouched_for(&event, rule) {
        return Ok(Outcome::NotVouched);
    }
    let Some(content) = conversation.news(archive, &app.me, &event).await? else {
        return Ok(Outcome::NoNews);
    };
    if settings.notification_content == NotificationContent::SenderAndText {
        (text.kind, text.text) = shown(&content);
        text.sender = conversation.sender(archive, &*reader, &event).await;
    }
    Ok(Outcome::Read)
}

/// The conversation that a message belongs to.
enum Conversation {
    Chat(Box<ChatView>, Option<KeyRule>),
    Channel(Box<KeptChannel>),
}

impl Conversation {
    /// Finds the one in `room`. `None` when the app has none there.
    async fn find(archive: &dyn Archive, room: &RoomId) -> Result<Option<Self>> {
        let id = ConversationId::of_direct_chat(room);
        if let Some(chat) = read_chat(archive, &id).await? {
            let rule = read_key_rule(archive, &id).await?;
            return Ok(Some(Self::Chat(Box::new(chat), rule)));
        }
        let channel = KeptChannel::read(archive, room).await?;
        Ok(channel.map(|channel| Self::Channel(Box::new(channel))))
    }

    /// Whose word counts in it. `None` for a request that the user has not
    /// accepted, and for a chat whose peer they have not confirmed.
    fn rule(&self) -> Option<&KeyRule> {
        match self {
            Self::Chat(_, rule) => rule.as_ref(),
            Self::Channel(channel) => Some(&channel.rule),
        }
    }

    /// Its name, and that of its community.
    fn names(&self, room: &RoomId) -> (Option<String>, Option<String>) {
        match self {
            Self::Chat(chat, _) => {
                let name = chat.peer_name().and_then(|name| short_name(name));
                // As the app shows somebody who has no name.
                let account = match chat.is_through_community() {
                    true => None,
                    false => chat.peer.as_ref().map(ToString::to_string),
                };
                (name.or(account), None)
            }
            Self::Channel(channel) => {
                let community = channel.community.name().and_then(short_name);
                match channel.community.channel_name(room).and_then(short_name) {
                    Some(name) => (Some(name), community),
                    None => (community, None),
                }
            }
        }
    }

    /// Whether the user wants to hear nothing of whoever writes there.
    fn is_blocked(&self) -> bool {
        matches!(self, Self::Chat(chat, _) if chat.blocked)
    }

    /// Whether it is a chat with `user` that is going on.
    fn takes_nudge_of(&self, user: &UserId) -> bool {
        matches!(self, Self::Chat(chat, _) if chat.peer.as_ref() == Some(user) && chat.state == ChatState::Active)
    }

    /// What `event` says, which this phone can read and for whose sender the
    /// rule vouches. `None` when the user need not hear of it.
    async fn news(&self, archive: &dyn Archive, me: &UserId, event: &RoomEvent) -> Result<Option<Value>> {
        let chat = match self {
            Self::Chat(chat, _) => &chat.id,
            Self::Channel(_) => {
                let is_news = KeptChannel::is_news(archive, me, event).await?;
                return Ok(is_news.then(|| event.content.clone()));
            }
        };
        let Ok(message) = IncomingMsg::from_room_event(event) else {
            return Ok(None);
        };
        // It may be there from a direct connection, or the app was open
        // meanwhile. What is there and not read yet is still news.
        let is_news = match archive.message(chat, &message.id).await? {
            Some(kept) => kept.recalled_by().is_none() && archive.unread(chat).await? > 0,
            None => true,
        };
        Ok(is_news.then_some(Value::Object(message.content)))
    }

    /// The name of whoever wrote `event`, where the name of the conversation
    /// does not say it.
    async fn sender(&self, archive: &dyn Archive, reader: &dyn EventReader, event: &RoomEvent) -> Option<String> {
        let Self::Channel(channel) = self else { return None };
        let known = channel.community.name_of(archive, &event.sender).await;
        let name = match known.ok().flatten() {
            Some(name) => Some(name),
            // The first message of somebody.
            None => reader.member_name(&event.room_id, &event.sender).await.ok().flatten(),
        };
        short_name(&name?)
    }
}

/// `name` as a notification has it.
fn short_name(name: &str) -> Option<String> {
    let name = clean_name(name)?;
    Some(name.chars().take(NAME_CHARS).collect())
}

/// What a notification says of a message with this `content`.
fn shown(content: &Value) -> (Kind, Option<String>) {
    match Preview::of(content) {
        Preview::Text(text) => match one_line(&text) {
            Some(text) => (Kind::Text, Some(text)),
            None => (Kind::Message, None),
        },
        Preview::Image => (Kind::Image, None),
        Preview::Voice => (Kind::Voice, None),
        Preview::Video => (Kind::Video, None),
        Preview::File(name) => (Kind::File, name),
        Preview::Unknown => (Kind::Message, None),
    }
}

/// `text` without line breaks. A second line could pass for what somebody else
/// says.
fn one_line(text: &str) -> Option<String> {
    let words: Vec<_> = text.split_whitespace().collect();
    clean_name(&words.join(" "))
}

/// Whether more than the server's word says that the sender wrote `event`, as
/// far as `rule` asks for it. The server can put an event into any room, and
/// it can make up a device for any account and encrypt with it; what it
/// cannot do is sign that device with the account's identity.
///
/// In a room that anyone may join nothing is encrypted, and the app shows its
/// messages on the server's word, too.
fn vouched_for(event: &RoomEvent, rule: &KeyRule) -> bool {
    let signed_by = match &event.encryption {
        EventEncryption::Plain => return *rule == KeyRule::Unencrypted,
        EventEncryption::Decrypted { sender_master_key, .. } => sender_master_key.as_ref(),
        EventEncryption::UnableToDecrypt => None,
    };
    match rule {
        KeyRule::Community { .. } => signed_by.is_some(),
        KeyRule::Direct { peer, master_key } => event.sender == *peer && signed_by == Some(master_key),
        KeyRule::Unencrypted => false,
    }
}

#[cfg(test)]
mod tests;
