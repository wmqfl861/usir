// SPDX-License-Identifier: AGPL-3.0-only

//! The reports to the operators that a [`FakeServer`] takes: of communities
//! and chats, with messages of its [`FakeMatrix`]. What came in a test sees
//! with [`FakeServer::reports`], and it decides about them with
//! [`FakeServer::decide_report`].

use std::collections::BTreeSet;

use usir_types::server_api::reports::{MAX_COMMENT, MAX_DIRECT_BODY, MAX_EVIDENCE};
use usir_types::server_api::{
    Evidence, EvidenceResult, NewReport, OperatorKind, OwnReport, OwnReports, ReportDecision, ReportOperator,
    ReportOutcome, ReportReceipt, ReportTarget,
};
use usir_types::{EventId, RoomId, SecretBytes};

use super::communities::{is_room, is_server_name, is_text};
use super::*;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How many reports an account can hand in within a day.
const REPORTS_PER_DAY: usize = 20;
/// How many of them a page has.
const REPORTS_PER_PAGE: usize = 50;
/// Where the directory of communities is.
const DIRECTORY: &str = "directory.usir.test";

/// A report that a [`FakeServer`] took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenReport {
    /// Who reports: no other operator learns of it.
    pub reporter: UserId,
    /// When it came in.
    pub at: Timestamp,
    /// What it says.
    pub report: NewReport,
    /// What the server answered.
    pub receipt: ReportReceipt,
    /// What the operator decided.
    pub decision: Option<ReportDecision>,
}

impl FakeServer {
    /// The reports that this server took, the first one first.
    pub fn reports(&self) -> Vec<TakenReport> {
        self.lock().reports.clone()
    }

    /// The operator decides about the report `report_id`, or with `None`
    /// takes it up once more.
    pub fn decide_report(&self, report_id: &str, outcome: Option<ReportOutcome>) {
        let at = self.matrix.clock().now();
        let mut state = self.lock();
        let mut reports = state.reports.iter_mut();
        let report = reports.find(|taken| taken.receipt.report_id == report_id);
        report.expect("a report that this server took").decision =
            outcome.map(|outcome| ReportDecision { outcome, at });
    }
}

impl State {
    /// When the operator last decided about a report of `reporter`.
    pub(super) fn report_decided(&self, reporter: &UserId) -> Option<Timestamp> {
        let own = self.reports.iter().filter(|taken| taken.reporter == *reporter);
        own.filter_map(|taken| taken.decision).map(|decision| decision.at).max()
    }
}

impl FakeServerApi {
    pub(super) fn operators(&self, target: &ReportTarget, forward: bool) -> Result<Vec<ReportOperator>> {
        self.as_account(|state, _, reporter, _| {
            if !is_target(target) {
                return Err(invalid_param());
            }
            state.require_good_standing(reporter)?;
            self.recipients(state, reporter, target, forward)
        })
    }

    pub(super) fn submit(&self, report: &NewReport) -> Result<ReportReceipt> {
        self.as_account(|state, now, reporter, _| {
            let commented = report
                .comment
                .as_ref()
                .is_none_or(|comment| is_text(comment, MAX_COMMENT));
            if !commented || !is_target(&report.target) || !is_evidence(&report.evidence) {
                return Err(invalid_param());
            }
            state.require_good_standing(reporter)?;
            let theirs = state.reports.iter().filter(|taken| taken.reporter == *reporter);
            let mut lately = theirs.filter(|taken| now < taken.at.saturating_add(DAY));
            if let Some(first) = lately.nth_back(REPORTS_PER_DAY - 1) {
                let wait = first.at.saturating_add(DAY).saturating_duration_since(now);
                let wait = json!({ "retry_after_ms": wait.as_millis() as u64 });
                return Err(answer(429, M_LIMIT_EXCEEDED, wait));
            }
            let operators = self.recipients(state, reporter, &report.target, report.forward)?;
            let evidence = self.check(reporter, &report.target, &report.evidence)?;
            let receipt = ReportReceipt {
                report_id: format!("r_{}", URL_SAFE_NO_PAD.encode(made_up::<16>(self.number()))),
                operators,
                evidence,
            };
            state.reports.push(TakenReport {
                reporter: reporter.clone(),
                at: now,
                report: report.clone(),
                receipt: receipt.clone(),
                decision: None,
            });
            Ok(receipt)
        })
    }

    pub(super) fn reported(&self, cursor: Option<&str>) -> Result<OwnReports> {
        self.as_account(|state, _, reporter, _| {
            let own = state.reports.iter().rev().filter(|taken| taken.reporter == *reporter);
            // The page after the one that ended with this report.
            let mut own = own.skip_while(|taken| cursor.is_some_and(|after| taken.receipt.report_id != after));
            if cursor.is_some() && own.next().is_none() {
                return Err(invalid_param());
            }
            let mut page: Vec<_> = own.take(REPORTS_PER_PAGE + 1).collect();
            let more = page.len() > REPORTS_PER_PAGE;
            page.truncate(REPORTS_PER_PAGE);
            Ok(OwnReports {
                next_cursor: page.last().filter(|_| more).map(|last| last.receipt.report_id.clone()),
                reports: page.into_iter().map(TakenReport::for_reporter).collect(),
            })
        })
    }

    /// Who gets a report of `target`, if `reporter` can report it.
    fn recipients(
        &self,
        state: &State,
        reporter: &UserId,
        target: &ReportTarget,
        forward: bool,
    ) -> Result<Vec<ReportOperator>> {
        let matrix = &self.server.matrix;
        let own = self.server_name();
        let (kind, other, listed) = match target {
            ReportTarget::Community(community) => {
                let here = matrix.community(&community.space_id).is_some();
                if here != (community.server_name == own) {
                    return Err(refused(USIR_GOVERNANCE_TARGET_INVALID, json!({})));
                }
                let mut cards = matrix.listed_communities().into_iter();
                let listed = cards.any(|card| card.community == *community);
                (OperatorKind::CommunityServer, community.server_name.clone(), listed)
            }
            ReportTarget::Chat { room_id, user_id } => {
                let theirs = user_id != reporter && matrix.is_chat_of(room_id, [reporter, user_id]);
                let server_name = user_id.server_name().filter(|_| theirs);
                let server_name = server_name.ok_or_else(|| refused(USIR_GOVERNANCE_TARGET_INVALID, json!({})))?;
                (OperatorKind::PeerServer, server_name.to_owned(), false)
            }
        };
        let mut operators = vec![ReportOperator {
            kind: OperatorKind::OwnServer,
            server_name: own.clone(),
        }];
        if forward && other != own && !state.communities.is_blocked(&other) {
            operators.push(ReportOperator {
                kind,
                server_name: other,
            });
        }
        if listed && state.info.directory {
            operators.push(ReportOperator {
                kind: OperatorKind::Directory,
                server_name: DIRECTORY.to_owned(),
            });
        }
        Ok(operators)
    }

    /// What the server finds of each message.
    fn check(&self, reporter: &UserId, target: &ReportTarget, evidence: &[Evidence]) -> Result<Vec<EvidenceResult>> {
        let matrix = &self.server.matrix;
        let invalid = || refused(USIR_GOVERNANCE_EVIDENCE_INVALID, json!({}));
        // Whether the server has something of a room that can be cited.
        let has = |room: &RoomId| match target {
            ReportTarget::Community(community) => {
                let theirs = matrix.is_in_community(room, &community.space_id);
                theirs.map_or(Ok(false), |theirs| theirs.then_some(true).ok_or_else(invalid))
            }
            ReportTarget::Chat { room_id, .. } => (room == room_id).then_some(true).ok_or_else(invalid),
        };
        let find = |room: &RoomId, event: &EventId, given: Option<&SecretBytes>| {
            let Some(kept) = matrix.kept_event(room, event) else {
                return Ok(EvidenceResult::NotFound);
            };
            if kept.sender == *reporter {
                return Err(invalid());
            }
            Ok(match !kept.deleted && kept.key.as_ref() == given {
                true => EvidenceResult::Verified,
                false => EvidenceResult::Failed,
            })
        };
        let mut results = Vec::new();
        for entry in evidence {
            let (room, events): (_, Vec<_>) = match entry {
                Evidence::Encrypted { room_id, messages } => {
                    let events = messages.iter().map(|message| (&message.event_id, Some(&message.key)));
                    (room_id, events.collect())
                }
                Evidence::Plain { room_id, events } => (room_id, events.iter().map(|event| (event, None)).collect()),
                Evidence::Direct(messages) => {
                    if matches!(target, ReportTarget::Community(_)) {
                        return Err(invalid());
                    }
                    results.extend(messages.iter().map(|_| EvidenceResult::Unverified));
                    continue;
                }
            };
            let here = has(room)?;
            for (event, key) in events {
                results.push(if here {
                    find(room, event, key)?
                } else {
                    EvidenceResult::NotFound
                });
            }
        }
        Ok(results)
    }
}

impl TakenReport {
    /// What whoever handed it in learns of it.
    fn for_reporter(&self) -> OwnReport {
        OwnReport {
            report_id: self.receipt.report_id.clone(),
            target: self.report.target.clone(),
            reason: self.report.reason,
            at: self.at,
            operators: self.receipt.operators.clone(),
            decision: self.decision,
        }
    }
}

fn is_target(target: &ReportTarget) -> bool {
    match target {
        ReportTarget::Community(community) => is_server_name(&community.server_name) && is_room(&community.space_id),
        ReportTarget::Chat { room_id, user_id } => is_room(room_id) && user_id.server_name().is_some(),
    }
}

/// Whether it is as C3 has it, whatever the server finds.
fn is_evidence(evidence: &[Evidence]) -> bool {
    let mut cited = BTreeSet::new();
    let (mut messages, mut whole) = (0, true);
    for entry in evidence {
        let (room, events): (_, Vec<&EventId>) = match entry {
            Evidence::Encrypted { room_id, messages } => {
                (room_id, messages.iter().map(|message| &message.event_id).collect())
            }
            Evidence::Plain { room_id, events } => (room_id, events.iter().collect()),
            Evidence::Direct(direct) => {
                messages += direct.len();
                whole &= !direct.is_empty() && direct.iter().all(|message| is_text(&message.body, MAX_DIRECT_BODY));
                continue;
            }
        };
        messages += events.len();
        whole &= is_room(room) && !events.is_empty() && events.into_iter().all(|event| cited.insert(event));
    }
    whole && messages <= MAX_EVIDENCE
}
