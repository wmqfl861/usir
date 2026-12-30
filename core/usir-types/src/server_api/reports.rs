// SPDX-License-Identifier: AGPL-3.0-only

//! Reports to the operators of servers (C3, `submitReport`,
//! `previewReportRecipients` and `listOwnReports` of
//! `client-governance.yaml`): of a community as such, and of harassment in a
//! direct chat. Those of a member or a message go to the owner and the admins
//! of the community instead, from device to device, and no server learns of
//! them (C4 `events/report/`).

use std::fmt;

use crate::crypto::MessageKey;
use crate::{CommunityRef, EventId, ReportReason, RoomId, Timestamp, UserId};

/// The most messages that go with one report.
pub const MAX_EVIDENCE: usize = 20;

/// The most characters of what the user adds to a report.
pub const MAX_COMMENT: usize = 1000;

/// The most characters of [`DirectMessage::body`].
pub const MAX_DIRECT_BODY: usize = 4000;

/// What a report to the operators is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportTarget {
    /// A community: one that the account is or was in or was invited to, one
    /// that it has only seen, and a dissolved one as long as the server has
    /// it.
    Community(CommunityRef),
    /// What another account did in a direct chat or by the request for one:
    /// before and after it was declined or taken back, and after one of the
    /// two left.
    Chat {
        /// The room of the chat.
        room_id: RoomId,
        /// The other account.
        user_id: UserId,
    },
}

/// A report to hand in.
#[derive(Clone, PartialEq, Eq)]
pub struct NewReport {
    /// What it is about.
    pub target: ReportTarget,
    /// Why.
    pub reason: ReportReason,
    /// What the user adds, at most [`MAX_COMMENT`] characters. Every operator
    /// who gets the report reads it as it is.
    pub comment: Option<String>,
    /// The messages that go with it, at most [`MAX_EVIDENCE`] in all, none
    /// twice, and none of a room that the account sent itself. An edit is a
    /// message of its own: for one that was edited, the first version and the
    /// last one.
    pub evidence: Vec<Evidence>,
    /// Whether the report also goes to the operator of the community's
    /// server, or of the server of the other account in the chat.
    pub forward: bool,
}

/// Messages that go with a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// End-to-end encrypted ones of one room, each with the key that opens
    /// it and no other
    /// ([`CryptoGateway::message_keys`](crate::CryptoGateway::message_keys)).
    Encrypted {
        /// The room.
        room_id: RoomId,
        /// The messages, at least one.
        messages: Vec<MessageKey>,
    },
    /// Ones of a room that are not encrypted: the server has their text.
    Plain {
        /// The room.
        room_id: RoomId,
        /// The messages, at least one.
        events: Vec<EventId>,
    },
    /// Ones of a direct chat that this device can only tell about, at least
    /// one: they went from device to device, the server has deleted them
    /// since, or this device does not have their keys. Nobody but this
    /// account can say that they are real, and the operators are told so.
    Direct(Vec<DirectMessage>),
}

/// A message of a direct chat, as this device has it.
#[derive(Clone, PartialEq, Eq)]
pub struct DirectMessage {
    /// Whether the other account sent it, not this one.
    pub from_reported: bool,
    /// When.
    pub ts: Timestamp,
    /// Its text, at most [`MAX_DIRECT_BODY`] characters. Of a picture or a
    /// file this is the name.
    pub body: String,
}

/// One of the operators who get a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportOperator {
    /// What they run.
    pub kind: OperatorKind,
    /// The name of their server. Empty for a directory that the account's
    /// server does not name.
    pub server_name: String,
}

/// What an operator who gets a report runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorKind {
    /// The server of the account.
    OwnServer,
    /// The server that the community was created on.
    CommunityServer,
    /// The server of the other account in the chat.
    PeerServer,
    /// The directory of communities.
    Directory,
}

/// What became of a report that the server took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportReceipt {
    /// Its number on this server.
    pub report_id: String,
    /// Who gets it, the operator of this server first.
    pub operators: Vec<ReportOperator>,
    /// What the server found of each message, in the order of
    /// [`NewReport::evidence`].
    pub evidence: Vec<EvidenceResult>,
}

/// What the server found of a message in a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceResult {
    /// It has the message, and the operators can read it.
    Verified,
    /// It has the message and cannot read it: it was deleted, or the key
    /// does not open it.
    Failed,
    /// It does not have the message, or not any more.
    NotFound,
    /// Nobody can tell: only the account says what it was
    /// ([`Evidence::Direct`]).
    Unverified,
}

/// A page of the reports that an account handed in, the newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnReports {
    /// The reports.
    pub reports: Vec<OwnReport>,
    /// Set while there is more: where the next page begins.
    pub next_cursor: Option<String>,
}

/// A report that the account handed in, as its server has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnReport {
    /// As in [`ReportReceipt::report_id`].
    pub report_id: String,
    /// What it is about.
    pub target: ReportTarget,
    /// Why.
    pub reason: ReportReason,
    /// When the server took it.
    pub at: Timestamp,
    /// As in [`ReportReceipt::operators`].
    pub operators: Vec<ReportOperator>,
    /// What the operator of the account's server decided: `None` as long as
    /// they have not, and again when they take it up once more.
    pub decision: Option<ReportDecision>,
}

/// What the operator of the account's server decided about a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportDecision {
    /// What.
    pub outcome: ReportOutcome,
    /// When.
    pub at: Timestamp,
}

/// What came of a report. The server never says what was done to whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportOutcome {
    /// Something was done about it.
    ActionTaken,
    /// Nothing wrong was found.
    NothingWrong,
    /// The operator has looked at it. This version does not know the rest.
    Other,
}

impl NewReport {
    /// How many messages go with it.
    pub fn messages(&self) -> usize {
        self.evidence.iter().map(Evidence::len).sum()
    }
}

impl Evidence {
    fn len(&self) -> usize {
        match self {
            Self::Encrypted { messages, .. } => messages.len(),
            Self::Plain { events, .. } => events.len(),
            Self::Direct(messages) => messages.len(),
        }
    }
}

impl fmt::Debug for NewReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            target,
            reason,
            comment,
            evidence,
            forward,
        } = self;
        f.debug_struct("NewReport")
            .field("target", target)
            .field("reason", reason)
            .field("comment", &comment.as_ref().map(|_| "…"))
            .field("evidence", evidence)
            .field("forward", forward)
            .finish()
    }
}

impl fmt::Debug for DirectMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { from_reported, ts, .. } = self;
        f.debug_struct("DirectMessage")
            .field("from_reported", from_reported)
            .field("ts", ts)
            .finish_non_exhaustive()
    }
}
