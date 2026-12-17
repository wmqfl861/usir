// SPDX-License-Identifier: AGPL-3.0-only

//! Reads what matrix-sdk's history sharing logs: for every invite, whether a
//! key bundle went out and how many keys it held.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber, span};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

pub const TARGET: &str = "matrix_sdk::room::shared_room_history";

/// One log line of `share_room_history`.
#[derive(Clone, Debug)]
pub struct Shared {
    pub at: Instant,
    pub room_id: Option<String>,
    pub message: String,
    pub shared_keys: Option<u64>,
    pub withheld_keys: Option<u64>,
}

#[derive(Clone, Default)]
pub struct Captured(Arc<Mutex<Vec<Shared>>>);

impl Captured {
    pub fn since(&self, start: Instant) -> Vec<Shared> {
        let all = self.0.lock().unwrap_or_else(|p| p.into_inner());
        all.iter().filter(|s| s.at >= start).cloned().collect()
    }

    /// The bundles uploaded since `start` for `room_id`: (shared, withheld).
    pub fn uploads(&self, start: Instant, room_id: &str) -> Vec<(u64, u64)> {
        self.since(start)
            .into_iter()
            .filter(|s| s.room_id.as_deref() == Some(room_id) && s.message.contains("Uploaded encrypted key blob"))
            .map(|s| (s.shared_keys.unwrap_or(0), s.withheld_keys.unwrap_or(0)))
            .collect()
    }

    /// What `share_room_history` decided since `start` for `room_id`.
    pub fn outcome(&self, start: Instant, room_id: &str) -> String {
        let lines: Vec<_> = self
            .since(start)
            .into_iter()
            .filter(|s| s.room_id.as_deref() == Some(room_id))
            .collect();
        if let Some(up) = lines.iter().find(|s| s.message.contains("Uploaded encrypted key blob")) {
            return format!(
                "bundle ({} keys, {} withheld)",
                up.shared_keys.unwrap_or(0),
                up.withheld_keys.unwrap_or(0)
            );
        }
        if lines.iter().any(|s| s.message.contains("No keys to share")) {
            return "no keys to share".to_owned();
        }
        if lines.iter().any(|s| s.message.contains("currently unshared")) {
            return "history not shared (visibility)".to_owned();
        }
        if lines.iter().any(|s| s.message.contains("cross-signing is not set up")) {
            return "no cross-signing".to_owned();
        }
        "nothing logged".to_owned()
    }
}

pub struct CaptureLayer(pub Captured);

struct RoomField(String);

#[derive(Default)]
struct Fields {
    room_id: Option<String>,
    message: String,
    shared_keys: Option<u64>,
    withheld_keys: Option<u64>,
}

impl Visit for Fields {
    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "shared_keys" => self.shared_keys = Some(value),
            "withheld_keys" => self.withheld_keys = Some(value),
            _ => {}
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.record_u64(field, value.max(0) as u64);
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.message = value.to_owned(),
            "room_id" => self.room_id = Some(value.trim_matches('"').to_owned()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "room_id" => self.room_id = Some(format!("{value:?}").trim_matches('"').to_owned()),
            _ => {}
        }
    }
}

impl<S> Layer<S> for CaptureLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        if attrs.metadata().target() != TARGET {
            return;
        }
        let mut fields = Fields::default();
        attrs.record(&mut fields);
        if let (Some(room), Some(span)) = (fields.room_id, ctx.span(id)) {
            span.extensions_mut().insert(RoomField(room));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if event.metadata().target() != TARGET {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let room_id = ctx.event_scope(event).and_then(|scope| {
            scope
                .from_root()
                .find_map(|span| span.extensions().get::<RoomField>().map(|r| r.0.clone()))
        });
        let shared = Shared {
            at: Instant::now(),
            room_id,
            message: fields.message,
            shared_keys: fields.shared_keys,
            withheld_keys: fields.withheld_keys,
        };
        self.0.0.lock().unwrap_or_else(|p| p.into_inner()).push(shared);
    }
}
