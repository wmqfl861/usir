// SPDX-License-Identifier: AGPL-3.0-only

//! What C1 hands in to the operators of servers ([`crate::api::reports`]),
//! as the account's server takes it, and what that answers.

use usir_types::server_api::reports::{MAX_COMMENT, MAX_EVIDENCE};
use usir_types::{UsirError, server_api};

use crate::api::reports;
use crate::communities::named;

/// What a report is about. The messages in it are no part of that.
pub(crate) fn target(target: &reports::OperatorReportTarget) -> Result<server_api::ReportTarget, UsirError> {
    match target {
        reports::OperatorReportTarget::Community { community_id, .. } => {
            Ok(server_api::ReportTarget::Community(named(community_id)?))
        }
        reports::OperatorReportTarget::Chat { .. } => {
            Err(UsirError::unsupported("private chats cannot be reported yet"))
        }
    }
}

/// A report to hand in.
pub(crate) fn new_report(report: reports::OperatorReport) -> Result<server_api::NewReport, UsirError> {
    let messages = match &report.target {
        reports::OperatorReportTarget::Community { messages, .. } => messages.len(),
        reports::OperatorReportTarget::Chat { message_ids, note, .. } => message_ids.len() + usize::from(*note),
    };
    if messages > MAX_EVIDENCE {
        return Err(UsirError::invalid_input("too many messages"));
    }
    let comment = report.comment.as_deref().map(str::trim);
    let comment = comment.filter(|comment| !comment.is_empty());
    if comment.is_some_and(|comment| comment.chars().count() > MAX_COMMENT) {
        return Err(UsirError::invalid_input("the comment is too long"));
    }
    let target = target(&report.target)?;
    if messages > 0 {
        return Err(UsirError::unsupported("messages cannot go with a report yet"));
    }
    Ok(server_api::NewReport {
        target,
        reason: report.reason.into(),
        comment: comment.map(str::to_owned),
        evidence: Vec::new(),
        forward: report.forward,
    })
}

/// What became of a report without messages.
pub(crate) fn receipt(receipt: server_api::ReportReceipt) -> reports::OperatorReceipt {
    reports::OperatorReceipt {
        report_id: receipt.report_id,
        recipients: recipients(receipt.operators),
        messages: Vec::new(),
    }
}

/// Those who get a report.
pub(crate) fn recipients(operators: Vec<server_api::ReportOperator>) -> Vec<reports::OperatorRecipient> {
    let shown = |operator: server_api::ReportOperator| reports::OperatorRecipient {
        kind: match operator.kind {
            server_api::OperatorKind::OwnServer => reports::OperatorKind::OwnServer,
            server_api::OperatorKind::CommunityServer => reports::OperatorKind::CommunityServer,
            server_api::OperatorKind::PeerServer => reports::OperatorKind::PeerServer,
            server_api::OperatorKind::Directory => reports::OperatorKind::Directory,
        },
        server_name: operator.server_name,
    };
    operators.into_iter().map(shown).collect()
}

impl From<reports::ReportReason> for usir_types::ReportReason {
    fn from(reason: reports::ReportReason) -> Self {
        match reason {
            reports::ReportReason::Spam => Self::Spam,
            reports::ReportReason::Scam => Self::Scam,
            reports::ReportReason::Harassment => Self::Harassment,
            reports::ReportReason::Hate => Self::Hate,
            reports::ReportReason::Violence => Self::Violence,
            reports::ReportReason::Sexual => Self::Sexual,
            reports::ReportReason::Minors => Self::Minors,
            reports::ReportReason::Illegal => Self::Illegal,
            reports::ReportReason::Impersonation => Self::Impersonation,
            reports::ReportReason::Other => Self::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use usir_types::error_codes::USIR_GOVERNANCE_TARGET_INVALID;
    use usir_types::{CommunityRef, ErrorKind, JoinMode, RoomId};

    use super::*;
    use crate::api::reports::{
        ChannelMessage, OperatorKind, OperatorRecipient, OperatorReport, OperatorReportTarget, ReportReason, ReportsApi,
    };
    use crate::session::tests::World;

    const ELSEWHERE: &str = "other.usir.test";

    /// A community on another server.
    fn book_club(world: &World) -> CommunityRef {
        let community = CommunityRef {
            server_name: ELSEWHERE.to_owned(),
            space_id: RoomId::new("!book"),
        };
        let shown = server_api::CommunityPreview {
            name: "读书会".to_owned(),
            avatar: None,
            member_count: 7,
            max_members: None,
            join_mode: JoinMode::Open,
            join_question: None,
            dissolves: None,
        };
        world.server.add_community_elsewhere(&community, Some(shown));
        community
    }

    fn about(community_id: String) -> OperatorReport {
        OperatorReport {
            target: OperatorReportTarget::Community {
                community_id,
                messages: Vec::new(),
            },
            reason: ReportReason::Scam,
            comment: None,
            forward: true,
        }
    }

    #[tokio::test]
    async fn a_community_is_reported_to_the_operators() {
        let world = World::new();
        let phone = world.phone().await;
        phone.log_in(&world, "alice@mail.test").await;
        let api = ReportsApi::new(phone.core.clone());
        let community = book_club(&world);
        let operator = |kind, server_name: &str| OperatorRecipient {
            kind,
            server_name: server_name.to_owned(),
        };
        let own = operator(OperatorKind::OwnServer, "fake.usir.test");
        let both = [own.clone(), operator(OperatorKind::CommunityServer, ELSEWHERE)];
        let report = about(community.id());
        let shown = api.recipients(report.target.clone(), true).await.unwrap();
        assert_eq!(shown, both);
        let shown = api.recipients(report.target.clone(), false).await.unwrap();
        assert_eq!(shown, both[..1]);
        assert_eq!(world.server.reports(), []);

        let receipt = api
            .submit(OperatorReport {
                comment: Some("  要我先交钱 \n".to_owned()),
                ..report.clone()
            })
            .await
            .unwrap();
        let blank = OperatorReport {
            comment: Some(" \n".to_owned()),
            forward: false,
            ..report
        };
        let kept = api.submit(blank).await.unwrap();
        assert_eq!((&receipt.recipients[..], &receipt.messages[..]), (&both[..], &[][..]));
        assert_eq!(kept.recipients, [own]);
        let taken = world.server.reports();
        let numbers = taken.iter().map(|taken| &taken.receipt.report_id);
        assert!(numbers.eq([&receipt.report_id, &kept.report_id]));
        let expected = [(Some("要我先交钱"), true), (None, false)].map(|(comment, forward)| server_api::NewReport {
            target: server_api::ReportTarget::Community(community.clone()),
            reason: usir_types::ReportReason::Scam,
            comment: comment.map(str::to_owned),
            evidence: Vec::new(),
            forward,
        });
        assert!(taken.iter().map(|taken| &taken.report).eq(&expected));
    }

    #[tokio::test]
    async fn what_cannot_be_reported_is_not_handed_in() {
        let world = World::new();
        let phone = world.phone().await;
        let api = ReportsApi::new(phone.core.clone());
        let community = book_club(&world);
        let report = about(community.id());
        assert_eq!(api.submit(report.clone()).await.unwrap_err(), UsirError::no_session());
        phone.log_in(&world, "alice@mail.test").await;

        let nowhere = CommunityRef {
            space_id: RoomId::new("!none"),
            server_name: "fake.usir.test".to_owned(),
        };
        let message = ChannelMessage {
            channel: "general".to_owned(),
            message_id: "$spam".to_owned(),
        };
        let with = |messages| OperatorReport {
            target: OperatorReportTarget::Community {
                community_id: community.id(),
                messages: vec![message.clone(); messages],
            },
            ..report.clone()
        };
        let chat = |messages, note| OperatorReport {
            target: OperatorReportTarget::Chat {
                chat_id: "dm/!chat".to_owned(),
                message_ids: vec!["$spam".to_owned(); messages],
                note,
            },
            ..report.clone()
        };
        let commented = |characters| OperatorReport {
            comment: Some("好".repeat(characters)),
            ..report.clone()
        };
        for (refused, kind) in [
            (about("读书会".to_owned()), ErrorKind::InvalidInput),
            (commented(1001), ErrorKind::InvalidInput),
            (with(21), ErrorKind::InvalidInput),
            (with(20), ErrorKind::Unsupported),
            (chat(20, true), ErrorKind::InvalidInput),
            (chat(20, false), ErrorKind::Unsupported),
            (chat(0, true), ErrorKind::Unsupported),
        ] {
            let error = api.submit(refused.clone()).await.unwrap_err();
            assert_eq!(error.kind, kind, "{refused:?}");
        }
        for error in [
            api.recipients(about(nowhere.id()).target, true).await.unwrap_err(),
            api.submit(about(nowhere.id())).await.unwrap_err(),
        ] {
            assert_eq!(error.code, USIR_GOVERNANCE_TARGET_INVALID);
        }
        assert_eq!(world.server.reports(), []);
        api.submit(commented(1000)).await.unwrap();
    }

    #[test]
    fn every_reason_stays_what_it_is() {
        use ReportReason::*;
        let reasons = [
            Spam,
            Scam,
            Harassment,
            Hate,
            Violence,
            Sexual,
            Minors,
            Illegal,
            Impersonation,
            Other,
        ];
        for reason in reasons {
            let handed_in = usir_types::ReportReason::from(reason);
            assert_eq!(format!("{handed_in:?}"), format!("{reason:?}"));
        }
    }
}
