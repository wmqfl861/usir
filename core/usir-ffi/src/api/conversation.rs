// SPDX-License-Identifier: AGPL-3.0-only

//! [`Conversation`]: The conversation object that private chats and channels share: messages by window, sending text, images, voice and files, quoting, recalling, forwarding, retrying, muting, attachments with download progress; for private chats also the delivery state and the security states.
//!
//! WP3 defines and implements what both kinds share and the channels, WP5
//! the private chats, with their mock in `app/lib/core_api/mock/`. Opened
//! with [`crate::api::chats::ChatsApi::open_conversation`], for a channel
//! with [`crate::api::community::Community::open_channel`], and for what a
//! backup file holds with
//! [`crate::api::backup::ReadOnlyArchive::open_conversation`].
//!
//! # Messages by window
//!
//! A conversation can hold years of messages, so the app never gets all of
//! them. It opens a [`MessageWindow`]: at the latest messages, at the first
//! unread one, or around one message. The window streams a stretch of the
//! conversation, and the app asks for more when the user scrolls towards
//! one of its ends. For what this brings the window lets go of what lies
//! furthest at the other end, so it never has more than 300 items, however
//! far the user scrolls.
//!
//! A window that reaches the latest message takes in new ones by itself
//! while it has room. At 300 items it does not, because it cannot know
//! whether the user is reading the oldest of them: the newer end then has
//! more ([`WindowEdge::More`]), and an app that shows the newest item asks
//! for it.
//!
//! What the phone does not have, the core library fetches from the server
//! as far back as the conversation goes there. That can fail, and then the
//! user tries again: at the ends of the window ([`WindowEdge::Failed`]),
//! and in the middle of a channel, where messages are missing because the
//! phone was offline for long ([`TimelineItem::Gap`]). What is missing in a
//! private chat the core library fetches without being asked, and there are
//! no gaps to show.
//!
//! # Sending
//!
//! [`Conversation::send`] gives the new message's ID as soon as the phone
//! has stored it; it does not wait for the network. The message shows in the
//! windows at once, goes out by itself, after a restart too, and
//! [`MessageView::sending`] says how far it is. Its ID stays the same from
//! then on. Its place in the list may change once, when the server says when
//! it came in: a batch then has a `Remove` and an `Insert` with the same ID,
//! and the app moves the message.
//!
//! A file is stored first, encrypted, with images cleaned and made smaller, so
//! [`Conversation::send`] takes a moment longer for a large one. In a channel
//! it then goes to the server before the message does, and what the user
//! writes meanwhile does not wait for that. Only pictures and voice messages
//! arrive in the order in which they were sent.
//!
//! In a private chat the message goes ahead when the two phones are
//! connected, and the peer's phone has the file come after it. All of that
//! has to be there before the message is [`SendState::Delivered`]. Without a
//! connection the file goes to the server first, if it may go there and is
//! not too large for it; otherwise both wait for the peer's phone.
//!
//! # Messages that the operator of a server deletes
//!
//! The operator of a community's server can delete a message of a channel that
//! somebody reported. One that is not encrypted shows as
//! [`RecalledBy::Operator`] from then on, on every phone. One that is stays on
//! the phones that have it, with [`MessageView::deleted_by_operator`]: if the
//! word of a server were enough, that server could make any encrypted message
//! disappear. Whoever wrote the message can ask why, in either case
//! ([`Conversation::deletion`]).
//!
//! # Attachments
//!
//! The phone keeps attachments encrypted, so there is no path to open them
//! at. The app gets the bytes of an image or a voice message
//! ([`Conversation::thumbnail`], [`Conversation::media`]), and for another
//! app, or to save it, a file written where the app says
//! ([`Conversation::export_attachment`]). The message says whether the
//! attachment is on the phone ([`AttachmentState`]); how far a transfer is
//! comes in a stream of its own ([`Conversation::transfer_progress`]), so
//! that the message does not change with every block.
//!
//! What a server has comes once the user asks for it
//! ([`Conversation::download`]), but for the small images in lists
//! ([`Conversation::thumbnail`]). In a private chat the files of a message
//! that came from phone to phone come from the peer's phone: those of up to
//! 20 MB by themselves, larger ones once the user asks for them, and what
//! broke off goes on by itself when the two are connected again. The peer's
//! phone also gives what the server or the user has deleted since, for as
//! long as it has that itself.
//!
//! # Errors
//!
//! Besides those of every module (`USIR_CLIENT_*`):
//!
//! - `USIR_CLIENT_NOT_FOUND`: the message is not there (any more);
//! - `USIR_CLIENT_UNSUPPORTED`: for everything that sends or changes
//!   something in a conversation of a backup file;
//! - `USIR_CLIENT_NO_SESSION`: for the same while the account can only be
//!   read (`SessionPhase::ReadOnly`);
//! - `M_USER_SUSPENDED`: the operator of the server suspended the account
//!   (`SessionReason::AccountSuspended`), whose login goes on: only for what
//!   would say something to others;
//! - `M_FORBIDDEN`: the account may not do this in the channel (any more);
//! - `USIR_CHAT_WRONG_STATE`, `USIR_CHAT_PEER_BLOCKED`: the private chat is
//!   not one to send in ([`NoSendReason::ChatNotActive`],
//!   [`NoSendReason::PeerBlocked`]);
//! - `USIR_ARCHIVE_STORAGE_FULL`: the phone has no space left, and nothing
//!   was stored or sent.
//!
//! What goes wrong with a message that was stored is in its
//! [`SendState::Failed`], and with an attachment in its
//! [`AttachmentState::Failed`]; there the server's codes pass through, such
//! as `USIR_MEDIA_TOO_LARGE` and `USIR_MEDIA_QUOTA_EXCEEDED`. In the first
//! `USIR_CLIENT_NOT_FOUND` means that the message has a file that is not on
//! this phone: it came with a backup without files. In a private chat
//! `USIR_CHAT_FILE_TOO_LARGE` there says what it does for
//! [`Conversation::send`]; the message goes by itself once there is another
//! way. Two of them are about channels only:
//!
//! - `USIR_MEDIA_CLAIM_EXPIRED`: the file was on the server, but the message
//!   could not go for days, and the server does not keep the one without the
//!   other. [`MessageAction::SendNow`] uploads it again;
//! - `USIR_CHANNEL_MAY_BE_SENT`: the server's answer to an earlier attempt got
//!   lost, and since then the user has logged in again or most of a day has
//!   gone by. The message may be in the channel, so the phone does not send
//!   it again by itself: that is for the user to decide
//!   ([`MessageAction::SendNow`]), and then it may be there twice. It shows as
//!   sent when the server does bring it.
//!
//! The functions with a stream never fail. Their streams end when the core
//! library closes, unless their documentation says otherwise.

use std::fmt;
use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::chats::{ChatAlert, MessagePath, PreviewKind};
use crate::api::community::{CommunityRole, SinceJoinedReason};
use crate::api::reports::ReportReason;
use crate::api::task::TaskProgress;
use crate::conversation::files::Files;
use crate::conversation::window::Window;
use crate::conversation::{self, Backend};
use crate::core::Core;
use crate::frb_generated::StreamSink;

/// What the app shows of a conversation besides its messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationState {
    /// Why the user cannot send here now; `None` when they can. The app
    /// shows the reason in place of the input bar.
    pub no_send: Option<NoSendReason>,
    /// Messages of others that the user has not read, as far as this phone
    /// has them: what fills a [`TimelineItem::Gap`] can add to it. One that
    /// was taken back does not count, and neither do lines.
    pub unread: u32,
    /// How many of those mention the user, by name or together with
    /// everyone. Always 0 in a private chat.
    pub unread_mentions: u32,
    /// Its notifications.
    pub mute: MuteState,
    /// Whether the user may mention everyone
    /// ([`MentionTarget::Everyone`]).
    pub may_mention_everyone: bool,
    /// Private chats: the accounts in the room that do not belong there. With
    /// [`ChatAlert::ExtraAccount`] the app names them and says that they
    /// cannot read the messages. With [`ChatAlert::PeerChoiceNeeded`] these
    /// are the accounts that the user chooses the peer from
    /// ([`Conversation::choose_peer`]).
    pub other_accounts: Vec<RoomAccount>,
}

/// Why the user cannot send in a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSendReason {
    /// A private chat that is not active: its request waits or was
    /// declined, or the peer left (`ChatSummary::state`).
    ChatNotActive,
    /// This account blocked the peer of the private chat.
    PeerBlocked,
    /// Nothing goes out in the private chat until the user has dealt with
    /// this alert. It can come up at any moment, so
    /// [`Conversation::send`] still takes a message in, and it waits with
    /// those that waited already ([`WaitReason::PeerIdentity`]).
    ChatAlert {
        /// The alert; never [`ChatAlert::ExtraAccount`], which stops
        /// nothing, and never [`ChatAlert::IdentityUpdating`], which passes
        /// by itself within a minute.
        alert: ChatAlert,
    },
    /// Only the owner and the admins post in this channel.
    AdminsOnly,
    /// Everyone but the owner and the admins is muted.
    MutedAll,
    /// The user is muted in the community.
    Muted {
        /// Until when, milliseconds since the Unix epoch.
        until_ms: i64,
    },
    /// The operator of the community's server is closing the community:
    /// nobody sends anything there any more, and everybody can still delete
    /// their own messages.
    CommunityClosing {
        /// When the community will be dissolved, milliseconds since the Unix
        /// epoch (`CommunityView::dissolves_at_ms`).
        dissolves_at_ms: i64,
    },
    /// The user is not in the channel: not yet, or not any more. The
    /// community's view says why (`CommunityView::state`,
    /// `ChannelView::access`).
    NotInChannel,
    /// The account can only be read on this phone
    /// (`SessionPhase::ReadOnly`). While the operator of the server has
    /// suspended it (`SessionReason::AccountSuspended`), the user can still
    /// take back what they said.
    AccountReadOnly,
    /// The conversation is from a backup file.
    Archive,
}

/// The notifications of a private chat, or of a community: all its channels
/// share one setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MuteState {
    /// Notifications are off.
    pub muted: bool,
    /// Whether a message that mentions the user still notifies while
    /// `muted` is set. `None` where there is no such choice: in private
    /// chats, and in encrypted communities, whose servers cannot see whom a
    /// message mentions.
    pub mentions: Option<bool>,
}

/// An account in the room of a private chat, as its server gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomAccount {
    /// The account.
    pub user_id: String,
    /// Its display name, if it has one. Anyone can take any name, so the app
    /// always shows the account too.
    pub name: Option<String>,
}

/// Where a [`MessageWindow`] opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowStart {
    /// At the latest messages.
    Latest,
    /// At the first message the user has not read, or at the gap where it is
    /// missing; at the latest ones when there is none.
    FirstUnread,
    /// At the first unread message that mentions the user; as
    /// [`Self::FirstUnread`] when there is none.
    FirstMention,
    /// Around a message, for example the one that another one quotes.
    /// Opening fails with `USIR_CLIENT_NOT_FOUND` when it is neither on the
    /// phone nor on the server.
    Message {
        /// The message.
        message_id: String,
    },
}

/// Where the user starts to read in a [`MessageWindow`].
///
/// Both are the ID of a message, or of a gap ([`TimelineItem::Gap`]) where
/// the first messages are missing that the user has not read; no gap has the
/// ID of a message. Once these are here, the first of them takes the place of
/// what was there before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowPlace {
    /// What to show first: where the window opened. `None`: the end of the
    /// conversation.
    pub message_id: Option<String>,
    /// Where that begins which was unread when the window opened: the app
    /// draws the line "new messages" above it. It may lie outside the window.
    pub first_unread: Option<String>,
}

/// What lies beyond the two ends of a [`MessageWindow`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowEdges {
    /// Before the first item.
    pub older: WindowEdge,
    /// After the last item. [`WindowEdge::End`] when the window reaches the
    /// latest message. Otherwise new messages do not show, and the app offers
    /// to go to the end.
    pub newer: WindowEdge,
}

/// What lies beyond one end of a [`MessageWindow`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowEdge {
    /// There is more: [`MessageWindow::load_older`] and
    /// [`MessageWindow::load_newer`] bring it.
    More,
    /// More is on its way.
    Loading,
    /// It did not come. Nothing is tried again before the app asks, which it
    /// does when the user taps the line that says so.
    Failed {
        /// Why.
        error: UsirError,
    },
    /// There is nothing more to show.
    End {
        /// Why the conversation begins here; `None` at the newer end.
        start: Option<HistoryStart>,
    },
}

/// Why the messages of a conversation begin where they do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryStart {
    /// This is the first message.
    Beginning,
    /// The server has deleted what is older, and this phone does not have
    /// it.
    Deleted,
    /// The channel shows only what came after the user joined.
    Joined {
        /// Why.
        reason: SinceJoinedReason,
    },
    /// The backup file has nothing older.
    Archive,
}

/// A change to the items of a [`MessageWindow`]; see the rules of lists in
/// `crate::api`. The oldest item comes first. A private chat has its messages
/// in the order in which they were sent, a channel in the one that the
/// account's own server gives them. So a new one can go in between others,
/// and in a channel [`MessageView::sent_at_ms`] can go back from one message
/// to the next: another server can put any time there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineDiff {
    /// The whole window; the first batch is this alone.
    Reset {
        /// Every item, in order.
        items: Vec<TimelineItem>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new item.
        item: TimelineItem,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The item as it is now.
        item: TimelineItem,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// One item of a [`MessageWindow`].
#[expect(clippy::large_enum_variant, reason = "almost every item is a message")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineItem {
    /// A message.
    Message {
        /// The message.
        message: MessageView,
    },
    /// Something that happened in the conversation; the app shows it as a
    /// line between the messages.
    Note {
        /// Opaque; constant for the item.
        id: String,
        /// When, milliseconds since the Unix epoch.
        at_ms: i64,
        /// What.
        note: TimelineNote,
    },
    /// Messages are missing here: they came while the phone was offline, and
    /// the server has not been asked for them yet. The item goes away once
    /// the last of them is here. Only in channels.
    Gap {
        /// Opaque; constant for the item.
        id: String,
        /// How far it is.
        state: GapState,
    },
}

/// How far the messages of a [`TimelineItem::Gap`] are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GapState {
    /// Not asked for. The app calls [`MessageWindow::fill_gap`] when the user
    /// scrolls near the gap.
    Open,
    /// On their way.
    Loading,
    /// They did not come. As with [`WindowEdge::Failed`] the app asks again
    /// when the user taps it.
    Failed {
        /// Why.
        error: UsirError,
    },
}

/// Something that happened in a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineNote {
    /// The private chat was accepted: both can write from here on.
    ChatStarted,
    /// The peer left the private chat.
    PeerLeft,
    /// This account's server ended the private chat, because its operator
    /// blocked the server of the peer.
    ServerBlocked,
    /// The user confirmed a new identity of the peer: what comes after this
    /// line went to the new one. So did what was still waiting then, although
    /// it stands above the line, where the time it was written puts it.
    PeerConfirmed,
    /// Some came into the community or went out of it, one right after the
    /// other. The core library gives only what the operator of the
    /// community's server did there: in a large community a line for
    /// everybody who comes or goes would bury the messages. It shows in one
    /// channel at most, the first chat that the account is in.
    Member {
        /// The nickname in the community of one of them, if this phone knows
        /// one.
        name: Option<String>,
        /// How many there are besides that one. It grows while this goes on.
        others: u32,
        /// What happened to all of them.
        change: MemberChange,
        /// Neither the owner nor an admin nor the member is on record for
        /// it: the app adds that the operator of the community's server did
        /// it.
        by_operator: bool,
    },
    /// The channel got another name.
    ChannelRenamed {
        /// The new name.
        name: String,
    },
    /// From here on the messages of the channel are end-to-end encrypted.
    /// Before that they were not.
    Encrypted,
}

/// What happened to the membership of somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberChange {
    /// Was invited. The keys of the messages go to them from then on.
    Invited,
    /// Joined.
    Joined,
    /// Left.
    Left,
    /// Was removed.
    Removed,
    /// Was banned.
    Banned,
}

/// One message as the app shows it.
#[frb]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageView {
    /// Opaque; constant from the moment [`Conversation::send`] gives it.
    pub message_id: String,
    /// Who sent it. `None` when nobody vouches for that
    /// ([`MessageContent::Unvouched`]).
    pub sender: Option<MessageSender>,
    /// This account sent it.
    pub outgoing: bool,
    /// When it was sent, milliseconds since the Unix epoch: by the clock of
    /// the sender's server in a channel, by the one of the sender's phone in
    /// a private chat.
    pub sent_at_ms: i64,
    /// What it says.
    pub content: MessageContent,
    /// The message it answers.
    pub quote: Option<Quote>,
    /// Whether it mentions the user, by name or together with everyone.
    pub mentions_me: bool,
    /// Why it is less certain who wrote it; `None` when this phone checked
    /// that.
    pub unproven: Option<UnprovenReason>,
    /// The operator of the community's server deleted it there, and this
    /// phone still has it, because it is encrypted; see "Messages that the
    /// operator of a server deletes" above. The app says so with the message.
    #[frb(default = false)]
    pub deleted_by_operator: bool,
    /// How far a message of this account is; `None` for those of others, and
    /// in an archive ([`NoSendReason::Archive`]), which does not know what
    /// became of it. One that was taken back waits for nothing any more: it
    /// is [`SendState::Sent`] or [`SendState::Delivered`].
    pub sending: Option<SendState>,
    /// Private chats: how it travelled. `None` while it waits on this phone,
    /// in channels, whose messages all go through the servers, and in an
    /// archive ([`NoSendReason::Archive`]), which does not know.
    pub path: Option<MessagePath>,
    /// What the user may do with it now. Copying a text and opening an
    /// attachment are always possible and not listed.
    pub actions: Vec<MessageAction>,
}

/// Why it is less certain who wrote a message, which the app shows with its
/// sender, its content and its quote like any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnprovenReason {
    /// It came with a backup file from before the account changed its keys:
    /// whoever had the old key could have written it into the file. The
    /// message stays marked, unless it reaches this phone once more by
    /// itself.
    OldBackup,
    /// Its key did not come from the phone that wrote it: an admin handed it
    /// on with the history when the user joined, or it came from the key
    /// backup after a change of phones. So this phone cannot check who wrote
    /// the message. All of the history from before this phone was there is
    /// like that, and the app says so once, where the messages after it
    /// begin, not at every one. In a private chat, too, where a few of them
    /// can stand between messages that this phone could check, because the
    /// phone that wrote those sent them once more.
    HandedOver,
}

/// Who sent a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageSender {
    /// In a channel the member's opaque handle in the community's member list
    /// (`MemberEntry::handle`), also of one who is no longer in it; in a
    /// private chat an opaque name for each of the two. Never an account ID.
    pub member_id: String,
    /// The nickname in the community, or in a private chat the display name.
    pub name: Option<String>,
    /// The picture, an `mxc://` URI, for fetching the picture only.
    pub avatar: Option<String>,
    /// The role in the community; `None` in a private chat, and for one who
    /// is no longer in the community.
    pub role: Option<CommunityRole>,
}

/// Something the user may do with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageAction {
    /// Answer it, quoting it ([`NewMessage::reply_to`]).
    Quote,
    /// Send its content on ([`Conversation::forward`]).
    Forward,
    /// Take the own message back ([`Conversation::recall`]).
    Recall,
    /// Delete it for everyone: the owner and the admins, in a channel
    /// ([`Conversation::delete`]).
    Delete,
    /// Report it: to the operators
    /// ([`ReportsApi::submit`](crate::api::reports::ReportsApi::submit)), but
    /// in a channel to the owner and admins of the community
    /// ([`Community::report`](crate::api::community::Community::report)) as
    /// long as the user is in it.
    Report,
    /// Send it now: it failed, or came with a backup file
    /// ([`Conversation::send_now`]).
    SendNow,
    /// Let this one go through the server although the user turned that off
    /// ([`Conversation::answer_server_question`]).
    AllowServer,
}

/// The message that another one answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    /// The quoted message; the app goes to it with
    /// [`WindowStart::Message`].
    pub message_id: String,
    /// What it says as far as this phone knows. `None` when it has never seen
    /// the message, and when nobody vouches for who wrote it
    /// ([`MessageContent::Unvouched`]): an answer must not turn what a server
    /// could have made up into somebody's words.
    pub quoted: Option<QuotedMessage>,
}

/// What the app shows of a quoted message. It changes with the message: once
/// that is recalled, nothing of it stays here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotedMessage {
    /// The name of its sender, as in [`MessageSender::name`].
    pub sender_name: Option<String>,
    /// This account sent it.
    pub outgoing: bool,
    /// What it is.
    pub kind: PreviewKind,
    /// The beginning of the text, or the name of the file; `None` for the
    /// other kinds.
    pub text: Option<String>,
}

/// What a message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageContent {
    /// Text, to be shown as it is: it has no markup.
    Text {
        /// The text.
        text: String,
        /// Whom it mentions and where, in the order of the text.
        mentions: Vec<Mention>,
    },
    /// An image.
    Image {
        /// The file.
        file: AttachmentInfo,
        /// Its width in pixels once turned upright. With `height` the app
        /// leaves the right space before it has the image. `None` when the
        /// sender gave none, or one that makes no sense.
        width: Option<u32>,
        /// Its height in pixels once turned upright, as `width`.
        height: Option<u32>,
    },
    /// A voice message.
    Voice {
        /// The file.
        file: AttachmentInfo,
        /// Its length.
        duration_ms: Option<u32>,
        /// Its loudness over the length, evenly spaced, each from 0 to 100;
        /// at most 100 values, and none when the sender gave none.
        waveform: Vec<u8>,
    },
    /// Any other file: videos too, and images that are too large to show.
    File {
        /// The file.
        file: AttachmentInfo,
    },
    /// It was taken back or deleted. The content is gone, and with it what it
    /// quoted and whom it mentioned: [`MessageView::quote`] is `None` and
    /// [`MessageView::mentions_me`] is false.
    Recalled {
        /// Who did it.
        by: RecalledBy,
    },
    /// This phone cannot read it.
    Unreadable {
        /// Why.
        reason: UnreadableReason,
    },
    /// Nobody vouches for who wrote it, so the server could have. The app
    /// shows a line that says so, without a name or a picture, and the text
    /// only when the user asks for it. Only in the channels of an encrypted
    /// community; private chats leave such messages out.
    Unvouched {
        /// Why.
        reason: UnvouchedReason,
        /// The text, if it is a text; anything else does not show.
        text: Option<String>,
    },
    /// A kind this version of the app does not know.
    Unknown,
}

/// Somebody that a text mentions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// Where the mention begins in the text, counted in UTF-16 code units,
    /// as Dart does.
    pub start: u32,
    /// Where it ends: the position after its last code unit.
    pub end: u32,
    /// Whom it mentions.
    pub target: MentionTarget,
}

/// Whom a [`Mention`] is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionTarget {
    /// Everyone in the channel.
    Everyone,
    /// The user. In received messages only.
    Me,
    /// A member of the community.
    Member {
        /// The member's handle, as in [`MessageSender::member_id`].
        member_id: String,
    },
}

/// Who took a message back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecalledBy {
    /// Its sender.
    Sender,
    /// The owner or an admin of the community.
    Admin,
    /// The operator of the community's server, after a report; see "Messages
    /// that the operator of a server deletes" above.
    Operator,
}

/// What the operator of a server tells whoever wrote a message that they
/// deleted ([`Conversation::deletion`]).
#[derive(Clone, PartialEq, Eq)]
pub struct MessageDeletion {
    /// When they deleted it, milliseconds since the Unix epoch.
    pub at_ms: i64,
    /// Which rule the message broke, as the operator says; `None` when they
    /// named none.
    pub reason: Option<ReportReason>,
    /// What the operator wrote to the user; `None` when they wrote nothing.
    /// To be shown like `AccountSuspension::message`.
    pub message: Option<String>,
}

// By hand, so that no log shows the message.
impl fmt::Debug for MessageDeletion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MessageDeletion").finish_non_exhaustive()
    }
}

/// Why this phone cannot read a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnreadableReason {
    /// Its key is not here yet. It may still come, and the message then
    /// opens.
    KeyMissing,
    /// Its key is not here, and may never come: this device was not in the
    /// channel yet when it was sent, as the user had not joined or not logged
    /// in on it, or had been there for less than a minute, of which the phone
    /// that sent it may not have heard. They would have to send it again.
    /// Should the key come nevertheless, such as with the history that an admin
    /// hands over, the message opens. Only in encrypted channels.
    NotThereYet,
    /// It is damaged, or does not follow the format.
    Damaged,
}

/// Why nobody vouches for who wrote a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnvouchedReason {
    /// It came unencrypted.
    NotEncrypted,
    /// It came from a device that the sender's identity does not vouch for,
    /// or its key came from somewhere else although this phone was there when
    /// it was sent.
    UnknownDevice,
}

/// How far a message of this account is. A message that was taken back is
/// [`MessageContent::Recalled`] and has the state from before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendState {
    /// On its way out.
    Sending,
    /// It waits on this phone and goes by itself once what it waits for is
    /// there.
    Waiting {
        /// What it waits for.
        reason: WaitReason,
    },
    /// Private chats: the peer's phone cannot be reached now, the user keeps
    /// messages off the server, and the peer does not. The app asks whether
    /// this one may go through the server
    /// ([`Conversation::answer_server_question`]). It waits meanwhile, and
    /// goes without the server when the peer comes first.
    AsksForServer,
    /// It left this phone, all of its file too. In a channel it is on the
    /// server, and nothing else comes unless the user takes it back; in a
    /// private chat the peer's phone has not confirmed it yet.
    Sent,
    /// Private chats: the peer's phone has it. Whether the peer has read it
    /// nobody learns.
    Delivered,
    /// Private chats: the server deleted it at the end of its retention
    /// period before the peer's phone fetched it. It goes again by itself
    /// once the peer is back.
    NotReceived,
    /// It did not go. The user can have it go now
    /// ([`MessageAction::SendNow`]) if that can help at all. In a channel it
    /// does not go again before that; in a private chat it also goes by
    /// itself once the peer is not blocked any more, and what a server
    /// refused is tried again every hour. What waits while the account is
    /// suspended (`M_USER_SUSPENDED`), or for space on the phone
    /// (`USIR_ARCHIVE_STORAGE_FULL`), goes by itself after that, in either.
    Failed {
        /// Why.
        error: UsirError,
    },
    /// Channels: the user took it back, and the server refused to delete it.
    /// So it stands again, on this phone as with everybody else, and nothing
    /// more happens by itself. The user can try it again
    /// ([`MessageAction::Recall`]) if that can help at all.
    NotRecalled {
        /// Why.
        error: UsirError,
    },
}

/// What a message waits for on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReason {
    /// The phone is offline, or the user's own server does not answer.
    Network,
    /// Private chats: for the peer's phone, because the user keeps messages
    /// off the server ("never through the server") and chose to wait
    /// ([`SendState::AsksForServer`]).
    MyChoice,
    /// Private chats: for the peer's phone, because the peer keeps messages
    /// off the server. The user cannot make an exception for that.
    PeerChoice,
    /// Private chats: for the peer's phone, because both do.
    BothChoices,
    /// Private chats: for the peer's phone, which has not told yet whether
    /// the peer keeps messages off the server.
    PeerChoiceUnknown,
    /// Private chats: for the identity of the peer to be certain. The user
    /// has to deal with an alert of the chat first
    /// ([`NoSendReason::ChatAlert`]), or it takes a moment by itself
    /// ([`ChatAlert::IdentityUpdating`]).
    PeerIdentity,
    /// Private chats: for the peer's phone, because the file is larger than
    /// the server takes.
    LargeFile,
    /// Private chats: for the peer to ask for the file. Their phone has the
    /// message, but a file that large does not come by itself, or it has no
    /// space for it.
    PeerDownload,
    /// It came with a backup file, still unsent: for the user, who decides
    /// whether it goes ([`MessageAction::SendNow`]) or is taken back.
    FromBackup,
}

/// The file of an image, a voice message or a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentInfo {
    /// Its name, as the sender gave it, without a path, line breaks and other
    /// control characters, and characters that turn the direction of the
    /// text. It has 255 bytes in UTF-8 at most, as file systems want it: the
    /// middle of a longer one is left out.
    pub name: Option<String>,
    /// Its size in bytes, as the sender gave it.
    pub size: Option<u64>,
    /// Its media type, as the sender gave it, such as `application/pdf`.
    pub media_type: Option<String>,
    /// Where it is.
    pub state: AttachmentState,
}

/// Where an attachment is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachmentState {
    /// Not on this phone. [`Conversation::download`] brings it.
    Remote,
    /// Coming to this phone or leaving it
    /// ([`Conversation::transfer_progress`]).
    Transferring,
    /// Private chats: only the peer's phone has it, and that cannot give it
    /// now, as a rule because it cannot be reached. It comes by itself once
    /// it can, and goes on from where it was.
    Paused,
    /// On this phone.
    Local,
    /// It did not come. The app offers [`Conversation::download`] again.
    Failed {
        /// Why.
        error: UsirError,
    },
    /// Neither on this phone nor anywhere it could come from: the server
    /// deleted it, as it does with [`MessageView::deleted_by_operator`], and in
    /// a private chat the peer's phone does not give it either; the user sent
    /// it from phone to phone and has removed it here since; or the message is
    /// in an archive ([`NoSendReason::Archive`]) that does not have it.
    Gone,
}

/// What [`Conversation::send`] sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewMessage {
    /// What it says.
    pub content: NewContent,
    /// The message it answers.
    pub reply_to: Option<String>,
}

/// The content of a [`NewMessage`].
///
/// A file is given by the path of a copy that belongs to the app. It lies in
/// the app's internal cache directory, on the same volume as the data
/// directory, so that the core library can move it away at once, however
/// large it is. Once [`Conversation::send`] has returned an ID, that copy
/// belongs to the core library, which stores the content encrypted and
/// deletes the copy. When it fails, the copy stays the app's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewContent {
    /// Text.
    Text {
        /// 1 to 10,000 characters (Unicode scalar values), without the white
        /// space around them, which the core library takes away.
        text: String,
        /// Whom it mentions, at most 50 members besides everyone, and where
        /// in the text as it is given here.
        mentions: Vec<Mention>,
    },
    /// An image.
    Image {
        /// The copy: a JPEG, PNG, WebP or GIF file. The core library cannot
        /// read any other kind, nor take out where the picture was taken, so
        /// the app turns such a one, HEIC for example, into a JPEG first.
        path: String,
        /// Send the original instead of a smaller version. One that moves and
        /// one that would hardly get smaller stay as they are without this,
        /// too. Where the picture was taken and with what is taken out either
        /// way.
        original: bool,
        /// The name that the other side sees, as in [`NewContent::File`]:
        /// for a picture that people look for by its name, such as one among
        /// the group files. With `original` it stays as it is; a smaller
        /// version can be in another format, and the name then ends in that
        /// one's. `None` in a chat for a picture from the photo library:
        /// the name there often says when it was taken.
        name: Option<String>,
    },
    /// A voice message.
    Voice {
        /// The copy: AAC in an MP4 container, which phones of both systems
        /// record and play.
        path: String,
        /// Its length.
        duration_ms: u32,
        /// As in [`MessageContent::Voice`].
        waveform: Vec<u8>,
    },
    /// Any other file.
    File {
        /// The copy.
        path: String,
        /// The name that the other side sees ([`AttachmentInfo::name`]).
        name: String,
    },
}

/// Where [`Conversation::forward`] sends a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardTarget {
    /// A private chat.
    Chat {
        /// The chat (`ChatSummary::chat_id`).
        chat_id: String,
    },
    /// A channel.
    Channel {
        /// The community.
        community_id: String,
        /// The channel's key.
        key: String,
    },
}

/// What a file that the user sends now can expect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRoute {
    /// Private chats: how it would travel now; `None` when it would wait for
    /// the peer's phone. `None` in a channel, whose files all go through the
    /// server.
    pub path: Option<MessagePath>,
    /// The largest file that can go now, in bytes; `None` for no limit, and
    /// while the phone has not heard of one. What the relays do not take goes
    /// through the server if it may, and the larger limit counts then. 0 when
    /// there are only relays, and those take messages alone.
    pub max_bytes: Option<u64>,
}

/// A text that the user began and has not sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// The text.
    pub text: String,
    /// Whom it mentions and where.
    pub mentions: Vec<Mention>,
    /// The message it answers.
    pub reply_to: Option<String>,
}

/// See the module documentation.
///
/// The core library takes the conversation to be on the screen until the app
/// calls [`Self::close`]: no notification tells of a message there, and in a
/// private chat it keeps looking for the peer's phone and holds the direct
/// connection. So the app closes it when it leaves the conversation, and then
/// disposes of it. That alone is not enough: the object lives on for as long
/// as one of its calls runs, such as one that waits for an image.
#[frb(opaque)]
pub struct Conversation {
    core: Arc<Core>,
    backend: Arc<dyn Backend>,
}

impl Conversation {
    pub(crate) fn new(core: Arc<Core>, backend: Arc<dyn Backend>) -> Self {
        Self { core, backend }
    }

    fn files(&self) -> Files<'_> {
        Files {
            core: &self.core,
            conversation: self.backend.conversation(),
            origin: self.backend.origin(),
        }
    }

    /// The page that shows it closes; see above. What the app has begun goes
    /// on: a call that still runs, a file that is coming or a message that is
    /// on its way.
    #[frb(sync)]
    pub fn close(&self) {
        self.backend.close();
    }

    /// What the app shows besides the messages: the current state first,
    /// then every change.
    pub fn state(&self, sink: StreamSink<ConversationState>) -> Result<(), UsirError> {
        self.core.forward(self.backend.state(), sink);
        Ok(())
    }

    /// Opens a window on the messages. A page has one at a time: to go
    /// somewhere else it opens another one and disposes of the first.
    pub async fn open_window(&self, start: WindowStart) -> Result<MessageWindow, UsirError> {
        let window = self.backend.open_window(start).await?;
        Ok(MessageWindow { window })
    }

    /// The user has seen this message and everything before it. Nobody else
    /// learns that. It counts as well when the account can only be read.
    pub async fn mark_read(&self, message_id: String) -> Result<(), UsirError> {
        self.backend.mark_read(message_id).await
    }

    /// Sends a message and gives its ID; see "Sending" above. When the window
    /// does not reach the latest message, the app opens one that does. Fails,
    /// with nothing stored or sent,
    ///
    /// - with `USIR_CLIENT_INVALID_INPUT` for anything that is not as
    ///   [`NewContent`] says, such as an image of another kind;
    /// - with `USIR_FILE_EMPTY` for a file with nothing in it;
    /// - in a private chat with `USIR_CHAT_FILE_TOO_LARGE` for a file that is
    ///   larger than every way takes that there is now;
    ///   `ErrorParams::max_bytes` is what [`FileRoute::max_bytes`] would be;
    /// - with one of the codes above while [`ConversationState::no_send`] has a
    ///   reason other than [`NoSendReason::ChatAlert`].
    pub async fn send(&self, message: NewMessage) -> Result<String, UsirError> {
        self.backend.send(message).await
    }

    /// Sends a message of [`SendState::Failed`] or [`WaitReason::FromBackup`]
    /// now. Does nothing for one that went meanwhile.
    pub async fn send_now(&self, message_id: String) -> Result<(), UsirError> {
        self.backend.send_now(message_id).await
    }

    /// Takes a message of this account back. One that never left this phone
    /// goes away without a trace. Any other shows as
    /// [`MessageContent::Recalled`] from now on, and the other phones and the
    /// servers are told as soon as they can be reached. The server of a
    /// channel can refuse that ([`SendState::NotRecalled`]). The app says that
    /// this binds only the official app: who has seen or kept the message
    /// still has it.
    pub async fn recall(&self, message_id: String) -> Result<(), UsirError> {
        self.backend.recall(message_id).await
    }

    /// Deletes a message of a channel for everyone, as the owner or an admin
    /// ([`MessageAction::Delete`]). Waits for the server; what
    /// [`Self::recall`] says about who has kept it holds here too.
    pub async fn delete(&self, message_id: String) -> Result<(), UsirError> {
        self.backend.delete(message_id).await
    }

    /// Why the operator of the community's server deleted a message of this
    /// account; see "Messages that the operator of a server deletes" above.
    /// The app asks when the user wants to know, also while the operator has
    /// suspended their account; nothing is pushed.
    ///
    /// `None` when the user's own server has nothing to say. Only the server
    /// of the community knows why, and it tells only its own accounts, so the
    /// app names that server then (`CommunityView::server_name`), whose
    /// operator can be asked. `None`, too, for a message that no operator
    /// deleted and for those of others.
    pub async fn deletion(&self, message_id: String) -> Result<Option<MessageDeletion>, UsirError> {
        self.backend.deletion(message_id).await
    }

    /// Sends the content of a message as a new one, without the quote and
    /// without a word about where it is from. Returns once the target has
    /// stored it; an attachment that is not on this phone comes here first,
    /// which can take a while. A picture does not tell where it was taken,
    /// whoever has sent it, and also when it came as a file; one that the core
    /// library cannot read goes as it is. Fails as [`Self::send`] does in the
    /// target, and with what keeps the attachment from coming: while that is
    /// [`AttachmentState::Paused`] with `USIR_CLIENT_NETWORK`, and it still
    /// comes by itself.
    pub async fn forward(&self, message_id: String, to: ForwardTarget) -> Result<(), UsirError> {
        conversation::forward(&self.core, &*self.backend, &message_id, to).await
    }

    /// The text that the user began here and has not sent.
    pub async fn draft(&self) -> Result<Option<Draft>, UsirError> {
        self.backend.draft().await
    }

    /// Keeps what the user has begun to write, on this phone only; `None`
    /// forgets it. Sending does not touch it: the app sets it.
    pub async fn save_draft(&self, draft: Option<Draft>) -> Result<(), UsirError> {
        self.backend.save_draft(draft).await
    }

    /// Turns the notifications off or on: of the private chat, or of the
    /// whole community that the channel is in. That counts at once, also
    /// without a network: the server gets it as soon as it can be reached.
    pub async fn set_muted(&self, muted: bool) -> Result<(), UsirError> {
        self.backend.set_muted(muted).await
    }

    /// Sets [`MuteState::mentions`]. Fails with `USIR_CLIENT_UNSUPPORTED`
    /// where there is no such choice.
    pub async fn set_mention_alerts(&self, enabled: bool) -> Result<(), UsirError> {
        self.backend.set_mention_alerts(enabled).await
    }

    /// A small version of an image for the list, upright, as the bytes of a
    /// JPEG, PNG or WebP file: at most 800 pixels a side, and of a long one
    /// such as a screenshot of a whole page at most 288 by 4,096. Comes from
    /// the server or the peer's phone when it is not here yet, whatever
    /// [`AttachmentInfo::state`] says about the image itself. While nobody
    /// can be reached this waits; it fails when the image does not come even
    /// so.
    ///
    /// If an image came without one, this phone makes it as soon as the image
    /// itself is here. One of 3 MB at most comes for that by itself. For a
    /// larger one, and for one that does not say how large it is, this fails
    /// with `USIR_CLIENT_UNSUPPORTED` until then, and for good when the phone
    /// cannot unpack it.
    pub async fn thumbnail(&self, message_id: String) -> Result<Vec<u8>, UsirError> {
        self.files().thumbnail(message_id).await
    }

    /// The bytes of an image or a voice message that is on this phone. One
    /// that the user sent from this phone is here from the moment
    /// [`Self::send`] has given its ID, whatever its [`AttachmentState`] is.
    /// One of others, and an own one from before this phone, is here once it
    /// is [`AttachmentState::Local`]. Fails with `USIR_CLIENT_NOT_FOUND` when
    /// it is not here, also once the message was taken back or deleted, and
    /// with `USIR_CLIENT_INVALID_INPUT` for any other file, which may be too
    /// large for the memory, and for an image that is none or that no phone
    /// can show, whatever its sender says: those the app exports.
    pub async fn media(&self, message_id: String) -> Result<Vec<u8>, UsirError> {
        self.files().media(message_id).await
    }

    /// Fetches an attachment, or goes on with one that broke off. Returns at
    /// once; [`AttachmentInfo::state`] says how it goes, also when the app
    /// leaves the conversation meanwhile. Without a network the attachment is
    /// on its way as well, and comes once there is one. Does nothing for one
    /// that is here or on its way.
    pub async fn download(&self, message_id: String) -> Result<(), UsirError> {
        self.files().download(message_id).await
    }

    /// How far an attachment is on its way to or from this phone: the current
    /// progress first, then every update, about ten times a second at most.
    /// Ends when nothing is on its way (any more), at once if nothing is.
    /// `done` and `total` count bytes. `stage` is `upload` for one that leaves
    /// this phone, and `download` for one that comes to it.
    pub fn transfer_progress(&self, message_id: String, sink: StreamSink<TaskProgress>) -> Result<(), UsirError> {
        self.core.forward(self.files().progress(message_id), sink);
        Ok(())
    }

    /// Stops an attachment that is coming to this phone. It is
    /// [`AttachmentState::Remote`] then, and goes on from where it was when
    /// the user asks for it again. An own one that is on its way out the user
    /// stops with [`Self::recall`].
    pub async fn cancel_download(&self, message_id: String) -> Result<(), UsirError> {
        self.files().cancel(message_id).await
    }

    /// Writes an attachment that is on this phone, decrypted, to the new file
    /// `path`: where the user wants to keep it, or in the app's cache
    /// directory to hand it to another app. The app deletes the latter again
    /// when it starts next. Fails with `USIR_CLIENT_NOT_FOUND` when the
    /// attachment is not here, and with `USIR_ARCHIVE_STORAGE_FULL`, with
    /// nothing left at `path`, when the phone has no space for it.
    pub async fn export_attachment(&self, message_id: String, path: String) -> Result<(), UsirError> {
        self.files().export(message_id, path).await
    }

    /// How a file would travel if the user sent it now, and how large it may
    /// be; the app says so before it sends one. In a private chat this looks
    /// for the peer's phone, which can take a few seconds. The app does not
    /// send a file above the limit, and says why. One that it sends all the
    /// same ends as [`SendState::Failed`] in a channel; in a private chat
    /// [`Self::send`] fails, or the file waits for the peer's phone if that
    /// may still be reached directly ([`WaitReason::LargeFile`]).
    pub async fn file_route(&self) -> Result<FileRoute, UsirError> {
        self.backend.file_route().await
    }

    /// Private chats: the user's answer to [`SendState::AsksForServer`], for
    /// this one message. Allowed, it goes through the server; otherwise it
    /// waits ([`WaitReason::MyChoice`]), and the user can still allow it
    /// later. Does nothing for a message that went meanwhile. Allowing fails
    /// with `USIR_CHAT_WRONG_STATE` when the peer keeps messages off the
    /// server by now.
    pub async fn answer_server_question(&self, message_id: String, allow: bool) -> Result<(), UsirError> {
        self.backend.answer_server_question(message_id, allow).await
    }

    /// Private chats: the user says who of
    /// [`ConversationState::other_accounts`] the peer is, for
    /// [`ChatAlert::PeerChoiceNeeded`]. The chat then goes on with that
    /// account alone. Only what the server shows speaks for it, so the app
    /// advises to verify the peer in person first. One that has left the room
    /// is among them too, and choosing it ends the chat
    /// (`ChatState::PeerLeft`).
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` for an account that is not among
    /// them, with `USIR_CHAT_WRONG_STATE` without that alert, and with
    /// `USIR_CHAT_PEER_UNAVAILABLE` for one that has no identity. Asks a
    /// server for that identity, so it also fails without a network.
    pub async fn choose_peer(&self, user_id: String) -> Result<(), UsirError> {
        self.backend.choose_peer(user_id).await
    }
}

/// A stretch of the messages of a conversation; see "Messages by window"
/// above. The app disposes of it when the page closes.
#[frb(opaque)]
pub struct MessageWindow {
    window: Window,
}

impl MessageWindow {
    /// Where the user starts to read. When messages come in that were missing
    /// there, it changes together with [`Self::items`]: the app asks again
    /// after every change of those.
    #[frb(sync)]
    pub fn place(&self) -> WindowPlace {
        self.window.place()
    }

    /// The items: up to 100 around [`Self::place`] first, then every change.
    pub fn items(&self, sink: StreamSink<Vec<TimelineDiff>>) -> Result<(), UsirError> {
        self.window.items(move |batch| sink.add(batch).is_ok());
        Ok(())
    }

    /// What lies beyond the ends: the current state first, then every
    /// change. A change that goes with one of [`Self::items`] comes after
    /// it.
    pub fn edges(&self, sink: StreamSink<WindowEdges>) -> Result<(), UsirError> {
        self.window.edges(move |edges| sink.add(edges).is_ok());
        Ok(())
    }

    /// Brings up to 100 older items. Returns when they are here or did not
    /// come; [`WindowEdges::older`] says which. Does nothing while they are
    /// on their way and at the end.
    pub async fn load_older(&self) {
        self.window.load_older().await;
    }

    /// Brings up to 100 newer items, as [`Self::load_older`] does at the
    /// other end.
    pub async fn load_newer(&self) {
        self.window.load_newer().await;
    }

    /// Asks the server for the messages that are missing at a
    /// [`TimelineItem::Gap`], up to 100 of them, the newest first: those
    /// that the user reaches first when scrolling back. Returns when they
    /// are here or did not come; the item says which, and stays while
    /// some are still missing.
    pub async fn fill_gap(&self, gap_id: String) {
        self.window.fill_gap(gap_id).await;
    }
}
