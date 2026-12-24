// SPDX-License-Identifier: AGPL-3.0-only

//! From a push to what its notification says.

use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use usir_types::clock::timeout;
use usir_types::matrix::{EventEncryption, EventReader, KeyRule, RoomEvent};
use usir_types::{Clock, ErrorKind, EventId, Result, RoomId, UsirError};

/// What it takes to read the events of one room.
pub struct RoomAccess {
    /// Reads with the login and the room keys of the app.
    pub reader: Box<dyn EventReader>,
    /// The rule that the app has set for the room.
    pub rule: KeyRule,
}

/// What the app keeps on the phone and a notification needs.
#[async_trait]
pub trait AppData: Send + Sync {
    /// `None` when nobody is logged in, or when the app has no such room.
    async fn access(&self, room: &RoomId) -> Result<Option<RoomAccess>>;
}

/// What a notification says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// How far reading the message got.
    pub outcome: Outcome,
}

/// How far reading a message got. It says nothing about the message, so it
/// may go into a log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The message is there, and its sender is one that the rule of the room
    /// takes.
    Read,
    /// Nobody is logged in, or the app has no such room.
    NotSetUp,
    /// The app has to be opened once before others can read what it keeps,
    /// after an update for example.
    AppFirst,
    /// The server could not be reached, or it cannot answer right now.
    NoServer,
    /// The server does not take the login any more.
    LoggedOut,
    /// The server has no such event for this account, or it came from a third
    /// account in a direct chat.
    NoEvent,
    /// The phone does not have the room key yet.
    NoKey,
    /// The server says who sent it, and nothing else does.
    NotVouched,
    /// The time was up.
    TimedOut,
    /// Something that should not happen.
    Failed,
}

impl From<&UsirError> for Outcome {
    fn from(error: &UsirError) -> Self {
        match error.kind {
            ErrorKind::Network | ErrorKind::Unavailable | ErrorKind::RateLimited => Self::NoServer,
            ErrorKind::Unauthorized => Self::LoggedOut,
            ErrorKind::Forbidden | ErrorKind::NotFound => Self::NoEvent,
            ErrorKind::Conflict => Self::AppFirst,
            _ => Self::Failed,
        }
    }
}

/// Reads `event` of `room` and says what its notification may show. Takes no
/// longer than `limit`; the reader is closed when it returns.
pub async fn notice(app: &dyn AppData, clock: &dyn Clock, room: &RoomId, event: &EventId, limit: Duration) -> Notice {
    let outcome = match timeout(clock, limit, read(app, room, event)).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => Outcome::from(&error),
        Err(_) => Outcome::TimedOut,
    };
    Notice { outcome }
}

async fn read(app: &dyn AppData, room: &RoomId, event: &EventId) -> Result<Outcome> {
    let Some(RoomAccess { reader, rule }) = app.access(room).await? else {
        return Ok(Outcome::NotSetUp);
    };
    let event = reader.event(room, event, &rule).await?;
    Ok(match event.encryption {
        EventEncryption::UnableToDecrypt => Outcome::NoKey,
        _ if vouched_for(&event, &rule) => Outcome::Read,
        _ => Outcome::NotVouched,
    })
}

/// Whether more than the server's word says that the sender wrote `event`, as
/// far as `rule` asks for it. The server can put an event into any room, and
/// it can make up a device for any account and encrypt with it; what it
/// cannot do is sign that device with the account's identity.
///
/// In a room that anyone may join nothing is encrypted, and the app shows its
/// messages on the server's word, too.
fn vouched_for(event: &RoomEvent, rule: &KeyRule) -> bool {
    let signed_by = match &event.encryption {
        EventEncryption::Plain => return *rule == KeyRule::Unencrypted,
        EventEncryption::Decrypted { sender_master_key, .. } => sender_master_key.as_ref(),
        EventEncryption::UnableToDecrypt => None,
    };
    match rule {
        KeyRule::Community { .. } => signed_by.is_some(),
        KeyRule::Direct { peer, master_key } => event.sender == *peer && signed_by == Some(master_key),
        KeyRule::Unencrypted => false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use futures::FutureExt;
    use futures::executor::block_on;
    use serde_json::json;
    use usir_testkit::clock::ManualClock;
    use usir_types::{MasterKey, Timestamp, UserId};

    use super::*;

    const ROOM: &str = "!room:a.usir.test";
    const LIMIT: Duration = Duration::from_secs(25);

    /// An app with one room.
    struct App {
        rule: KeyRule,
        /// `None` when the server never answers.
        answer: Option<Result<RoomEvent>>,
        closed: Arc<AtomicBool>,
    }

    struct Reader {
        answer: Option<Result<RoomEvent>>,
        closed: Arc<AtomicBool>,
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    #[async_trait]
    impl EventReader for Reader {
        async fn event(&self, _room: &RoomId, _event: &EventId, _rule: &KeyRule) -> Result<RoomEvent> {
            match &self.answer {
                Some(answer) => answer.clone(),
                None => futures::future::pending().await,
            }
        }
    }

    #[async_trait]
    impl AppData for App {
        async fn access(&self, room: &RoomId) -> Result<Option<RoomAccess>> {
            if room.as_str() != ROOM {
                return Ok(None);
            }
            let reader = Reader {
                answer: self.answer.clone(),
                closed: Arc::clone(&self.closed),
            };
            Ok(Some(RoomAccess {
                reader: Box::new(reader),
                rule: self.rule.clone(),
            }))
        }
    }

    fn app(rule: KeyRule, answer: Option<Result<RoomEvent>>) -> App {
        App {
            rule,
            answer,
            closed: Arc::default(),
        }
    }

    fn key(name: &str) -> MasterKey {
        MasterKey::new(name)
    }

    fn bob() -> UserId {
        "@bob:b.usir.test".into()
    }

    fn direct() -> KeyRule {
        KeyRule::Direct {
            peer: bob(),
            master_key: key("bob"),
        }
    }

    fn community() -> KeyRule {
        KeyRule::Community { space: "!space".into() }
    }

    fn signed(master_key: Option<MasterKey>) -> EventEncryption {
        EventEncryption::Decrypted {
            sender_device: Some("PHONE".into()),
            sender_master_key: master_key,
            room_key: "session".into(),
        }
    }

    fn event(sender: UserId, encryption: EventEncryption) -> RoomEvent {
        RoomEvent {
            room_id: ROOM.into(),
            event_id: "$event".into(),
            sender,
            event_type: "m.room.message".to_owned(),
            state_key: None,
            origin_server_ts: Timestamp::from_millis(1_790_000_000_000),
            content: json!({ "msgtype": "m.text", "body": "hello" }),
            encryption,
            replaces: None,
        }
    }

    fn outcome_in(app: &App, room: &str) -> Outcome {
        let clock = ManualClock::default();
        block_on(notice(app, &clock, &room.into(), &"$event".into(), LIMIT)).outcome
    }

    fn outcome(app: &App) -> Outcome {
        outcome_in(app, ROOM)
    }

    #[test]
    fn reads_a_message_whose_sender_the_rule_takes() {
        let read = |rule, encryption| outcome(&app(rule, Some(Ok(event(bob(), encryption)))));
        assert_eq!(read(direct(), signed(Some(key("bob")))), Outcome::Read);
        assert_eq!(read(community(), signed(Some(key("bob")))), Outcome::Read);
        assert_eq!(read(KeyRule::Unencrypted, EventEncryption::Plain), Outcome::Read);
    }

    #[test]
    fn does_not_take_the_servers_word_for_the_sender() {
        let read = |rule, sender, encryption| outcome(&app(rule, Some(Ok(event(sender, encryption)))));
        // The device is not signed by the registered identity.
        let another = signed(Some(key("made up")));
        for encryption in [EventEncryption::Plain, signed(None), another] {
            assert_eq!(read(direct(), bob(), encryption), Outcome::NotVouched);
        }
        // Someone else in the chat, or this account itself.
        let signed_by_bob = || signed(Some(key("bob")));
        assert_eq!(
            read(direct(), "@eve:b.usir.test".into(), signed_by_bob()),
            Outcome::NotVouched
        );
        for encryption in [EventEncryption::Plain, signed(None)] {
            assert_eq!(read(community(), bob(), encryption), Outcome::NotVouched);
        }
        // The app does not write into such a room either.
        assert_eq!(read(KeyRule::Unencrypted, bob(), signed_by_bob()), Outcome::NotVouched);
    }

    #[test]
    fn says_why_there_is_nothing_to_show() {
        let sealed = event(bob(), EventEncryption::UnableToDecrypt);
        assert_eq!(outcome(&app(direct(), Some(Ok(sealed)))), Outcome::NoKey);

        for (kind, expected) in [
            (ErrorKind::Network, Outcome::NoServer),
            (ErrorKind::Unavailable, Outcome::NoServer),
            (ErrorKind::RateLimited, Outcome::NoServer),
            (ErrorKind::Unauthorized, Outcome::LoggedOut),
            (ErrorKind::NotFound, Outcome::NoEvent),
            (ErrorKind::Forbidden, Outcome::NoEvent),
            (ErrorKind::Conflict, Outcome::AppFirst),
            (ErrorKind::InvalidInput, Outcome::Failed),
            (ErrorKind::Internal, Outcome::Failed),
        ] {
            let error = UsirError::new(kind, "M_CODE", "for the test");
            assert_eq!(outcome(&app(direct(), Some(Err(error)))), expected, "{kind:?}");
        }
    }

    #[test]
    fn knows_no_other_room() {
        let app = app(direct(), None);
        assert_eq!(outcome_in(&app, "!other:a.usir.test"), Outcome::NotSetUp);
    }

    #[test]
    fn stops_when_the_time_is_up_and_closes_the_reader() {
        let clock = ManualClock::default();
        let app = app(direct(), None);
        let (room, id) = (ROOM.into(), "$event".into());
        let mut waiting = Box::pin(notice(&app, &clock, &room, &id, LIMIT));
        assert_eq!(waiting.as_mut().now_or_never(), None);
        clock.advance(LIMIT - Duration::from_millis(1));
        assert_eq!(waiting.as_mut().now_or_never(), None);
        assert!(!app.closed.load(Ordering::SeqCst));
        clock.advance(Duration::from_millis(1));
        let notice = waiting.now_or_never().expect("the time is up");
        assert_eq!(notice.outcome, Outcome::TimedOut);
        assert!(app.closed.load(Ordering::SeqCst));
    }

    #[test]
    fn a_notice_as_json() {
        let notice = Notice {
            outcome: Outcome::NotSetUp,
        };
        assert_eq!(
            serde_json::to_value(notice).unwrap(),
            json!({ "outcome": "not_set_up" })
        );
    }
}
