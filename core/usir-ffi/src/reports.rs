// SPDX-License-Identifier: AGPL-3.0-only

//! What C1 hands in to the operators of servers ([`crate::api::reports`]),
//! as the account's server takes it, and what that answers.

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_community::ChannelView;
use usir_core::online::Modules;
use usir_dm::delivery::is_copy;
use usir_dm::engine::ChatState;
use usir_dm::view::{ChatView, read_chat};
use usir_types::archive::{Doubt, MessageRecord};
use usir_types::crypto::MessageKey;
use usir_types::error::ErrorParams;
use usir_types::matrix::RoomEvent;
use usir_types::matrix::codes::{EVENT_NOT_AS_SHOWN, ROOM_KEY_INDEX_UNAVAILABLE};
use usir_types::server_api::reports::{MAX_COMMENT, MAX_DIRECT_BODY, MAX_EVIDENCE};
use usir_types::server_api::{DirectMessage, Evidence};
use usir_types::{
    Archive, CommunityRef, ConversationId, ErrorKind, EventId, MessageId, RoomId, Timestamp, UserId, UsirError,
    server_api,
};

use crate::api::app::{Notice, NoticeKind};
use crate::api::reports;
use crate::chats;
use crate::communities::{named, same_names};
use crate::core::Core;

/// A message that goes with a report was taken back or is another one at the
/// server.
const MESSAGE_DIFFERS: &str = "USIR_REPORT_MESSAGE_DIFFERS";

/// Who would get a report.
pub(crate) async fn recipients(
    core: &Core,
    target: reports::OperatorReportTarget,
    forward: bool,
) -> Result<Vec<reports::OperatorRecipient>, UsirError> {
    let asked = core.online.with(|modules| async move {
        let target = match target {
            reports::OperatorReportTarget::Community { community_id, .. } => {
                server_api::ReportTarget::Community(named(&community_id)?)
            }
            reports::OperatorReportTarget::Chat { chat_id, .. } => Chat::read(&modules, chat_id).await?.target(),
        };
        modules.login.server.report_operators(&target, forward).await
    });
    Ok(operators(asked.await?))
}

/// Hands a report in, with its messages.
pub(crate) async fn submit(
    core: &Core,
    report: reports::OperatorReport,
) -> Result<reports::OperatorReceipt, UsirError> {
    let reports::OperatorReport {
        target,
        reason,
        comment,
        forward,
    } = report;
    let messages = match &target {
        reports::OperatorReportTarget::Community { messages, .. } => messages.len(),
        reports::OperatorReportTarget::Chat { message_ids, note, .. } => message_ids.len() + usize::from(*note),
    };
    if messages > MAX_EVIDENCE {
        return Err(UsirError::invalid_input("too many messages"));
    }
    let comment = comment.as_deref().map(str::trim).filter(|comment| !comment.is_empty());
    if comment.is_some_and(|comment| comment.chars().count() > MAX_COMMENT) {
        return Err(UsirError::invalid_input("the comment is too long"));
    }
    let comment = comment.map(str::to_owned);
    let handed_in = core.online.with(|modules| async move {
        let (target, cited) = match target {
            reports::OperatorReportTarget::Community { community_id, messages } => {
                let community = Community::read(&modules, named(&community_id)?).await;
                let mut cited = Vec::with_capacity(messages.len());
                for message in messages {
                    cited.push(community.message(message).await?);
                }
                (server_api::ReportTarget::Community(community.community), cited)
            }
            reports::OperatorReportTarget::Chat {
                chat_id,
                message_ids,
                note,
            } => {
                let chat = Chat::read(&modules, chat_id).await?;
                let mut cited = Vec::with_capacity(messages);
                for id in message_ids {
                    cited.push(chat.message(id).await?);
                }
                if note {
                    cited.push(chat.note()?);
                }
                (chat.target(), cited)
            }
        };
        let (ids, evidence): (Vec<_>, _) = cited.into_iter().map(|cited| (cited.id, cited.evidence)).unzip();
        let report = server_api::NewReport {
            target,
            reason: reason.into(),
            comment,
            evidence,
            forward,
        };
        let receipt = modules.login.server.submit_report(&report).await?;
        Ok((receipt, ids))
    });
    let (receipt, ids) = handed_in.await?;
    let checks = ids.into_iter().zip(receipt.evidence);
    let of_message = |(id, found): (Option<String>, server_api::EvidenceResult)| {
        Some(reports::EvidenceCheck {
            message_id: id?,
            result: found.into(),
        })
    };
    Ok(reports::OperatorReceipt {
        report_id: receipt.report_id,
        recipients: operators(receipt.operators),
        messages: checks.filter_map(of_message).collect(),
    })
}

/// That the operator of the account's server has decided about something that
/// the user reported, until they have seen what came of it. Without a login
/// nobody can look.
pub(crate) fn notices(core: &Core) -> BoxStream<'static, Vec<Notice>> {
    let notice = |at: Timestamp| Notice {
        id: "report-decided".to_owned(),
        kind: NoticeKind::ReportDecided,
        subject_id: String::new(),
        created_at_ms: at.as_millis(),
    };
    let decided = core.online.unseen_decision();
    decided.map(move |at| at.map(notice).into_iter().collect()).boxed()
}

/// What the user handed in, and what came of it. The first page tells them
/// about the latest decision.
pub(crate) async fn handed_in(core: &Core, cursor: Option<String>) -> Result<Option<reports::HandedInPage>, UsirError> {
    let (is_first, account) = (cursor.is_none(), core.account.clone());
    let asked = core.online.with(|modules| async move {
        // Whatever is decided from here on may be missing on the page.
        let known = account.state().report_decided;
        let Some(page) = modules.login.server.own_reports(cursor.as_deref()).await? else {
            return Ok((None, None));
        };
        let decided = page.reports.iter().filter_map(|report| report.decision);
        let latest = decided.map(|decision| decision.at).chain(known).max();
        let mut items = Vec::with_capacity(page.reports.len());
        for report in page.reports {
            items.push(reports::HandedInReport {
                report_id: report.report_id,
                subject: subject(&modules, report.target).await?,
                reason: report.reason.into(),
                at_ms: report.at.as_millis(),
                recipients: operators(report.operators),
                decision: report.decision.map(|decision| reports::OperatorDecision {
                    outcome: decision.outcome.into(),
                    at_ms: decision.at.as_millis(),
                }),
            });
        }
        let page = reports::HandedInPage {
            items,
            next_cursor: page.next_cursor,
        };
        Ok((Some(page), latest))
    });
    let (page, latest) = asked.await?;
    if let Some(latest) = latest.filter(|_| is_first) {
        // When that fails, the notice stays until the next time.
        let _ = core.online.mark_decided_seen(latest).await;
    }
    Ok(page)
}

/// What a report was about, as the app can show it.
async fn subject(modules: &Modules, target: server_api::ReportTarget) -> Result<reports::HandedInSubject, UsirError> {
    Ok(match target {
        server_api::ReportTarget::Community(community) => reports::HandedInSubject::Community {
            community_id: community.id(),
            server_name: community.server_name,
        },
        server_api::ReportTarget::Chat { room_id, .. } => {
            let id = ConversationId::of_direct_chat(&room_id);
            let chat = read_chat(&*modules.archive, &id).await?;
            reports::HandedInSubject::Chat {
                chat_id: chat.map(|chat| chat.id.to_string()),
            }
        }
    })
}

/// What the user picked for a report, as the server takes it.
struct Cited {
    /// The message; `None` for the note of a request, which is none yet.
    id: Option<String>,
    /// One message.
    evidence: Evidence,
}

/// A community that the user reports.
struct Community<'a> {
    modules: &'a Modules,
    community: CommunityRef,
    /// Its channels: none when the user was never in it.
    channels: Vec<ChannelView>,
}

impl<'a> Community<'a> {
    async fn read(modules: &'a Modules, community: CommunityRef) -> Self {
        let view = modules.communities.engine().await.view(&community.space_id);
        Self {
            modules,
            community,
            channels: view.map(|view| view.channels).unwrap_or_default(),
        }
    }

    /// A message of somebody else in one of the channels. The operators go by
    /// the server's copy, and get the key that opens it if it is encrypted.
    /// When there is none any more, they only learn that the user named it.
    async fn message(&self, message: reports::ChannelMessage) -> Result<Cited, UsirError> {
        let reports::ChannelMessage {
            channel,
            message_id: id,
        } = message;
        let channel = self.channels.iter().find(|known| known.key == channel);
        let room_id = channel.and_then(|channel| channel.room.clone());
        let room_id = room_id.ok_or_else(|| UsirError::not_found("no such channel"))?;
        let conversation = ConversationId::of_channel(&room_id);
        let archive = &self.modules.archive;
        let message = archive.message(&conversation, &MessageId::new(id.as_str())).await?;
        let message = message.ok_or_else(no_message)?;
        if message.sender == self.modules.user_id {
            return Err(UsirError::invalid_input("nobody reports a message of their own"));
        }
        let event = message.event_id.clone().ok_or_else(no_message)?;
        let is_open = message.marks().doubt == Some(Doubt::NotEncrypted);
        let keys = match is_open || message.recalled_by().is_some() {
            true => None,
            false => self.keys(&room_id, &event, &message).await?,
        };
        let evidence = match keys {
            Some(messages) => Evidence::Encrypted { room_id, messages },
            None => Evidence::Plain {
                room_id,
                events: vec![event],
            },
        };
        Ok(Cited { id: Some(id), evidence })
    }

    /// The key of `message`, which is `event` in `room`: `None` when there is
    /// nothing that it would open, because the server has the message
    /// unencrypted or does not have it any more.
    async fn keys(
        &self,
        room: &RoomId,
        event: &EventId,
        message: &MessageRecord,
    ) -> Result<Option<Vec<MessageKey>>, UsirError> {
        let device = &self.modules.login.device;
        let is_it = |copy: &RoomEvent| is_message(copy, message);
        let refused = match device
            .crypto
            .message_keys(room, std::slice::from_ref(event), &is_it)
            .await
        {
            Ok(keys) => return Ok(Some(keys)),
            Err(refused) => refused,
        };
        let differs_there = match refused.kind {
            _ if [EVENT_NOT_AS_SHOWN, ROOM_KEY_INDEX_UNAVAILABLE].contains(&refused.code.as_str()) => true,
            ErrorKind::InvalidInput => false,
            // Either the server does not show it, or this phone does not have
            // the key.
            ErrorKind::NotFound => match device.matrix.event(room, event).await {
                Ok(_) => true,
                Err(error) if error.kind == ErrorKind::NotFound => false,
                Err(error) => return Err(error),
            },
            _ => return Err(refused),
        };
        match differs_there {
            true => Err(differs(message.id.to_string())),
            false => Ok(None),
        }
    }
}

/// Whether `event`, as the server shows it now, is `message`, which the
/// archive has of a channel.
fn is_message(event: &RoomEvent, message: &MessageRecord) -> bool {
    let mut copy = MessageRecord {
        sender: event.sender.clone(),
        content: event.content.clone(),
        ..message.clone()
    };
    copy.remove_marks();
    let mut kept = message.clone();
    kept.remove_marks();
    copy == kept
}

/// A private chat that the user reports.
struct Chat<'a> {
    modules: &'a Modules,
    view: ChatView,
    peer: UserId,
    room_id: RoomId,
}

impl<'a> Chat<'a> {
    async fn read(modules: &'a Modules, chat_id: String) -> Result<Self, UsirError> {
        let view = chats::read(modules, chat_id).await?;
        let record = modules.archive.conversation(&view.id).await?;
        let room_id = record.and_then(|record| record.room_id);
        Ok(Self {
            modules,
            peer: view.peer.clone().ok_or_else(chats::no_peer)?,
            view,
            room_id: room_id.ok_or_else(|| UsirError::not_found("the private chat has no room"))?,
        })
    }

    fn target(&self) -> server_api::ReportTarget {
        server_api::ReportTarget::Chat {
            room_id: self.room_id.clone(),
            user_id: self.peer.clone(),
        }
    }

    /// A message of the other account. The operators go by the server's copy
    /// and get the key that opens it. Without one they can only be told what
    /// this phone has: for what went from phone to phone, for what the server
    /// has deleted by now, and for what this phone has no key of.
    async fn message(&self, id: String) -> Result<Cited, UsirError> {
        let Modules { archive, login, .. } = self.modules;
        let message = archive.message(&self.view.id, &MessageId::new(id.as_str())).await?;
        let message = message.filter(|message| !message.is_note());
        let message = message.ok_or_else(no_message)?;
        if message.sender != self.peer {
            return Err(UsirError::invalid_input(
                "only messages of the other account can be reported",
            ));
        }
        let room_id = self.room_id.clone();
        let evidence = match (&message.event_id, message.recalled_by()) {
            (None, None) => direct(message.timestamp, text(&message)),
            // Nothing of it is left, neither here nor there.
            (None, Some(_)) => return Err(differs(id)),
            (Some(event), Some(_)) => Evidence::Plain {
                room_id,
                events: vec![event.clone()],
            },
            (Some(event), None) => {
                let events = std::slice::from_ref(event);
                let is_it = |copy: &RoomEvent| is_copy(copy, &message);
                match login.device.crypto.message_keys(&room_id, events, &is_it).await {
                    Ok(messages) => Evidence::Encrypted { room_id, messages },
                    Err(error) if error.code == EVENT_NOT_AS_SHOWN => return Err(differs(id)),
                    Err(error) if matches!(error.kind, ErrorKind::NotFound | ErrorKind::InvalidInput) => {
                        direct(message.timestamp, text(&message))
                    }
                    Err(error) => return Err(error),
                }
            }
        };
        Ok(Cited { id: Some(id), evidence })
    }

    /// The note of a request that waits for the user's answer. It came from
    /// phone to phone.
    fn note(&self) -> Result<Cited, UsirError> {
        let request = self.view.request.as_ref();
        let note = request.and_then(|request| Some((request.at, request.note.as_ref()?)));
        let (at, note) = note.ok_or_else(|| UsirError::not_found("no request with a note"))?;
        if self.view.state != ChatState::Incoming {
            return Err(UsirError::invalid_input(
                "only the note of the other account can be reported",
            ));
        }
        Ok(Cited {
            id: None,
            evidence: direct(at, &note.text),
        })
    }
}

/// What the message says; of a picture or a file its name.
fn text(message: &MessageRecord) -> &str {
    message.content["body"].as_str().unwrap_or_default()
}

/// Something that nobody but this phone says the other account wrote.
fn direct(ts: Timestamp, body: &str) -> Evidence {
    Evidence::Direct(vec![DirectMessage {
        from_reported: true,
        ts,
        body: body.chars().take(MAX_DIRECT_BODY).collect(),
    }])
}

fn no_message() -> UsirError {
    UsirError::not_found("no such message")
}

fn differs(message_id: String) -> UsirError {
    let error = UsirError::new(
        ErrorKind::Conflict,
        MESSAGE_DIFFERS,
        "the server has another message than the one shown",
    );
    error.with_params(ErrorParams {
        message_id: Some(message_id),
        ..ErrorParams::default()
    })
}

/// Those who get a report.
fn operators(operators: Vec<server_api::ReportOperator>) -> Vec<reports::OperatorRecipient> {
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

same_names! {
    reports::ReportReason => usir_types::ReportReason {
        Spam, Scam, Harassment, Hate, Violence, Sexual, Minors, Illegal, Impersonation, Other,
    }
    usir_types::ReportReason => reports::ReportReason {
        Spam, Scam, Harassment, Hate, Violence, Sexual, Minors, Illegal, Impersonation, Other,
    }
    server_api::EvidenceResult => reports::EvidenceResult {
        Verified, Failed, NotFound, Unverified,
    }
    server_api::ReportOutcome => reports::OperatorOutcome {
        ActionTaken, NothingWrong, Other,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use serde_json::json;
    use usir_core::SystemClock;
    use usir_types::archive::{Mutation, RecalledBy, TimelineNote};
    use usir_types::error_codes::USIR_GOVERNANCE_TARGET_INVALID;
    use usir_types::{Clock, JoinMode};

    use super::*;
    use crate::api::chats::{ChatTarget, ChatsApi, NewChat};
    use crate::api::reports::{
        ChannelMessage, EvidenceCheck, EvidenceResult, HandedInPage, HandedInReport, HandedInSubject, OperatorDecision,
        OperatorKind, OperatorOutcome, OperatorRecipient, OperatorReport, OperatorReportTarget, ReportReason,
        ReportsApi,
    };
    use crate::session::tests::{Phone, Screen, World};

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
            (with(20), ErrorKind::NotFound),
            (chat(20, true), ErrorKind::InvalidInput),
            (chat(20, false), ErrorKind::NotFound),
            (chat(0, true), ErrorKind::NotFound),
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
        let no_chat = api.recipients(chat(0, false).target, true).await.unwrap_err();
        assert_eq!(no_chat.kind, ErrorKind::NotFound);
        assert_eq!(world.server.reports(), []);
        api.submit(commented(1000)).await.unwrap();
    }

    const NOTE: &str = "在吗";

    /// A private chat that Alice asked Bob for, on the phones of both.
    struct Asked {
        world: World,
        alice: Phone,
        bob: Phone,
        /// The accounts of the two.
        users: [String; 2],
        id: String,
    }

    impl Asked {
        async fn new() -> Self {
            let world = World::new();
            let [(alice, a), (bob, b)] = [logged_in(&world, "alice").await, logged_in(&world, "bob").await];
            let request = NewChat {
                target: ChatTarget::User { user_id: b.clone() },
                note: Some(NOTE.to_owned()),
                note_via_server_confirmed: false,
            };
            let id = ChatsApi::new(alice.core.clone()).start_chat(request).await.unwrap();
            let asked = Self {
                world,
                alice,
                bob,
                users: [a, b],
                id,
            };
            asked.is(&asked.bob, ChatState::Incoming).await;
            asked
        }

        /// The same, and Bob has agreed.
        async fn accepted() -> Self {
            let asked = Self::new().await;
            asked.accept().await;
            asked
        }

        async fn accept(&self) {
            let chats = ChatsApi::new(self.bob.core.clone());
            chats.accept_request(self.id.clone(), false).await.unwrap();
            for phone in [&self.alice, &self.bob] {
                self.is(phone, ChatState::Active).await;
            }
        }

        /// Waits until the chat is so on `phone`.
        async fn is(&self, phone: &Phone, state: ChatState) -> ChatView {
            let modules = modules(phone).await;
            for _ in 0..2000 {
                match chats::read(&modules, self.id.clone()).await {
                    Ok(chat) if chat.state == state => return chat,
                    _ => SystemClock.sleep(Duration::from_millis(5)).await,
                }
            }
            panic!("the chat does not become {state:?}");
        }

        async fn room(&self) -> RoomId {
            let modules = modules(&self.bob).await;
            Chat::read(&modules, self.id.clone()).await.unwrap().room_id
        }

        /// Alice writes that through the server. Gives it as Bob's phone has
        /// it.
        async fn writes(&self, number: u8, body: &str) -> MessageRecord {
            let id = message_id(number);
            let clock = self.world.clock.now();
            let content = json!({
                "msgtype": "m.text",
                "body": body,
                "org.usir.dm": { "v": 1, "id": id, "seq": number, "epoch": 1, "clock": clock },
            });
            let matrix = modules(&self.alice).await.login.device.matrix;
            matrix
                .send_message(&self.room().await, "org.usir.dm.msg", content)
                .await
                .unwrap();
            let (archive, chat) = (modules(&self.bob).await.archive, ConversationId::new(self.id.as_str()));
            for _ in 0..2000 {
                if let Some(message) = archive.message(&chat, &id).await.unwrap() {
                    return message;
                }
                SystemClock.sleep(Duration::from_millis(5)).await;
            }
            panic!("the message does not come");
        }

        /// Puts a message into the archive of Bob's phone.
        async fn keeps(&self, message: &MessageRecord) {
            let archive = modules(&self.bob).await.archive;
            archive
                .commit(vec![Mutation::PutMessage(message.clone())])
                .await
                .unwrap();
        }

        /// A report with these messages, and with the note of the request.
        fn report(&self, messages: &[MessageId], note: bool) -> OperatorReport {
            OperatorReport {
                target: OperatorReportTarget::Chat {
                    chat_id: self.id.clone(),
                    message_ids: messages.iter().map(ToString::to_string).collect(),
                    note,
                },
                reason: ReportReason::Harassment,
                comment: None,
                forward: true,
            }
        }
    }

    /// Somebody who can be written to.
    async fn logged_in(world: &World, name: &str) -> (Phone, String) {
        let phone = world.phone().await;
        let (_, user) = phone.log_in(world, &format!("{name}@mail.test")).await;
        modules(&phone).await.identity.set_up().await.unwrap();
        (phone, user.unwrap())
    }

    async fn modules(phone: &Phone) -> Modules {
        phone.core.online.with(|modules| async { Ok(modules) }).await.unwrap()
    }

    fn message_id(number: u8) -> MessageId {
        MessageId::new(format!("019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f{number:02x}"))
    }

    /// The operators read what the user picked, and are told what of it
    /// nobody else can confirm.
    #[tokio::test]
    async fn the_messages_of_a_private_chat_go_with_a_report() {
        let chat = Asked::accepted().await;
        let sent = chat.writes(1, "one").await;
        let (deleted, mut recalled) = (chat.writes(2, "two").await, chat.writes(3, "three").await);
        let room = chat.room().await;
        let event_of = |message: &MessageRecord| message.event_id.clone().unwrap();
        let alices = modules(&chat.alice).await.login.device.matrix;
        alices.redact(&room, &event_of(&deleted)).await.unwrap();
        recalled.recall(RecalledBy::Sender);
        // This one went from phone to phone.
        let mut long = MessageRecord {
            id: message_id(4),
            event_id: None,
            timestamp: Timestamp::from_millis(5),
            ..sent.clone()
        };
        long.content["body"] = json!("好".repeat(MAX_DIRECT_BODY + 1));
        // The server does not have this one any more. It is a picture, of
        // which only the name goes along.
        let mut old = MessageRecord {
            id: message_id(5),
            event_id: Some(EventId::new("$old")),
            timestamp: Timestamp::from_millis(3),
            ..sent.clone()
        };
        (old.content["msgtype"], old.content["body"]) = (json!("m.image"), json!("image.jpg"));
        for message in [&recalled, &long, &old] {
            chat.keeps(message).await;
        }

        let picked = [&long, &sent, &recalled, &deleted, &old].map(|message| message.id.clone());
        let report = chat.report(&picked, false);
        let api = ReportsApi::new(chat.bob.core.clone());
        let recipients = api.recipients(report.target.clone(), true).await.unwrap();
        let receipt = api.submit(report).await.unwrap();
        assert_eq!(receipt.recipients, recipients);
        let found = [
            EvidenceResult::Unverified,
            EvidenceResult::Verified,
            EvidenceResult::Failed,
            EvidenceResult::Unverified,
            EvidenceResult::Unverified,
        ];
        let checks = picked.iter().zip(found).map(|(message, result)| EvidenceCheck {
            message_id: message.to_string(),
            result,
        });
        assert_eq!(receipt.messages, checks.collect::<Vec<_>>());

        let taken = chat.world.server.reports().remove(0).report;
        let target = server_api::ReportTarget::Chat {
            room_id: room.clone(),
            user_id: UserId::new(chat.users[0].clone()),
        };
        assert_eq!(taken.target, target);
        let from_here = |message: &MessageRecord, body: String| {
            Evidence::Direct(vec![DirectMessage {
                from_reported: true,
                ts: message.timestamp,
                body,
            }])
        };
        let [first, second, third, fourth, last] = taken.evidence.try_into().unwrap();
        assert_eq!(first, from_here(&long, "好".repeat(MAX_DIRECT_BODY)));
        let Evidence::Encrypted { room_id, messages } = second else {
            panic!("the server has it");
        };
        let events: Vec<_> = messages.into_iter().map(|message| message.event_id).collect();
        assert_eq!((room_id, events), (room.clone(), vec![event_of(&sent)]));
        let events = vec![event_of(&recalled)];
        assert_eq!(third, Evidence::Plain { room_id: room, events });
        assert_eq!(fourth, from_here(&deleted, "two".to_owned()));
        assert_eq!(last, from_here(&old, "image.jpg".to_owned()));
    }

    #[tokio::test]
    async fn a_message_that_cannot_go_along_stops_the_report() {
        let chat = Asked::accepted().await;
        let sent = chat.writes(1, "one").await;
        let own = MessageRecord {
            id: message_id(2),
            sender: UserId::new(chat.users[1].clone()),
            ..sent.clone()
        };
        // The server has another message in the place of this one.
        let mut swapped = MessageRecord {
            id: message_id(3),
            ..sent.clone()
        };
        swapped.content["body"] = json!("three");
        let mut gone = MessageRecord {
            id: message_id(4),
            event_id: None,
            ..sent.clone()
        };
        gone.recall(RecalledBy::Sender);
        // A line between the messages is none.
        let line = MessageRecord::of_note(
            sent.conversation.clone(),
            message_id(5),
            sent.sender.clone(),
            sent.timestamp,
            TimelineNote::PeerLeft,
        );
        for message in [&own, &swapped, &gone, &line] {
            chat.keeps(message).await;
        }

        let api = ReportsApi::new(chat.bob.core.clone());
        for (messages, kind) in [
            (&[1, 2][..], ErrorKind::InvalidInput),
            (&[1, 5], ErrorKind::NotFound),
            (&[1, 9], ErrorKind::NotFound),
        ] {
            let messages: Vec<_> = messages.iter().copied().map(message_id).collect();
            let error = api.submit(chat.report(&messages, false)).await.unwrap_err();
            assert_eq!((error.kind, error.params), (kind, None));
        }
        for messages in [[1, 3, 4], [4, 3, 1]] {
            let first = messages.into_iter().find(|number| *number != 1);
            let error = api.submit(chat.report(&messages.map(message_id), false)).await;
            let error = error.unwrap_err();
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::Conflict, MESSAGE_DIFFERS)
            );
            let named = error.params.unwrap().message_id;
            assert_eq!(named, first.map(|number| message_id(number).into_string()));
        }
        assert_eq!(chat.world.server.reports(), []);

        // Whatever else keeps the phone from its key says nothing about it.
        let mut modules = modules(&chat.bob).await;
        modules.login.device.crypto = Arc::new(chat.world.matrix.client());
        let reported = Chat::read(&modules, chat.id.clone()).await.unwrap();
        let error = reported.message(sent.id.into_string()).await.err().unwrap();
        assert_eq!(error, UsirError::no_session());
    }

    #[tokio::test]
    async fn the_note_goes_with_a_report_until_the_request_is_accepted() {
        let chat = Asked::new().await;
        let request = chat.is(&chat.bob, ChatState::Incoming).await.request.unwrap();
        let report = chat.report(&[], true);
        let own = ReportsApi::new(chat.alice.core.clone()).submit(report.clone()).await;
        assert_eq!(own.unwrap_err().kind, ErrorKind::InvalidInput);

        let api = ReportsApi::new(chat.bob.core.clone());
        assert_eq!(api.submit(report.clone()).await.unwrap().messages, []);
        let [taken] = &chat.world.server.reports()[..] else {
            panic!("it is the only one");
        };
        let note = DirectMessage {
            from_reported: true,
            ts: request.at,
            body: NOTE.to_owned(),
        };
        assert_eq!(taken.report.evidence, [Evidence::Direct(vec![note])]);

        chat.accept().await;
        assert_eq!(api.submit(report).await.unwrap_err().kind, ErrorKind::NotFound);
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

    /// The operator of the account's server decides, and the user sees it.
    #[tokio::test]
    async fn the_user_sees_what_came_of_their_reports() {
        let chat = Asked::accepted().await;
        let [alices, bobs] = [&chat.alice, &chat.bob].map(|phone| ReportsApi::new(phone.core.clone()));
        let nothing = HandedInPage {
            items: Vec::new(),
            next_cursor: None,
        };
        assert_eq!(bobs.handed_in(None).await.unwrap(), Some(nothing.clone()));
        let community = book_club(&chat.world);
        let of_the_chat = bobs.submit(chat.report(&[], false)).await.unwrap();
        let of_the_community = bobs.submit(about(community.id())).await.unwrap();
        let at_ms = chat.world.clock.now().as_millis();
        let decide = |outcome| chat.world.server.decide_report(&of_the_chat.report_id, outcome);
        decide(Some(server_api::ReportOutcome::ActionTaken));

        let on_the_community = HandedInReport {
            report_id: of_the_community.report_id.clone(),
            subject: HandedInSubject::Community {
                community_id: community.id(),
                server_name: ELSEWHERE.to_owned(),
            },
            reason: ReportReason::Scam,
            at_ms,
            recipients: of_the_community.recipients.clone(),
            decision: None,
        };
        let on_the_chat = HandedInReport {
            report_id: of_the_chat.report_id.clone(),
            subject: HandedInSubject::Chat {
                chat_id: Some(chat.id.clone()),
            },
            reason: ReportReason::Harassment,
            at_ms,
            recipients: of_the_chat.recipients.clone(),
            decision: Some(OperatorDecision {
                outcome: OperatorOutcome::ActionTaken,
                at_ms,
            }),
        };
        let shown = bobs.handed_in(None).await.unwrap().unwrap();
        assert_eq!(shown.items, [on_the_community, on_the_chat.clone()]);
        assert_eq!(shown.next_cursor, None);
        // Nobody else learns of them.
        assert_eq!(alices.handed_in(None).await.unwrap(), Some(nothing));

        // The operator takes it up once more, and the chat goes from the phone.
        decide(None);
        let chats = ChatsApi::new(chat.bob.core.clone());
        chats.delete_chat(chat.id.clone()).await.unwrap();
        let shown = bobs.handed_in(None).await.unwrap().unwrap();
        let expected = HandedInReport {
            subject: HandedInSubject::Chat { chat_id: None },
            decision: None,
            ..on_the_chat
        };
        assert_eq!(shown.items[1], expected);
    }

    /// The phone asks every few minutes whether the operator has decided, and
    /// the notice goes once the user has looked.
    #[tokio::test]
    async fn a_decision_is_among_the_notices_until_the_user_has_looked() {
        let world = World::new();
        let (alice, _) = logged_in(&world, "alice").await;
        let api = ReportsApi::new(alice.core.clone());
        let mut screen = Screen::of(crate::notices::notices(&alice.core));
        screen.shows(Vec::is_empty).await;
        let club = about(book_club(&world).id());
        let first = api.submit(club.clone()).await.unwrap().report_id;
        // The operator deals with it later than the user has looked.
        assert_eq!(api.handed_in(None).await.unwrap().unwrap().items[0].decision, None);
        world.clock.advance(Duration::from_secs(1));
        let decided = |report: &str| {
            let done = server_api::ReportOutcome::NothingWrong;
            world.server.decide_report(report, Some(done));
            Notice {
                id: "report-decided".to_owned(),
                kind: NoticeKind::ReportDecided,
                subject_id: String::new(),
                created_at_ms: world.clock.now().as_millis(),
            }
        };
        let minute = Duration::from_secs(60);
        let expected = decided(&first);
        let shown = world.meanwhile(minute, screen.shows(|all| !all.is_empty())).await;
        assert_eq!(shown, std::slice::from_ref(&expected));

        // One for all of them, with the time of the last one.
        let second = api.submit(club).await.unwrap().report_id;
        let expected = decided(&second);
        let is_expected = |all: &Vec<Notice>| *all == [expected.clone()];
        world.meanwhile(minute, screen.shows(is_expected)).await;
        // What comes after the first page has nothing of that.
        let more = api.handed_in(Some(second.clone())).await.unwrap().unwrap();
        assert_eq!(more.items.len(), 1);
        screen.shows(is_expected).await;
        // Nor has the user looked when the server does not answer.
        world.server.set_reachable(false);
        api.handed_in(None).await.unwrap_err();
        world.server.set_reachable(true);
        screen.shows(is_expected).await;
        let page = api.handed_in(None).await.unwrap().unwrap();
        assert!(page.items.iter().all(|report| report.decision.is_some()));
        screen.shows(Vec::is_empty).await;
    }
}
