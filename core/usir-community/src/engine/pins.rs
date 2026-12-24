// SPDX-License-Identifier: AGPL-3.0-only

//! The pinned announcements ([`Engine::pinned`]): Matrix's
//! `m.room.pinned_events` in the announcements channel, the IDs of their
//! messages in the order in which they were pinned.
//!
//! The servers let only the owner and admins change it, by the channel's
//! power levels, and it holds without the reconciler. It is a state event,
//! so the servers can read which messages are pinned, though not what they
//! say.

use usir_types::matrix::StateEvent;

use super::manage::Permission;
use super::*;
use crate::codes::TOO_MANY_PINNED;

/// The most announcements that are pinned at a time.
pub const MAX_PINNED: usize = 10;

const PINNED: &str = "m.room.pinned_events";

impl Engine {
    /// The pinned announcements of one community, the one pinned last first,
    /// at most [`MAX_PINNED`]: the IDs of their messages in the
    /// announcements channel ([`Engine::fixed_channel`]), and none for as
    /// long as the account is not in it. A message that was taken back or
    /// deleted since is still among them; the app leaves it out. Has what
    /// [`Engine::pin`] and [`Engine::unpin`] did as soon as they return; read
    /// it again after an [`Update::Pinned`], and after an
    /// [`Update::Changed`] that brings the channel.
    pub async fn pinned(&self, space: &RoomId) -> Result<Vec<EventId>> {
        let Some(room) = self.fixed_channel(space, ChannelKind::Announcement) else {
            return Ok(Vec::new());
        };
        match self.pinned_content(space, &room).await {
            Ok(content) => Ok(pins(&content).into_iter().rev().collect()),
            Err(e) if matches!(e.kind, ErrorKind::NotFound | ErrorKind::Forbidden) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    /// Pins `announcement`, a message of the announcements channel, for
    /// everyone. Does nothing for one that is pinned.
    ///
    /// For the owner and admins, else `M_FORBIDDEN`. Fails with `NotFound`
    /// for a message that the channel does not have (any more), and with
    /// [`TOO_MANY_PINNED`] when [`MAX_PINNED`] are pinned already, not
    /// counting those taken back or deleted since: these go off the list.
    pub async fn pin(&self, space: &RoomId, announcement: &EventId) -> Result<()> {
        let _op = self.ops.lock().await;
        let room = self.may_pin(space)?;
        let content = self.pinned_content(space, &room).await?;
        let mut pinned = pins(&content);
        if pinned.contains(announcement) {
            return Ok(());
        }
        let has_it = || self.has_message(&room, announcement);
        if !has_it().await? && !(self.come_back(&room).await? && has_it().await?) {
            return Err(no_announcement());
        }
        if pinned.len() >= MAX_PINNED {
            let mut there = Vec::new();
            for id in pinned {
                if self.has_message(&room, &id).await? {
                    there.push(id);
                }
            }
            pinned = there;
        }
        if pinned.len() >= MAX_PINNED {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                TOO_MANY_PINNED,
                "as many announcements are pinned as can be",
            ));
        }
        pinned.push(announcement.clone());
        self.write_pinned(space, &room, content, &pinned).await
    }

    /// Takes `announcement` off the pinned ones, for everyone. Does nothing
    /// for one that is not pinned. For the owner and admins, as
    /// [`Self::pin`].
    pub async fn unpin(&self, space: &RoomId, announcement: &EventId) -> Result<()> {
        let _op = self.ops.lock().await;
        let room = self.may_pin(space)?;
        let content = self.pinned_content(space, &room).await?;
        let mut pinned = pins(&content);
        let before = pinned.len();
        pinned.retain(|id| id != announcement);
        if pinned.len() == before {
            return Ok(());
        }
        self.write_pinned(space, &room, content, &pinned).await
    }

    /// The room of the announcements or of the group files, of which a
    /// community has one each; `None` while its server has not created it.
    /// Of chat channels, which the view lists, the first.
    pub fn fixed_channel(&self, space: &RoomId, kind: ChannelKind) -> Option<RoomId> {
        self.lock().followed.get(space)?.space.channel_of_kind(kind).cloned()
    }

    /// Takes in an event of a channel of `space`.
    pub(super) fn on_pinned(&self, space: &RoomId, event: &RoomEvent) -> Vec<Update> {
        let pinned = StateEntry::from_event(event).filter(|e| e.event_type == PINNED && e.state_key.is_empty());
        let mut inner = self.lock();
        let (Some(entry), Some(f)) = (pinned, inner.followed.get_mut(space)) else {
            return Vec::new();
        };
        if f.space.channel_of_kind(ChannelKind::Announcement) != Some(&event.room_id) {
            return Vec::new();
        }
        f.pins.take_in(&entry, false, None, self.clock.now());
        vec![Update::Pinned(space.clone())]
    }

    /// The announcements channel, for whom it is to pin there.
    fn may_pin(&self, space: &RoomId) -> Result<RoomId> {
        self.may(space, &Permission::Community(Action::PostAnnouncement))?;
        self.fixed_channel(space, ChannelKind::Announcement)
            .ok_or_else(no_announcement)
    }

    /// The content of the event: what this device wrote last while no sync
    /// has brought it, otherwise what the gateway has.
    async fn pinned_content(&self, space: &RoomId, room: &RoomId) -> Result<Value> {
        let unsynced = {
            let inner = self.lock();
            let f = inner.followed.get(space);
            f.and_then(|f| f.pins.unsynced(PINNED, "").cloned())
        };
        Ok(match unsynced {
            Some(content) => content,
            None => self.matrix.state(room, PINNED, "").await?.unwrap_or_default(),
        })
    }

    /// Whether `room` has the message `id`: not when it was taken back or
    /// deleted.
    async fn has_message(&self, room: &RoomId, id: &EventId) -> Result<bool> {
        match self.matrix.event(room, id).await {
            Ok(event) => Ok(event.state_key.is_none()),
            Err(e) if e.kind == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Writes `pinned` over `before`, whose other fields stay.
    async fn write_pinned(&self, space: &RoomId, room: &RoomId, before: Value, pinned: &[EventId]) -> Result<()> {
        let mut content = before.as_object().cloned().unwrap_or_default();
        content.insert("pinned".to_owned(), json!(pinned));
        let content = Value::Object(content);
        let (id, _) = with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.in_room(room, || {
                self.matrix.send_state(room, StateEvent::new(PINNED, content.clone()))
            })
        })
        .await?;
        if let Some(f) = self.lock().followed.get_mut(space) {
            // Nobody waits for it: there is no reconciler to turn it down.
            drop(f.pins.wrote(id, PINNED, "", content, self.clock.now()));
        }
        Ok(())
    }
}

/// The messages that the event names, in its order: the last [`MAX_PINNED`],
/// each once. This app pins no more, and shows no more of what another one
/// pinned.
fn pins(content: &Value) -> Vec<EventId> {
    let named = content.get("pinned").and_then(Value::as_array).into_iter().flatten();
    let mut pinned: Vec<EventId> = Vec::new();
    for id in named.rev().filter_map(Value::as_str) {
        let id = EventId::new(id);
        if pinned.len() < MAX_PINNED && !pinned.contains(&id) {
            pinned.push(id);
        }
    }
    pinned.reverse();
    pinned
}

fn no_announcement() -> UsirError {
    UsirError::not_found("no such message in the announcements channel")
}
