// SPDX-License-Identifier: AGPL-3.0-only

//! Push: which phones the account's homeserver tells that something has
//! arrived, and of what.
//!
//! A registration ("pusher" in Matrix) names the push gateway and where the
//! push service finds the phone. What the app writes into one for each push
//! service is in `contracts/events/push/README.md`; `usir-notify` makes them
//! from what the phone's system hands the app.
//!
//! The account's push rules decide what the server tells them of. The ones
//! that every account has from the start cover messages and invitations. The
//! app adds rules for what these say nothing about, and for what the user
//! does not want to hear of, see [`PushRules`].
//!
//! WP9 defines this interface. `usir-matrix` implements it beside
//! [`MatrixGateway`](crate::MatrixGateway), and so does the fake,
//! `usir_testkit::matrix::FakeMatrixClient`.
//!
//! A phone that no push service reaches asks the homeserver itself, with a
//! [`Watch`].

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Result, UsirError};
use crate::{EventId, RoomId, Timestamp};

/// Error codes of registering for push, besides those of every module
/// ([`crate::error::codes`]).
pub mod codes {
    /// `Unsupported`: the project's push gateway does not send to the push
    /// service that the user's UnifiedPush distributor uses, so no signal
    /// would ever arrive. The user has to choose another one, or do without.
    pub const SERVICE_NOT_SUPPORTED: &str = "USIR_PUSH_SERVICE_NOT_SUPPORTED";
}

/// One registration for push.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pusher {
    /// The app and the way to it, as the push gateway knows them; at most 64
    /// characters. With `pushkey` it identifies the registration.
    pub app_id: String,
    /// Where the push service finds this phone; at most 512 bytes. Whoever
    /// knows it can have the gateway send to the phone.
    pub pushkey: String,
    /// The app's name, for a user who looks at the registrations of the
    /// account.
    pub app_display_name: String,
    /// The phone's name, for the same.
    pub device_display_name: String,
    /// The ID of the device that the registration belongs to, by which a
    /// device knows its own again; Matrix leaves this field to the app. `None`
    /// for one that another app made without it.
    pub profile_tag: Option<String>,
    /// The language of the notices, such as `zh-Hans`.
    pub lang: String,
    /// `data` of the registration
    /// (`contracts/events/push/pusher-data.schema.json`). Can hold secrets of
    /// the phone, like `pushkey`.
    pub data: Map<String, Value>,
}

/// Never shows where the phone is reached.
impl fmt::Debug for Pusher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pusher")
            .field("app_id", &self.app_id)
            .finish_non_exhaustive()
    }
}

/// The registrations of this account on its homeserver.
///
/// The server drops one by itself when its device logs out, and when the push
/// gateway answers that the push service no longer knows the phone.
#[async_trait]
pub trait Pushers: Send + Sync {
    /// Every registration of the account with a push gateway, those of its
    /// other devices and other apps included.
    async fn pushers(&self) -> Result<Vec<Pusher>>;

    /// Registers, or replaces the registration with the same `app_id` and
    /// `pushkey`. Another account on the same server loses its registration
    /// with them: the phone has changed hands.
    async fn set_pusher(&self, pusher: &Pusher) -> Result<()>;

    /// Ends the registration with this `app_id` and `pushkey`; does nothing
    /// when there is none.
    async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()>;
}

/// The kinds of push rules that the app writes. The server looks for a rule
/// that fits an event in this order, and does what the first one says.
///
/// Matrix leaves open which rule of one kind comes first when two were set
/// after each other, and servers differ. So no two rules of the app of the
/// same kind may fit the same event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PushRuleKind {
    /// Comes before every other kind.
    Override,
    /// For the events of one room, after which it is named.
    Room,
    /// For what no rule of another kind fits.
    Underride,
}

/// One push rule of the account: what the server does about which events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushRule {
    /// Its kind.
    pub kind: PushRuleKind,
    /// Its name among those of its kind. That of a [`PushRuleKind::Room`] is
    /// the ID of the room; any other begins with [`Self::PREFIX`].
    pub id: String,
    /// The push conditions of Matrix that an event has to meet, all of them,
    /// such as `{"kind": "event_match", "key": "type", "pattern": "…"}`. A
    /// [`PushRuleKind::Room`] has none.
    pub conditions: Vec<Value>,
    /// The push actions of Matrix for such an event: `"notify"` sends a
    /// signal, `{"set_tweak": "sound", "value": "default"}` with it one that
    /// wakes a phone. With no action at all the event passes without a
    /// signal.
    pub actions: Vec<Value>,
}

impl PushRule {
    /// How the names of the app's own rules begin.
    pub const PREFIX: &'static str = "org.usir.";

    /// Fails with `InvalidInput` for a rule that is not written as
    /// [`Self`] says. Every implementation of [`PushRules`] checks this
    /// before it asks the server.
    pub fn check(&self) -> Result<()> {
        Self::check_id(self.kind, &self.id)?;
        if self.kind == PushRuleKind::Room && !self.conditions.is_empty() {
            return Err(UsirError::invalid_input("a push rule for a room has no conditions"));
        }
        if !self.conditions.iter().all(|condition| condition["kind"].is_string()) {
            return Err(UsirError::invalid_input("a push condition has no kind"));
        }
        if !self
            .actions
            .iter()
            .all(|action| action == "notify" || action["set_tweak"].is_string())
        {
            return Err(UsirError::invalid_input("no push action of Matrix"));
        }
        Ok(())
    }

    /// The same for the name of a rule of `kind`.
    pub fn check_id(kind: PushRuleKind, id: &str) -> Result<()> {
        let fits = match kind {
            PushRuleKind::Room => id.starts_with('!'),
            PushRuleKind::Override | PushRuleKind::Underride => id.starts_with(Self::PREFIX),
        };
        // Synapse takes no slashes in it.
        if !fits || id.contains(['/', '\\']) {
            return Err(UsirError::invalid_input("not the name of a push rule of the app"));
        }
        Ok(())
    }
}

/// The push rules of the account on its homeserver, as far as they are the
/// app's own.
///
/// They hold for all devices of the account, and the server reads them. A name
/// that is not one of the app's ([`PushRule::id`]) fails with `InvalidInput`.
#[async_trait]
pub trait PushRules: Send + Sync {
    /// Asks the server for the rule of `kind` with the name `id`; `None` when
    /// there is none, or another app of the account has switched it off. It
    /// does what the rule does that was set, but the same conditions and
    /// actions may be written in another way, so comparing the two says
    /// nothing.
    async fn push_rule(&self, kind: PushRuleKind, id: &str) -> Result<Option<PushRule>>;

    /// Writes `rule`, over the one of the same kind and name if there is one,
    /// and switches it on. A failure can leave it written and off, which the
    /// next try puts right.
    async fn set_push_rule(&self, rule: &PushRule) -> Result<()>;

    /// Removes the rule of `kind` with the name `id`; does nothing when there
    /// is none.
    async fn remove_push_rule(&self, kind: PushRuleKind, id: &str) -> Result<()>;

    /// All of them that are switched on, as the last sync of this device has
    /// them; `None` before a sync has told of any. Asks nobody. What
    /// [`Self::set_push_rule`] and [`Self::remove_push_rule`] have done since
    /// is not in there until the next sync, and they may be written in another
    /// way, as with [`Self::push_rule`].
    ///
    /// [`SyncItem::PushRules`](crate::matrix::SyncItem::PushRules) says when to
    /// look again. Whoever goes by them looks once at the start as well.
    async fn synced_push_rules(&self) -> Result<Option<Vec<PushRule>>>;
}

/// What the user wants a notice of, such as a message or an invitation, by the
/// push rules of the account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrived {
    /// Where it is.
    pub room_id: RoomId,
    /// Which event it is.
    pub event_id: EventId,
    /// When the homeserver got it, by its own clock.
    pub at: Timestamp,
}

/// Hears from the account's homeserver when something has arrived, while the
/// app is closed and no push service reaches the phone.
///
/// The app may sync at the same time: this takes nothing away from it.
/// `usir_matrix::MatrixWatch` implements it.
#[async_trait]
pub trait Watch: Send {
    /// Waits until something has happened that can bring a notice, or until
    /// `limit` is over: then the server answers as well, so that whoever hears
    /// nothing for longer knows that the connection is gone. The first time
    /// the answer comes at once.
    ///
    /// Dropping the future gives the question up. Nothing is lost with that,
    /// and like after a failure the next question gets a new connection.
    async fn wait(&mut self, limit: Duration) -> Result<()>;

    /// What has arrived after `last`, the newest first and only the
    /// [newest few](MOST_ARRIVED) of many; without `last` the newest of all.
    async fn arrived(&mut self, last: Option<&Arrived>) -> Result<Vec<Arrived>>;
}

/// How much [`Watch::arrived`] tells of at once.
pub const MOST_ARRIVED: usize = 20;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn debug_hides_where_the_phone_is_reached() {
        let data = json!({ "endpoint": "https://push.example/secret", "auth": "secret" });
        let pusher = Pusher {
            app_id: "org.usir.app.unifiedpush".into(),
            pushkey: "secret-key".into(),
            app_display_name: "U社".into(),
            device_display_name: "secret phone".into(),
            profile_tag: Some("secret-device".into()),
            lang: "zh-Hans".into(),
            data: data.as_object().expect("an object").clone(),
        };
        let shown = format!("{pusher:?}");
        assert!(shown.contains("org.usir.app.unifiedpush"), "{shown}");
        assert!(!shown.contains("secret"), "{shown}");
    }

    #[test]
    fn push_rules_are_written_as_matrix_and_the_app_have_them() {
        let rule = PushRule {
            kind: PushRuleKind::Underride,
            id: "org.usir.test".into(),
            conditions: vec![json!({ "kind": "event_match", "key": "type", "pattern": "org.usir.test" })],
            actions: vec![json!("notify"), json!({ "set_tweak": "sound", "value": "default" })],
        };
        let quiet = PushRule {
            kind: PushRuleKind::Room,
            id: "!room:example.org".into(),
            conditions: Vec::new(),
            actions: Vec::new(),
        };
        rule.check().expect("a rule of the app");
        quiet.check().expect("a rule for a room");

        let of = |kind, id: &str| PushRule {
            kind,
            id: id.into(),
            ..quiet.clone()
        };
        let refused = [
            of(PushRuleKind::Underride, ".m.rule.message"),
            of(PushRuleKind::Override, "!room:example.org"),
            of(PushRuleKind::Room, "org.usir.test"),
            of(PushRuleKind::Override, "org.usir.a/b"),
            of(PushRuleKind::Override, "org.usir.a\\b"),
            PushRule {
                conditions: rule.conditions.clone(),
                ..quiet.clone()
            },
            PushRule {
                conditions: vec![json!({ "key": "type" })],
                ..rule.clone()
            },
            PushRule {
                actions: vec![json!("dont_notify")],
                ..rule.clone()
            },
        ];
        for rule in refused {
            let error = rule.check().expect_err("not a rule of the app");
            assert_eq!(error.kind, ErrorKind::InvalidInput, "{rule:?}");
        }
    }
}
