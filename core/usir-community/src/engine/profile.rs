// SPDX-License-Identifier: AGPL-3.0-only

//! How the account shows in each community: its nickname and its picture
//! there. What becomes of the file of the picture is in [`super::pictures`].
//!
//! What the account wants to show is room account data of the space
//! ([`events::PROFILE`]): every device of the account gets it, and it is
//! still there when the account leaves and comes back. What the others see
//! is the account's own member event in the space and in every channel, and
//! one of the devices has to write it there. The server writes over it with
//! the global profile when the account joins a room, and in all rooms when
//! the global profile changes.
//!
//! So a device looks over the rooms of a community when it hears of one that
//! shows something else, and after every start, and writes what is not as
//! it should be ([`Engine::tick`]). What overwrote the nickname in one room
//! mostly did so in the others, and the device may not have heard of all of
//! them: then it writes them all. The device that set the nickname, or
//! joined a room, does so at once; in a channel that it joined without an
//! invitation, right after the next sync, which brings what shows whose
//! channel it is. The others wait a few seconds, each its own time, so that
//! mostly one of them does it for all; two that write the same make one
//! event. A device that has to correct the same community again and again
//! waits longer each time: a server that never shows what it was told would
//! otherwise get no rest.
//!
//! The device that made a change may be gone for good before it has written
//! all rooms. The account data says what was there before the last changes,
//! and so the next device can do the rest.

use usir_types::MediaUri;
use usir_types::matrix::ReplacedState;

use super::manage::{Permission, text};
use super::*;
use crate::events::{Picture, ProfileChange};

/// The least a device waits before it corrects what it did not cause.
pub(super) const FIRST_LOOK: Duration = Duration::from_secs(2);

/// Up to this much more, by chance: the devices of the account take turns.
pub(super) const LOOK_SPREAD: Duration = Duration::from_secs(8);

/// The longest wait before a look, however often the last ones failed or
/// found something to correct.
pub(super) const MAX_LOOK_WAIT: Duration = Duration::from_secs(60 * 60);

/// Corrections longer ago than this no longer make the next one wait.
pub(super) const CALM_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// How the account shows in one community, as far as this device knows. The
/// archive keeps it with what else is at hand there: a new phone has it from
/// the account data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct OwnProfile {
    /// What the account wants to show. A field that is `None` shows what the
    /// global profile says.
    #[serde(default)]
    pub(super) wanted: RoomProfile,
    /// This device has `wanted` from the account data, since the account
    /// joined the community the last time: a sync does not bring the account
    /// data of a room again that the account comes back to.
    #[serde(default)]
    known: bool,
    /// What the account wanted before that. Some rooms may still show one of
    /// these, until this device has looked over them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    before: Vec<RoomProfile>,
    /// The space and the channels that this device writes whatever its last
    /// sync says about them: all of them when it changed `wanted` or they
    /// are `in_doubt`, and those it joined itself.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    to_write: BTreeSet<RoomId>,
    /// Something else changed how the account shows in a room that it was
    /// in already. That mostly changes its other rooms as well, and this
    /// device may not have heard of all of them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    in_doubt: bool,
}

impl OwnProfile {
    /// The account wants to show so, by the account data, and has shown
    /// itself as each `before`. Whether that is news.
    fn adopt(&mut self, wanted: RoomProfile, before: impl Iterator<Item = RoomProfile>) -> bool {
        self.known = true;
        let last = std::mem::replace(&mut self.wanted, wanted);
        let is_over = |before: &RoomProfile| *before != self.wanted;
        let before: Vec<RoomProfile> = before.chain([last]).filter(is_over).collect();
        let is_news = self.before != before;
        self.before = before;
        is_news
    }

    /// There is nothing to show or to take back: the account shows as in its
    /// global profile, and did before.
    fn is_blank(&self) -> bool {
        self.wanted == RoomProfile::default() && self.before.is_empty()
    }

    /// Whether a room in which the account's member event says `shown` does
    /// not show it as it should.
    fn is_off(&self, shown: &Value) -> bool {
        let off = |field: &str, of: fn(&RoomProfile) -> &Option<String>| {
            let shown = shown.get(field).and_then(Value::as_str);
            let wanted = of(&self.wanted).as_deref();
            if wanted.is_some() {
                return shown != wanted;
            }
            shown.is_some() && self.before.iter().any(|before| of(before).as_deref() == shown)
        };
        off("displayname", |profile| &profile.displayname) || off("avatar_url", |profile| &profile.avatar_url)
    }

    /// The account joined the community again. What it wants to show may
    /// have changed while it was out: the account data says it, also what may
    /// still show in a channel that it stayed in.
    pub(super) fn joined_again(&mut self) {
        self.known = false;
        self.before.clear();
    }

    /// This device keeps nothing about it.
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// When this device looks over the rooms of a community.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Look {
    /// The next time.
    pub(super) at: Option<Timestamp>,
    /// Looks in a row that the network or the server stopped.
    failed: u32,
    /// Looks that corrected something this device had not caused, each
    /// within [`CALM_AFTER`] of the one before.
    corrected: u32,
    /// The last of them.
    last_corrected: Option<Timestamp>,
}

impl Look {
    /// Looks at `at`, or earlier if it was going to.
    pub(super) fn by(&mut self, at: Timestamp) {
        self.at = Some(self.at.map_or(at, |planned| planned.min(at)));
    }

    /// The wait before the next look for something this device did not
    /// cause, `spread` being its share of [`LOOK_SPREAD`].
    fn wait(&mut self, now: Timestamp, spread: Duration) -> Duration {
        let calm = |last: Timestamp| last.saturating_add(CALM_AFTER) <= now;
        if self.last_corrected.is_some_and(calm) {
            self.corrected = 0;
        }
        doubled(FIRST_LOOK.saturating_add(spread), self.corrected)
    }
}

/// `wait`, doubled `times` times, but no longer than [`MAX_LOOK_WAIT`].
fn doubled(wait: Duration, times: u32) -> Duration {
    let factor = 1u32.checked_shl(times).unwrap_or(u32::MAX);
    wait.saturating_mul(factor).min(MAX_LOOK_WAIT)
}

/// Lets the others go first who wait for [`Engine::ops`].
async fn let_others_go() {
    let mut waited = false;
    std::future::poll_fn(|cx| {
        if std::mem::replace(&mut waited, true) {
            return Poll::Ready(());
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

impl Followed {
    /// The account data of the space says `content` about how the account
    /// wants to show. Whether that is news.
    fn adopt_profile(&mut self, content: &Value, now: Timestamp) -> bool {
        let wanted = events::parse_profile(content);
        if self.profile.known && self.profile.wanted == wanted {
            return false;
        }
        // Some rooms may still show what was there before, and the server
        // still have its picture: this device need not have heard of either.
        let former = events::former_profiles(content);
        let pictures = former.iter().filter_map(events::parse_own_picture);
        self.pictures.adopt(events::parse_own_picture(content), pictures, now);
        self.profile.adopt(wanted, former.iter().map(events::parse_profile))
    }

    /// This device joined `room`, the space or a channel, where the account
    /// shows as in its global profile now.
    pub(super) fn show_after_join(&mut self, room: &RoomId, now: Timestamp) {
        if self.profile.known && self.profile.is_blank() {
            return;
        }
        self.profile.to_write.insert(room.clone());
        // Before this device knows what to show, see `Engine::learn_profile`.
        if self.profile.known {
            self.look.by(now);
        }
    }
}

impl Engine {
    /// Gives the account the nickname `nickname` in one community, 1 to
    /// [`events::MAX_NAME`] characters, or takes it away for `None`: the
    /// account then shows there as in its global profile. Other communities
    /// and the global profile stay as they are.
    ///
    /// The nickname is kept with the account, so that its other devices know
    /// it and it is back when the account leaves the community and returns.
    /// When this returns, the community shows it, in the view and, unless
    /// the server could not be reached for that, in the member list;
    /// [`Engine::tick`] brings it to the channels. After a change of the
    /// global name, which the server writes into every room, and after
    /// joining a channel that shows for some seconds instead.
    ///
    /// `InvalidInput` for a nickname that is blank or too long, and
    /// `Forbidden` for somebody who is not a member.
    pub async fn set_nickname(&self, space: &RoomId, nickname: Option<&str>) -> Result<Vec<Update>> {
        let nickname = nickname.map(|name| text(name, events::MAX_NAME)).transpose()?;
        self.set_profile(space, ProfileChange::Nickname(nickname)).await
    }

    /// Gives the account the picture `picture` in one community, which it has
    /// uploaded for that, or takes it away for `None`; otherwise as
    /// [`Self::set_nickname`]. The engine sees to the claim from here on, and
    /// to that of the picture before.
    ///
    /// When this fails and the picture does not come to show, its file goes
    /// within a day.
    pub async fn set_avatar(&self, space: &RoomId, picture: Option<&Picture>) -> Result<Vec<Update>> {
        self.set_profile(space, ProfileChange::Picture(picture)).await
    }

    async fn set_profile(&self, space: &RoomId, change: ProfileChange<'_>) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        self.may(space, &Permission::Community(Action::SetCommunityProfile))?;
        self.show_as(space, change).await?;
        // It stands from here on: what does not work now is left to `tick`.
        let _ = self.show_in(space, space).await;
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// Has the account show itself with `change` in the community from now
    /// on; [`Engine::tick`] writes it into the rooms.
    pub(super) async fn show_as(&self, space: &RoomId, change: ProfileChange<'_>) -> Result<()> {
        let content = self.keep(space, change).await?;
        let rooms = self.shown_rooms(space);
        let now = self.clock.now();
        let mut inner = self.lock();
        let f = inner.followed.get_mut(space).ok_or_else(not_followed)?;
        f.adopt_profile(&content, now);
        f.profile.to_write.extend(rooms);
        f.look = Look::default();
        f.look.by(now);
        Ok(())
    }

    /// Has the account keep `change` for the community. Gives what it keeps
    /// from now on.
    async fn keep(&self, space: &RoomId, change: ProfileChange<'_>) -> Result<Value> {
        let kept = self.matrix.room_account_data(space, events::PROFILE).await?;
        let content = events::with_change(kept, change);
        self.matrix
            .set_room_account_data(space, events::PROFILE, content.clone())
            .await?;
        Ok(content)
    }

    /// Has the account keep the nickname that this device knows once more:
    /// its server has lost that with the community. A picture that it had
    /// only since the backup is lost with it.
    pub(super) async fn keep_nickname(&self, space: &RoomId) -> Result<()> {
        let wanted = self.profile_in(space).map(|profile| profile.wanted);
        if let Some(nickname) = wanted.and_then(|wanted| wanted.displayname) {
            self.keep(space, ProfileChange::Nickname(Some(&nickname))).await?;
        }
        Ok(())
    }

    /// The account data of a room changed, on this device or another.
    pub(super) async fn on_account_data(
        &self,
        room: &RoomId,
        event_type: &str,
        content: &Value,
    ) -> Result<Vec<Update>> {
        if event_type != events::PROFILE || !self.lock().followed.contains_key(room) {
            return Ok(Vec::new());
        }
        if self.take_in_profile(room, content) {
            self.look_soon(room);
            self.persist(room).await?;
            return Ok(vec![Update::Changed(room.clone())]);
        }
        Ok(Vec::new())
    }

    /// Whether what the account wants to show is news to this device.
    fn take_in_profile(&self, space: &RoomId, content: &Value) -> bool {
        let now = self.clock.now();
        let mut inner = self.lock();
        let followed = inner.followed.get_mut(space);
        followed.is_some_and(|f| f.adopt_profile(content, now))
    }

    /// The account's own member event in `room`, the space or a channel of
    /// it, says `content`, in the place of `replaced`.
    pub(super) fn check_shown(&self, space: &RoomId, room: &RoomId, content: &Value, replaced: Option<&ReplacedState>) {
        {
            let now = self.clock.now();
            let mut inner = self.lock();
            let Some(f) = inner.followed.get_mut(space) else {
                return;
            };
            if membership(content) != Some(Membership::Join) {
                return;
            }
            let picture = content.get("avatar_url").and_then(Value::as_str);
            if room == space && picture.is_some() && picture == f.pictures.unconfirmed().map(MediaUri::as_str) {
                f.look.by(now);
            }
            if !f.profile.is_off(content) {
                return;
            }
            // This device joined it, and could not write it before the sync.
            if f.profile.to_write.contains(room) {
                f.look.by(now);
                return;
            }
            let before = replaced.and_then(|r| membership(r.content.as_ref()?));
            f.profile.in_doubt |= before == Some(Membership::Join);
        }
        self.look_soon(space);
    }

    /// Asks the server what the account wants to show in a joined community,
    /// unless this device knows. Whether that is news.
    pub(super) async fn learn_profile(&self, space: &RoomId) -> Result<bool> {
        if self.profile_in(space).is_none_or(|p| p.known) {
            return Ok(false);
        }
        let Ok(content) = self.matrix.room_account_data(space, events::PROFILE).await else {
            Self::retry_later(&mut self.lock(), self.clock.now());
            return Ok(false);
        };
        let news = self.take_in_profile(space, &content.unwrap_or_default());
        {
            let now = self.clock.now();
            let mut inner = self.lock();
            let f = inner.followed.get_mut(space).ok_or_else(not_followed)?;
            if f.profile.wanted == RoomProfile::default() {
                // Those that this device joined show the global profile.
                f.profile.to_write.clear();
            } else if !f.profile.to_write.is_empty() {
                f.look.by(now);
            }
        }
        if news {
            self.look_soon(space);
        }
        self.persist(space).await?;
        Ok(news)
    }

    /// Looks over the rooms of a community in which the account wants to
    /// show something of its own, or has put a picture: what this device saw
    /// before it stopped and had not corrected yet it does not remember.
    pub(super) fn look_after_start(&self, space: &RoomId) {
        let has_something = |f: &Followed| !f.profile.is_blank() || !f.pictures.is_empty();
        if self.lock().followed.get(space).is_some_and(has_something) {
            self.look_soon(space);
        }
    }

    /// Looks over the rooms of `space` in a few seconds, or later when it
    /// did so often lately.
    fn look_soon(&self, space: &RoomId) {
        let now = self.clock.now();
        let mut random = [0u8; 1];
        self.rng.fill_bytes(&mut random);
        let spread = LOOK_SPREAD * u32::from(random[0]) / u32::from(u8::MAX);
        if let Some(f) = self.lock().followed.get_mut(space) {
            let wait = f.look.wait(now, spread);
            f.look.by(now.saturating_add(wait));
        }
    }

    /// The part of [`Engine::tick`] about how the account shows in its
    /// communities.
    pub(super) async fn look_over_profiles(&self, now: Timestamp) -> Result<Vec<Update>> {
        let due: Vec<RoomId> = {
            let inner = self.lock();
            let due = inner
                .followed
                .iter()
                .filter(|(_, f)| f.look.at.is_some_and(|at| at <= now));
            due.map(|(space, _)| space.clone()).collect()
        };
        let mut updates = Vec::new();
        for space in due {
            if self.look_over(&space).await? {
                updates.push(Update::Changed(space));
            }
        }
        Ok(updates)
    }

    /// Looks over the space and the channels the account is in, and writes
    /// those that do not show it as it wants to. Whether that is something
    /// else than this device knew.
    ///
    /// It holds [`Engine::ops`] for one room at a time: a community can have
    /// many, and neither the sync nor the user should wait for all of them.
    async fn look_over(&self, space: &RoomId) -> Result<bool> {
        let mut news = false;
        let (rooms, mut corrected) = {
            let _op = self.ops.lock().await;
            if let Some(f) = self.lock().followed.get_mut(space) {
                f.look.at = None;
            }
            let rooms = self.shown_rooms(space);
            if rooms.is_empty() {
                return Ok(false);
            }
            if self.anything_off(space, &rooms).await {
                // Another device may have changed it since the last sync.
                match self.matrix.room_account_data(space, events::PROFILE).await {
                    Ok(content) => news = self.take_in_profile(space, &content.unwrap_or_default()),
                    Err(_) => {
                        self.look_failed(space);
                        return Ok(false);
                    }
                }
            }
            let everywhere = self.settle_doubt(space, &rooms).await;
            (rooms, everywhere)
        };
        let (mut stopped, mut passed_over) = (false, false);
        for room in rooms {
            let_others_go().await;
            let _op = self.ops.lock().await;
            match self.show_in(space, &room).await {
                Ok(written) => corrected |= written,
                Err(e) if e.kind.is_retryable() => {
                    stopped = true;
                    break;
                }
                // Not a room to write in, whatever the last sync says: the
                // next event there, or the next start, comes back to it.
                Err(_) => passed_over = true,
            }
        }
        // Not before all rooms show the account with its new picture.
        let is_done = !stopped && self.settle_pictures(space).await.is_ok();
        let _op = self.ops.lock().await;
        if !is_done {
            self.look_failed(space);
        } else {
            self.looked(space, corrected, passed_over);
        }
        self.persist(space).await?;
        Ok(news)
    }

    /// The space and the channels of `space` the account is in, to show it
    /// in; none while it is not a member.
    fn shown_rooms(&self, space: &RoomId) -> Vec<RoomId> {
        let inner = self.lock();
        let Some(f) = inner.followed.get(space) else {
            return Vec::new();
        };
        if !inner.joined(space, &self.me) || f.space.dissolved.is_some() {
            return Vec::new();
        }
        let is_in = |room: &RoomId| {
            let state = f.channels.get(room);
            state.is_some_and(|s| s.membership == Some(Membership::Join))
        };
        let channels = f.space.approval_order().into_iter().map(|c| c.room);
        std::iter::once(space.clone()).chain(channels.filter(is_in)).collect()
    }

    /// Whether one of `rooms` does not show the account as it wants to, as
    /// far as this device knows.
    async fn anything_off(&self, space: &RoomId, rooms: &[RoomId]) -> bool {
        for room in rooms {
            // An error here comes again when it is written.
            if self.is_off(space, room).await.unwrap_or(true) {
                return true;
            }
        }
        false
    }

    /// Has all of `rooms` written if they are in doubt
    /// ([`OwnProfile::in_doubt`]), unless another device of the account saw
    /// to them by now. If the account wants nothing of its own there,
    /// another name can stay. Whether they are to be written.
    async fn settle_doubt(&self, space: &RoomId, rooms: &[RoomId]) -> bool {
        let off = self.anything_off(space, rooms).await;
        let mut inner = self.lock();
        let Some(profile) = inner.followed.get_mut(space).map(|f| &mut f.profile) else {
            return false;
        };
        let in_doubt = std::mem::take(&mut profile.in_doubt);
        let everywhere = in_doubt && off && profile.wanted != RoomProfile::default();
        if everywhere {
            profile.to_write.extend(rooms.iter().cloned());
        }
        everywhere
    }

    /// Whether `room` does not show the account as it wants to, by the last
    /// sync, or this device is to write it whatever that says.
    async fn is_off(&self, space: &RoomId, room: &RoomId) -> Result<bool> {
        let Some(profile) = self.profile_in(space) else {
            return Ok(false);
        };
        if profile.is_blank() {
            return Ok(false);
        }
        if profile.to_write.contains(room) {
            return Ok(true);
        }
        let shown = self.matrix.state(room, "m.room.member", self.me.as_str()).await?;
        Ok(shown.is_some_and(|shown| profile.is_off(&shown)))
    }

    fn profile_in(&self, space: &RoomId) -> Option<OwnProfile> {
        self.lock().followed.get(space).map(|f| f.profile.clone())
    }

    /// Shows the account in `room`, the space or a channel of it, as it wants
    /// to, unless it does already or the account is no longer in there.
    /// Whether this device corrected something it had not caused.
    async fn show_in(&self, space: &RoomId, room: &RoomId) -> Result<bool> {
        if !self.shown_rooms(space).contains(room) || !self.is_off(space, room).await? {
            self.written(space, room);
            return Ok(false);
        }
        // The name is for this community: another one's room does not get it.
        if room != space {
            self.own_channel(space, room).await?;
        }
        let Some(profile) = self.profile_in(space) else {
            return Ok(false);
        };
        self.matrix.set_own_room_profile(room, &profile.wanted).await?;
        self.written(space, room);
        Ok(!profile.to_write.contains(room))
    }

    /// `room` shows the account as it wants to, or never will.
    fn written(&self, space: &RoomId, room: &RoomId) {
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.profile.to_write.remove(room);
        }
    }

    /// A look went through all rooms, but `passed_over` some that this device
    /// could not write in.
    fn looked(&self, space: &RoomId, corrected: bool, passed_over: bool) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let Some(f) = inner.followed.get_mut(space) else {
            return;
        };
        f.look.failed = 0;
        if corrected {
            f.look.corrected = f.look.corrected.saturating_add(1);
            f.look.last_corrected = Some(now);
        }
        // Unless there is news since: then the next look sees to it.
        if f.look.at.is_none() && !passed_over {
            f.profile.before.clear();
        }
    }

    /// The network or the server stopped a look.
    fn look_failed(&self, space: &RoomId) {
        let now = self.clock.now();
        if let Some(f) = self.lock().followed.get_mut(space) {
            let wait = doubled(RETRY_AFTER, f.look.failed);
            f.look.failed = f.look.failed.saturating_add(1);
            f.look.by(now.saturating_add(wait));
        }
    }
}
