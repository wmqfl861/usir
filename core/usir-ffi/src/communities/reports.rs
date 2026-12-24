// SPDX-License-Identifier: AGPL-3.0-only

//! The reports to the owner and the admins of a community as C1 has them
//! ([`crate::api::reports`]): whom or what the app reports, and who is who
//! in what it shows of them.

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_community::view::{CommunityView, Sender};
use usir_community::{
    Engine, KeptCommunities, ReceivedReport, ReportDelivery, ReportTarget, ReportedMessage, Role, SentReport,
    SentReportState,
};
use usir_core::online::changes_only;
use usir_types::{CommunityRef, EventId, RoomId, Timestamp, UserId, UsirError};

use super::live::{changed_reports, in_one};
use super::shown::same_names;
use crate::api::reports as c1;
use crate::core::Core;
use crate::lists::batches;

same_names! {
    SentReportState => c1::SentReportState { Pending, Arrived, Unanswered }
}

/// The account that the app names by `handle`.
pub(crate) fn member(engine: &Engine, space: &RoomId, handle: &str) -> Result<UserId, UsirError> {
    let member = engine.member(space, handle);
    member.ok_or_else(|| UsirError::not_found("no such member"))
}

/// Whom or what the user reports.
pub(crate) fn target(engine: &Engine, space: &RoomId, target: c1::ReportTarget) -> Result<ReportTarget, UsirError> {
    Ok(match target {
        c1::ReportTarget::Member { handle } => ReportTarget::Member(member(engine, space, &handle)?),
        c1::ReportTarget::Message { message } => ReportTarget::Message(ReportedMessage {
            channel_key: message.channel,
            event_id: EventId::new(message.message_id),
        }),
    })
}

/// Puts names to the accounts in the reports of one community. Only whoever
/// runs it, as `view` says, sees the accounts themselves.
fn names(
    view: Option<CommunityView>,
    sender: impl Fn(&UserId) -> Option<Sender>,
) -> impl Fn(&UserId) -> c1::ReportPerson {
    let sees_accounts = view.is_some_and(|view| view.role != Role::Member);
    move |user| {
        let sender = sender(user).unwrap_or_default();
        c1::ReportPerson {
            handle: sender.handle,
            user_id: sees_accounts.then(|| user.as_str().to_owned()),
            display_name: sender.display_name,
            avatar: sender.avatar,
            role: sender.role.map(Into::into),
        }
    }
}

/// The same with what the engine knows of them.
fn known(engine: &Engine, space: &RoomId) -> impl Fn(&UserId) -> c1::ReportPerson {
    names(engine.view(space), |user| engine.sender(space, user))
}

/// The people of `users`.
pub(crate) fn people(engine: &Engine, space: &RoomId, users: &[UserId]) -> Vec<c1::ReportPerson> {
    users.iter().map(known(engine, space)).collect()
}

/// A report that the user has just sent.
pub(crate) fn sent_now(engine: &Engine, space: &RoomId, report: SentReport) -> c1::SentReport {
    sent_report(report, &known(engine, space))
}

/// The reports that the user sent in one community: all of them again each
/// time.
pub(crate) fn sent(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<c1::SentReport>> {
    let (space, clock) = (community.space_id.clone(), core.clock.clone());
    let lists = core.online.follow(move |present| {
        let engine = |engine: &Engine, space: &RoomId| {
            let named = known(engine, space);
            let sent = engine.sent_reports(space).into_iter();
            sent.map(|report| sent_report(report, &named)).collect()
        };
        let kept = |kept: &KeptCommunities, space: &RoomId, now: Timestamp| {
            let named = names(kept.view(space, now), |user| kept.sender(space, user));
            let sent = kept.sent_reports(space).into_iter();
            sent.map(|report| sent_report(report, &named)).collect()
        };
        in_one(present, &space, &clock, changed_reports, engine, kept)
    });
    changes_only(lists).boxed()
}

/// The reports that came in for the owner or an admin of one community.
pub(crate) fn received(core: &Core, community: &CommunityRef) -> BoxStream<'static, Vec<c1::ReceivedReportListDiff>> {
    let (space, clock) = (community.space_id.clone(), core.clock.clone());
    core.online.follow(move |present| {
        let engine = |engine: &Engine, space: &RoomId| {
            let named = known(engine, space);
            let received = engine.received_reports(space).into_iter();
            received.map(|report| received_report(report, &named)).collect()
        };
        let kept = |kept: &KeptCommunities, space: &RoomId, now: Timestamp| {
            let named = names(kept.view(space, now), |user| kept.sender(space, user));
            let received = kept.received_reports(space).into_iter();
            received.map(|report| received_report(report, &named)).collect()
        };
        let lists = in_one(present, &space, &clock, changed_reports, engine, kept);
        batches(lists, |report: &c1::ReceivedReport| &report.report_id).boxed()
    })
}

fn sent_report(sent: SentReport, named: &impl Fn(&UserId) -> c1::ReportPerson) -> c1::SentReport {
    let report = sent.report;
    let recipients = sent.recipients.into_iter();
    c1::SentReport {
        report_id: report.report_id,
        reported: report.user_id.as_ref().map(named),
        message: report.message.map(Into::into),
        reason: report.reason.into(),
        comment: report.comment,
        sent_at_ms: report.sent.as_millis(),
        state: sent.state.into(),
        recipients: recipients
            .map(|(user, delivery)| c1::ReportRecipient {
                person: named(&user),
                delivery: delivery.into(),
            })
            .collect(),
    }
}

pub(super) fn received_report(
    received: ReceivedReport,
    named: &impl Fn(&UserId) -> c1::ReportPerson,
) -> c1::ReceivedReport {
    let report = received.report;
    c1::ReceivedReport {
        report_id: received.id,
        reporter: named(&received.reporter),
        // Who the report says it was does not count.
        reported: received.reported.as_ref().map(named),
        message: report.message.map(Into::into),
        unconfirmed: received.unconfirmed,
        reason: report.reason.into(),
        comment: report.comment,
        sent_at_ms: report.sent.as_millis(),
        received_at_ms: received.received.as_millis(),
        done: received.done,
    }
}

impl From<ReportedMessage> for c1::ChannelMessage {
    fn from(message: ReportedMessage) -> Self {
        Self {
            channel: message.channel_key,
            message_id: message.event_id.into_string(),
        }
    }
}

impl From<ReportDelivery> for c1::ReportDelivery {
    fn from(delivery: ReportDelivery) -> Self {
        match delivery {
            ReportDelivery::Waiting => Self::Waiting,
            ReportDelivery::Sent => Self::Sent,
            ReportDelivery::Arrived => Self::Arrived,
            ReportDelivery::HeldBack(error) => Self::HeldBack { error },
        }
    }
}
