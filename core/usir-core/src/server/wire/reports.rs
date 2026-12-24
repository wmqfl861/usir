// SPDX-License-Identifier: AGPL-3.0-only

//! Reports to the operators, as `client-governance.yaml` has them, and what
//! the server answers.

use serde::Deserialize;
use serde_json::{Value, json};
use usir_security::account_id::is_server_name;
use usir_security::b64;
use usir_types::server_api::{
    Evidence, EvidenceResult, NewReport, OperatorKind, ReportOperator, ReportReceipt, ReportTarget, ServerAddress,
};
use usir_types::{EventId, Result};

use super::Answer;

/// `ReportTarget`.
pub(crate) fn target(target: &ReportTarget) -> Value {
    match target {
        ReportTarget::Community(community) => json!({ "kind": "community", "community": community }),
        ReportTarget::Chat { room_id, user_id } => json!({ "kind": "dm", "room_id": room_id, "user_id": user_id }),
    }
}

/// `EvidenceSubmission`.
pub(crate) fn evidence(evidence: &Evidence) -> Value {
    match evidence {
        Evidence::Encrypted { room_id, messages } => {
            let events = messages.iter().map(|message| {
                let key = b64::encode(message.key.expose());
                json!({ "event_id": message.event_id, "message_key": key })
            });
            json!({ "type": "megolm", "room_id": room_id, "events": events.collect::<Vec<_>>() })
        }
        Evidence::Plain { room_id, events } => json!({ "type": "room", "room_id": room_id, "event_ids": events }),
        Evidence::Direct(messages) => {
            let messages = messages.iter().map(|message| {
                let from = if message.from_reported { "reported" } else { "reporter" };
                json!({ "from": from, "ts": message.ts, "body": message.body })
            });
            json!({ "type": "direct", "messages": messages.collect::<Vec<_>>() })
        }
    }
}

/// Who gets a report.
#[derive(Deserialize)]
pub(crate) struct Recipients {
    recipients: Vec<Recipient>,
}

#[derive(Deserialize)]
struct Recipient {
    kind: String,
    server_name: Option<String>,
}

/// A report that the server took.
#[derive(Deserialize)]
pub(crate) struct Receipt {
    report_id: String,
    recipients: Vec<Recipient>,
    evidence: Vec<Checked>,
}

#[derive(Deserialize)]
struct Checked {
    event_id: Option<String>,
    status: String,
}

impl Recipients {
    /// Who gets a report of `target`. `server` is the one that answered.
    pub(crate) fn check(
        self,
        answer: &Answer,
        server: &ServerAddress,
        target: &ReportTarget,
    ) -> Result<Vec<ReportOperator>> {
        operators(self.recipients, server, target).ok_or_else(|| answer.not_as_agreed("other operators"))
    }
}

impl Receipt {
    /// What became of `report`. `server` is the one that answered.
    pub(crate) fn check(self, answer: &Answer, server: &ServerAddress, report: &NewReport) -> Result<ReportReceipt> {
        if !is_report_id(&self.report_id) {
            return Err(answer.not_as_agreed("no report ID"));
        }
        let operators = operators(self.recipients, server, &report.target);
        let evidence = results(&self.evidence, &report.evidence);
        Ok(ReportReceipt {
            report_id: self.report_id,
            operators: operators.ok_or_else(|| answer.not_as_agreed("other operators"))?,
            evidence: evidence.ok_or_else(|| answer.not_as_agreed("results of other messages"))?,
        })
    }
}

/// `ReportId`: `r_` and 16 bytes.
fn is_report_id(id: &str) -> bool {
    id.strip_prefix("r_")
        .and_then(b64::decode)
        .is_some_and(|id| id.len() == 16)
}

/// The operators, if a report of `target` can go to all of them; that of
/// `server` gets every one and comes first.
fn operators(recipients: Vec<Recipient>, server: &ServerAddress, target: &ReportTarget) -> Option<Vec<ReportOperator>> {
    let recipients = recipients.into_iter();
    let operators: Option<Vec<_>> = recipients.map(|one| operator(one, server, target)).collect();
    operators.filter(|all| all.first().is_some_and(|first| first.kind == OperatorKind::OwnServer))
}

/// The server's name may be missing where the report says it.
fn operator(recipient: Recipient, server: &ServerAddress, target: &ReportTarget) -> Option<ReportOperator> {
    let (kind, known) = match (recipient.kind.as_str(), target) {
        ("this_server", _) => (OperatorKind::OwnServer, Some(server.name.as_str())),
        ("community_server", ReportTarget::Community(community)) => {
            (OperatorKind::CommunityServer, Some(community.server_name.as_str()))
        }
        ("peer_server", ReportTarget::Chat { user_id, .. }) => (OperatorKind::PeerServer, Some(user_id.server_name()?)),
        ("directory", ReportTarget::Community(_)) => (OperatorKind::Directory, None),
        _ => return None,
    };
    let given = recipient.server_name.filter(|name| is_server_name(name));
    let server_name = match known {
        Some(known) if given.as_ref().is_some_and(|given| given != known) => return None,
        Some(known) => known.to_owned(),
        None => given.unwrap_or_default(),
    };
    Some(ReportOperator { kind, server_name })
}

/// What the server found of each message, if it says so of these and no
/// others.
fn results(checked: &[Checked], evidence: &[Evidence]) -> Option<Vec<EvidenceResult>> {
    let cited: Vec<Option<&EventId>> = evidence.iter().flat_map(events).collect();
    if checked.len() != cited.len() {
        return None;
    }
    let results = checked.iter().zip(cited).map(|(checked, cited)| {
        let of = checked.event_id.as_deref();
        if of.is_some() && of != cited.map(EventId::as_str) {
            return None;
        }
        match checked.status.as_str() {
            "verified" => Some(EvidenceResult::Verified),
            "failed" => Some(EvidenceResult::Failed),
            "not_found" => Some(EvidenceResult::NotFound),
            "unverified" => Some(EvidenceResult::Unverified),
            _ => None,
        }
    });
    results.collect()
}

/// The event of each message; `None` for one that went from device to
/// device.
fn events(evidence: &Evidence) -> Vec<Option<&EventId>> {
    match evidence {
        Evidence::Encrypted { messages, .. } => messages.iter().map(|message| Some(&message.event_id)).collect(),
        Evidence::Plain { events, .. } => events.iter().map(Some).collect(),
        Evidence::Direct(messages) => messages.iter().map(|_| None).collect(),
    }
}
