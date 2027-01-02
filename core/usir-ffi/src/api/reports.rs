// SPDX-License-Identifier: AGPL-3.0-only

//! [`ReportsApi`]: reports to the operators of servers, of a community
//! itself and of harassment in a private chat. The types of the reports to
//! the owner and admins of a community are here as well.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! # Who gets a report
//!
//! A member of a community, or one message of theirs, is reported to the
//! owner and the admins of that community ([`Community::report`]). That
//! report goes from phone to phone, end-to-end encrypted, and no operator
//! hears of it.
//!
//! A community itself, or harassment in a private chat, is reported here, to
//! the operators of servers: that of the account's own server always, that
//! of the community's or the other account's server unless the user turns
//! `forward` off, and the project for a community that is in the public
//! directory, whatever `forward` says. Before the user sends it the app
//! shows who it will be ([`ReportsApi::recipients`]), and says
//!
//! - that only the operator of the account's own server learns which account
//!   reports; the others see from which server the report came, and in a
//!   private chat they can tell who it was all the same;
//! - why `forward` is there: the operator of a server of somebody's own is
//!   often the owner of the community, or the one who harasses.
//!
//! # The messages that go with it
//!
//! The user picks the messages that show what it is about, at most 20 and
//! none of their own. When another Matrix app edits a message, what it said
//! before and what it says now are two messages, and each goes along only if
//! the user picks it. A community that the user was never in is reported
//! without any. The app says before the report goes that the operators can
//! then read these messages, with the pictures, voice messages and files in
//! them, and no others: where they are end-to-end encrypted, the phone hands
//! over a key for each of them that opens nothing else. Of a message in a
//! private chat that no server has it hands over the text, and of a picture
//! or a file in it the name.
//!
//! # What comes of it
//!
//! The account's server says what its operator decided about each report that
//! the user handed in ([`ReportsApi::handed_in`]): that something was done
//! about it, or that nothing wrong was found, and when. What was done to whom
//! it never says, and what the other operators decided nobody there knows.
//! Some time after the decision, 90 days unless the operator changed it, the
//! server forgets who reported, and with that the report is not among them
//! any more. The phone keeps none of this, and nothing says on its own that
//! there is a decision: the app asks when the user opens the page.
//!
//! # Errors
//!
//! Besides those of every module (`USIR_CLIENT_*`; `USIR_CLIENT_NOT_FOUND`
//! is a chat, a channel, a message or a note that is not there):
//!
//! - `USIR_GOVERNANCE_TARGET_INVALID` (`InvalidInput`): the account's server
//!   takes no report of this, for example of a community that does not
//!   exist, or of a private chat that everybody on that server left more
//!   than 90 days ago;
//! - `USIR_REPORT_MESSAGE_DIFFERS` (`Conflict`): the server has something
//!   else in the place of one of the messages than this phone shows; or
//!   nothing of it can go along, because the phone does not have the key of a
//!   message in a channel, or because one in a private chat was taken back
//!   that no server ever had. Nothing was sent; the app has the user take the
//!   message out. `ErrorParams::message_id` says which one it is, the first
//!   of them if there are several;
//! - `M_LIMIT_EXCEEDED` (`RateLimited`): the account sent as many reports
//!   today as its server takes;
//! - `M_USER_SUSPENDED` (`Forbidden`): the operator suspended the account.
//!
//! [`Community::report`]: crate::api::community::Community::report

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::community::CommunityRole;
use crate::core::Core;
use crate::reports;

/// Why the user reports somebody or something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportReason {
    /// Spam or advertising.
    Spam,
    /// Fraud.
    Scam,
    /// Harassment.
    Harassment,
    /// Hatred of a group of people.
    Hate,
    /// Violence, or a threat of it.
    Violence,
    /// Sexual content.
    Sexual,
    /// Anything that sexualises or endangers minors.
    Minors,
    /// Something else that is against the law.
    Illegal,
    /// Somebody poses as another person or community.
    Impersonation,
    /// Something else. Also a reason that this version does not know.
    Other,
}

/// A message in a channel of a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelMessage {
    /// The channel's key (`ChannelView::key`).
    pub channel: String,
    /// The message in the conversation of that channel
    /// (`MessageView::message_id`), which opens at it with
    /// `WindowStart::Message`.
    pub message_id: String,
}

/// Whom or what a member reports to the owner and admins of a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportTarget {
    /// A member as such.
    Member {
        /// Their handle (`MemberEntry::handle`, `MessageSender::member_id`);
        /// also of somebody who has left since.
        handle: String,
    },
    /// A message, and with it whoever sent it.
    Message {
        /// The message.
        message: ChannelMessage,
    },
}

/// Somebody in a report to the owner and admins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportPerson {
    /// Their handle, as in `MemberEntry::handle`; also of somebody who is no
    /// longer in the community.
    pub handle: String,
    /// The account: only for the owner and admins.
    pub user_id: Option<String>,
    /// The nickname in the community, if this phone knows it. It stays when
    /// they leave, and so does the picture.
    pub display_name: Option<String>,
    /// The picture, an `mxc://` URI, for fetching the picture only.
    pub avatar: Option<String>,
    /// The role; `None` for somebody who is no longer in the community.
    /// Without a login it is `None` for ordinary members as well: the phone
    /// keeps only who runs the community.
    pub role: Option<CommunityRole>,
}

/// A report that the user sent to the owner and admins of a community, as
/// their phone keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentReport {
    /// Opaque.
    pub report_id: String,
    /// Who was reported; `None` for a message for whose sender nobody
    /// vouches (`MessageContent::Unvouched`).
    pub reported: Option<ReportPerson>,
    /// The message it is about, if it is about one.
    pub message: Option<ChannelMessage>,
    /// Why.
    pub reason: ReportReason,
    /// What the user added.
    pub comment: Option<String>,
    /// When, milliseconds since the Unix epoch.
    pub sent_at_ms: i64,
    /// How far it is.
    pub state: SentReportState,
    /// Whom it is for, the owner first. Those who became admins while it was
    /// under way are among them; those who are none any more only when it
    /// went out to them before.
    pub recipients: Vec<ReportRecipient>,
}

/// How far a report to the owner and admins is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentReportState {
    /// No app has confirmed yet that it has the report. The phone sends it
    /// again on its own, for a week.
    Pending,
    /// The app of at least one of them has it.
    Arrived,
    /// No app confirmed it for a week, and the phone sends it no more. The
    /// app says so and offers to report the community to the operators
    /// instead ([`ReportsApi`]). It is a notice, too
    /// (`NoticeKind::ReportUnanswered`).
    Unanswered,
}

/// One of those whom a report is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportRecipient {
    /// Who.
    pub person: ReportPerson,
    /// Whether they got it.
    pub delivery: ReportDelivery,
}

/// How far a report is on its way to one of those whom it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportDelivery {
    /// It has not gone out to them yet: there is no network, a server does
    /// not answer, or they have no phone that could read it. This phone sends
    /// it as soon as it can.
    Waiting,
    /// It went out; their app has not confirmed yet that it has it.
    Sent,
    /// Their app has it. Whether they have read it nobody knows.
    Arrived,
    /// They do not get it, because this phone cannot be sure who they are.
    HeldBack {
        /// Why, with one of the codes under "Who gets the earlier messages"
        /// in [`crate::api::community`]. For `USIR_COMMUNITY_IDENTITY_CHANGED`
        /// and `USIR_COMMUNITY_IDENTITY_NO_RECORD` the app says that this
        /// person did not get the report and why, and calls
        /// `Community::confirm_recipient` once the user is sure of them. The
        /// other reasons pass by themselves or not at all.
        error: UsirError,
    },
}

/// A report that the owner or an admin of a community got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedReport {
    /// Opaque.
    pub report_id: String,
    /// Who reports.
    pub reporter: ReportPerson,
    /// Who is reported; `None` for a message for whose sender nobody vouches
    /// (`MessageContent::Unvouched`).
    pub reported: Option<ReportPerson>,
    /// The message it is about, if it is about one. The report says only
    /// which one; the app shows it in its channel, where it may have been
    /// taken back since.
    pub message: Option<ChannelMessage>,
    /// Whether only the reporter says that this message was there, and who
    /// sent it: this phone does not have it, and neither has the server (any
    /// more). The app says so next to the report.
    pub unconfirmed: bool,
    /// Why.
    pub reason: ReportReason,
    /// What the reporter added.
    pub comment: Option<String>,
    /// When the reporter sent it, by the clock of their phone, milliseconds
    /// since the Unix epoch.
    pub sent_at_ms: i64,
    /// When it came in, milliseconds since the Unix epoch.
    pub received_at_ms: i64,
    /// Whether the user has dealt with it (`Community::set_report_done`).
    pub done: bool,
}

/// A change to the list of reports that came in; see the rules of lists in
/// `crate::api`. The one that came in last comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceivedReportListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every report, in order.
        items: Vec<ReceivedReport>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new report.
        item: ReceivedReport,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The report as it is now.
        item: ReceivedReport,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// What the user reports to the operators of servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperatorReportTarget {
    /// A community itself: one that the user is in, or was in until they
    /// left or were put out, also a dissolved one while it is in the list;
    /// one that they were invited to; or one that they only see in the
    /// directory or by its link.
    Community {
        /// The community.
        community_id: String,
        /// The messages that go with the report.
        messages: Vec<ChannelMessage>,
    },
    /// Harassment in a private chat, or by the request for one: before and
    /// after it was declined, and after one of the two left.
    Chat {
        /// The chat (`ChatSummary::chat_id`).
        chat_id: String,
        /// The messages that go with the report, by their IDs in the
        /// conversation.
        message_ids: Vec<String>,
        /// Whether the note goes with it that came with the request
        /// (`ChatRequest::note`), as long as this account has not accepted
        /// the request; from then on the note is a message of the
        /// conversation. It counts as one of the messages. No server has
        /// it, so the operators read what the user's phone says and are told
        /// that nobody else can confirm it; the receipt does not list it.
        note: bool,
    },
}

/// A report to the operators of servers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorReport {
    /// What it is about.
    pub target: OperatorReportTarget,
    /// Why.
    pub reason: ReportReason,
    /// What the user adds, at most 1000 characters. The operators read it as
    /// it is; the app advises against personal details.
    pub comment: Option<String>,
    /// Whether it also goes to the operator of the community's server, or
    /// of the server of the other account in the chat. On unless the user
    /// turns it off.
    pub forward: bool,
}

/// One of the operators who get a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorRecipient {
    /// Which one.
    pub kind: OperatorKind,
    /// The name of their server, to show. Empty for a directory that the
    /// account's server does not name.
    pub server_name: String,
}

/// What an operator who gets a report runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorKind {
    /// The server of the user's account.
    OwnServer,
    /// The server that the community is on.
    CommunityServer,
    /// The server of the other account in the private chat, the only one
    /// that can suspend it.
    PeerServer,
    /// The public directory, which the project runs: it can take the
    /// community off.
    Directory,
}

/// What became of a report to the operators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorReceipt {
    /// The number of the report on the account's server, for asking its
    /// operator about it.
    pub report_id: String,
    /// Who gets it: as [`ReportsApi::recipients`] said, unless something
    /// changed at the server in between.
    pub recipients: Vec<OperatorRecipient>,
    /// What the server found of each message, in the order of the report.
    pub messages: Vec<EvidenceCheck>,
}

/// What the account's server found of a message in a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceCheck {
    /// The message.
    pub message_id: String,
    /// What it found.
    pub result: EvidenceResult,
}

/// Whether the operators can rely on a message in a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceResult {
    /// The server has the message as well: they read what was sent.
    Verified,
    /// The message was taken back, or the server has nothing that a key from
    /// this phone opens. They see that the user named it, and not what it
    /// said.
    Failed,
    /// The server does not have it (any more): the same.
    NotFound,
    /// Nobody but this phone can say what it said: it went from phone to
    /// phone, the server has deleted it since, or the phone does not have its
    /// key any more. They read what the user's phone says, and are told that
    /// nobody else can confirm it. Only in private chats.
    Unverified,
}

/// A page of the reports that the user handed in to the operators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandedInPage {
    /// The reports, the newest first.
    pub items: Vec<HandedInReport>,
    /// Set while there is more: the `cursor` of the next page.
    pub next_cursor: Option<String>,
}

/// A report that the user handed in to the operators, as the account's
/// server has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandedInReport {
    /// As in [`OperatorReceipt::report_id`].
    pub report_id: String,
    /// What it is about.
    pub subject: HandedInSubject,
    /// Why.
    pub reason: ReportReason,
    /// When the server took it, milliseconds since the Unix epoch.
    pub at_ms: i64,
    /// As in [`OperatorReceipt::recipients`].
    pub recipients: Vec<OperatorRecipient>,
    /// What the operator of the account's server decided. `None` as long as
    /// they have not, and again when they take it up once more.
    pub decision: Option<OperatorDecision>,
}

/// What a report to the operators was about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandedInSubject {
    /// A community.
    Community {
        /// The community. This phone may know nothing of it: the user never
        /// was in it, or has deleted it from the phone.
        community_id: String,
        /// The name of the server that it is on, to show.
        server_name: String,
    },
    /// What somebody did in a private chat or by the request for one.
    Chat {
        /// The chat; `None` when this phone does not have it any more. The
        /// app then says no more than that it was a private chat: it must
        /// not show the account of somebody whom the user only knew from the
        /// member list of a community (`ChatSummary::peer_user_id`).
        chat_id: Option<String>,
    },
}

/// What the operator of the account's server decided about a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorDecision {
    /// What.
    pub outcome: OperatorOutcome,
    /// When, milliseconds since the Unix epoch.
    pub at_ms: i64,
}

/// What came of a report to the operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorOutcome {
    /// They did something about it.
    ActionTaken,
    /// They found nothing wrong.
    NothingWrong,
    /// They have looked at it. This version does not know the rest.
    Other,
}

/// See the module documentation.
#[frb(opaque)]
pub struct ReportsApi {
    core: Arc<Core>,
}

impl ReportsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// Who would get a report of `target`, the operator of the account's own
    /// server first; the messages in it do not matter here. The app asks
    /// again when the user turns `forward` on or off. Asks the account's
    /// server, which may first have to ask the other one, so it can take as
    /// long as joining a community there. Sends nothing.
    ///
    /// Fails with `USIR_CHAT_IDENTITY_UNCONFIRMED` for a private chat in which
    /// the user has to choose the peer first (`ChatAlert::PeerChoiceNeeded`).
    pub async fn recipients(
        &self,
        target: OperatorReportTarget,
        forward: bool,
    ) -> Result<Vec<OperatorRecipient>, UsirError> {
        reports::recipients(&self.core, target, forward).await
    }

    /// Hands a report in to the account's server, which passes it on.
    /// Returns once the server has it. After an error that may pass
    /// (`Network`, `Unavailable`) nobody knows whether it does; sending it
    /// again can make it two, which does no harm.
    ///
    /// Fails with `USIR_CLIENT_INVALID_INPUT`, with nothing sent, for a
    /// comment that is too long, for more than 20 messages, and for a
    /// message or a note of the user's own; and with
    /// `USIR_CHAT_IDENTITY_UNCONFIRMED` like [`Self::recipients`].
    pub async fn submit(&self, report: OperatorReport) -> Result<OperatorReceipt, UsirError> {
        reports::submit(&self.core, report).await
    }

    /// The reports that the user handed in, a page at a time, and what came
    /// of them. Keep asking with `next_cursor` while it is set. An account
    /// that the operator suspended may ask as well.
    ///
    /// `None` when the account's server is too old to tell. Its operator can
    /// be asked, with the number of the report.
    ///
    /// The first page counts as seen: the notice that the operator has decided
    /// about something goes (`NoticeKind::ReportDecided`).
    pub async fn handed_in(&self, cursor: Option<String>) -> Result<Option<HandedInPage>, UsirError> {
        reports::handed_in(&self.core, cursor).await
    }
}
