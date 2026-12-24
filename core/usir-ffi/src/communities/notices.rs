// SPDX-License-Identifier: AGPL-3.0-only

//! What waits for the user in the communities that they run or reported
//! something in, as the app's notices.

use std::future::ready;

use futures::StreamExt;
use futures::stream::{BoxStream, once};
use usir_community::{Engine, REPORT_SEEN_TO_FOR, SentReportState};
use usir_core::online::{Present, changes_only};
use usir_types::{RoomId, Timestamp};

use super::live::{changed_reports, of_each};
use crate::api::app::{Notice, NoticeKind};
use crate::core::Core;

/// The notices of all communities, the latest first. One community has at
/// most one of a kind, however many wait there, because a notice leads to the
/// page that has them all. Without a login nobody can deal with any of it.
pub(crate) fn notices(core: &Core) -> BoxStream<'static, Vec<Notice>> {
    let lists = core.online.follow(|present| match present {
        Present::Nothing | Present::Kept(_) => once(ready(Vec::new())).boxed(),
        Present::AtWork(modules) => of_each(modules.communities, changed_reports, of_one, |notices| {
            let mut all: Vec<Notice> = notices.flatten().cloned().collect();
            all.sort_by(|one, other| (other.created_at_ms, &one.id).cmp(&(one.created_at_ms, &other.id)));
            all
        }),
    });
    changes_only(lists).boxed()
}

/// Those of one community, each with the time of the last thing that it is
/// about.
fn of_one(engine: &Engine, space: &RoomId) -> Option<Vec<Notice>> {
    let community_id = engine.view(space)?.community.id();
    let applications = engine.applications(space).unwrap_or_default().into_iter();
    // An application that came along without a time is an old one.
    let applied = applications.map(|application| application.since.unwrap_or(Timestamp::UNIX_EPOCH));
    let received = engine.received_reports(space).into_iter();
    let received = received.filter(|report| !report.done).map(|report| report.received);
    let sent = engine.sent_reports(space).into_iter();
    let unanswered = sent
        .filter(|sent| sent.state == SentReportState::Unanswered)
        .map(|sent| sent.report.sent.saturating_add(REPORT_SEEN_TO_FOR));
    let latest = [
        (NoticeKind::JoinRequest, "join-request", applied.max()),
        (NoticeKind::Report, "report", received.max()),
        (NoticeKind::ReportUnanswered, "report-unanswered", unanswered.max()),
    ];
    let notices = latest.into_iter().filter_map(|(kind, name, at)| {
        Some(Notice {
            id: format!("{name}/{community_id}"),
            kind,
            subject_id: community_id.clone(),
            created_at_ms: at?.as_millis(),
        })
    });
    Some(notices.collect())
}
