// SPDX-License-Identifier: AGPL-3.0-only

//! Why something is reported.

use serde::{Deserialize, Serialize};

/// The reason of a report: `ReportReason` of C3
/// (`contracts/http/client-governance.yaml`), for those to the operators of
/// servers as well as for those to the owner and admins of a community (C4
/// `contracts/events/report/`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
    /// Something else, or a reason this version does not know yet.
    #[serde(other)]
    Other,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_reason_has_its_name() {
        let names = [
            "spam",
            "scam",
            "harassment",
            "hate",
            "violence",
            "sexual",
            "minors",
            "illegal",
            "impersonation",
            "other",
        ];
        let reasons = names.map(|name| serde_json::from_value::<ReportReason>(json!(name)).expect("a reason"));
        for (index, (name, reason)) in names.into_iter().zip(reasons).enumerate() {
            assert_eq!(json!(reason), json!(name));
            assert!(!reasons[..index].contains(&reason), "{name}");
        }
        let newer: ReportReason = serde_json::from_value(json!("new_reason")).expect("a later one");
        assert_eq!(newer, ReportReason::Other);
    }
}
