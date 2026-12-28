// SPDX-License-Identifier: AGPL-3.0-only

//! What the owner and admins change in a community: its profile, settings,
//! channels, roles and mutes ([`Engine::change`]), and who is in it
//! ([`Engine::remove`], [`Engine::ban`], [`Engine::unban`]).
//!
//! A change is a state event in the space. The engine checks first whether
//! the account may make it ([`crate::roles`]), changes what is there and
//! writes it, and then waits for the reconciler's result ([`crate::ops`]).
//! The account's own server refuses at once what cannot take effect, with
//! the codes of `contracts/errors/community.yaml`. What the community's
//! server rejects later fails with the same codes, so there is one way to
//! say why.
//!
//! Removals and bans are memberships of the space, in effect as soon as the
//! server took them; the reconciler follows in every channel.

use futures::channel::oneshot;
use serde_json::{Map, Value, json};
use usir_types::error_codes::{
    USIR_COMMUNITY_INVALID_MUTE_TARGET, USIR_COMMUNITY_INVALID_STATE, USIR_COMMUNITY_LIMIT_EXCEEDED,
    USIR_COMMUNITY_UNSUPPORTED_CHANGE,
};
use usir_types::matrix::StateEvent;
use usir_types::{JoinMode, MediaUri};

use super::pictures::AVATAR;
use super::*;
use crate::events::{FileUploaders, Picture, RejectReason};
use crate::ops::Outcome;
use crate::roles::{MemberAction, Role};

/// How long [`Engine::change`] waits for the community's server to confirm
/// a change. The reconciler reports once it has applied it to every
/// channel, which takes seconds with 30 of them.
pub const CONFIRM_WITHIN: Duration = Duration::from_secs(20);

/// The content of a state event.
type Content = Map<String, Value>;

/// A change that the owner or an admin makes to a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The name, 1 to 64 characters.
    Name(String),
    /// The description, at most 1,000 characters; `None` takes it away.
    Description(Option<String>),
    /// The picture; `None` takes it away. The engine sees to its claim from
    /// here on, and to that of the one that it takes the place of
    /// ([`super::pictures`]).
    Avatar(Option<Picture>),
    /// How people join. From [`JoinMode::Open`] to another, the reconciler
    /// encrypts every channel, and there is no way back. A community that
    /// only invited people join is not in the directory: that change also
    /// takes it out.
    JoinMode(JoinMode),
    /// How many days the community's server keeps chat channel messages,
    /// within what that server allows.
    Retention {
        /// Days.
        days: u32,
    },
    /// Whether new members see chat channel messages from before they
    /// joined.
    HistoryVisible(bool),
    /// Who may upload group files.
    FileUploaders(FileUploaders),
    /// A new chat channel after the others.
    AddChannel {
        /// Its name, 1 to 64 characters.
        name: String,
    },
    /// Another name for a channel of any kind.
    RenameChannel {
        /// Its key.
        key: String,
        /// The new name, 1 to 64 characters.
        name: String,
    },
    /// Another place for a channel in the list.
    MoveChannel {
        /// Its key.
        key: String,
        /// Its position in the list afterwards; beyond the end: the last.
        position: usize,
    },
    /// Deletes a chat channel with its messages. The announcements and the
    /// group files stay.
    RemoveChannel {
        /// Its key.
        key: String,
    },
    /// Makes a member an admin.
    MakeAdmin(UserId),
    /// Makes an admin an ordinary member again.
    RevokeAdmin(UserId),
    /// Hands the community to a member on its server. The account is an
    /// ordinary member from then on.
    TransferTo(UserId),
    /// Mutes an ordinary member in every channel.
    Mute {
        /// The member.
        user: UserId,
        /// When the mute ends.
        until: Timestamp,
    },
    /// Lifts a mute.
    Unmute(UserId),
    /// Mutes everyone but the owner and admins, or lifts that.
    MuteAll(bool),
    /// Puts the community into the directory, or changes what it says
    /// there.
    List {
        /// Key of one of the directory's interest categories.
        category: String,
        /// 1 to 5 tags of 1 to 32 characters each.
        tags: Vec<String>,
        /// The language, a BCP 47 tag.
        lang: String,
    },
    /// Takes the community out of the directory.
    Unlist,
    /// The question applicants answer, 1 to 500 characters; `None`: none.
    JoinQuestion(Option<String>),
    /// Dissolves the community, for good: the reconciler takes everyone out
    /// and deletes the rooms.
    Dissolve,
}

/// Whether a change took effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The community's server applied it, or the community was that way
    /// already.
    Applied,
    /// Written, and not confirmed within [`CONFIRM_WITHIN`]. The view shows
    /// it once a sync brings it. If the community's server rejects it after
    /// all, the view says so ([`Hint::ChangeRejected`]).
    Unconfirmed,
}

/// What a change asks of the account.
pub(super) enum Permission<'a> {
    Community(Action),
    Member(MemberAction, &'a UserId),
}

impl Change {
    fn permission(&self) -> Permission<'_> {
        use Permission::{Community, Member};
        match self {
            Self::Name(_) | Self::Description(_) | Self::Avatar(_) => Community(Action::EditProfile),
            Self::JoinMode(_) => Community(Action::ChangeJoinMode),
            Self::Retention { .. } => Community(Action::ChangeRetention),
            Self::HistoryVisible(_) => Community(Action::ChangeHistoryVisibility),
            Self::FileUploaders(_) => Community(Action::ChangeFileUploaders),
            Self::AddChannel { .. }
            | Self::RenameChannel { .. }
            | Self::MoveChannel { .. }
            | Self::RemoveChannel { .. } => Community(Action::ManageChannels),
            Self::MakeAdmin(user) => Member(MemberAction::MakeAdmin, user),
            Self::RevokeAdmin(user) => Member(MemberAction::RevokeAdmin, user),
            Self::TransferTo(user) => Member(MemberAction::TransferTo, user),
            Self::Mute { user, .. } => Member(MemberAction::Mute, user),
            Self::Unmute(user) => Member(MemberAction::Unmute, user),
            Self::MuteAll(_) => Community(Action::MuteAll),
            Self::List { .. } | Self::Unlist => Community(Action::EditListing),
            Self::JoinQuestion(_) => Community(Action::EditJoinQuestion),
            Self::Dissolve => Community(Action::Dissolve),
        }
    }
}

impl Engine {
    /// Changes a community and waits up to [`CONFIRM_WITHIN`] for its
    /// server to apply the change; call it beside [`Engine::handle`], which
    /// brings the answer. What an earlier change wrote is not written again:
    /// both have its outcome.
    ///
    /// Fails with `M_FORBIDDEN` when the account may not do this now, with
    /// `NotFound` for a member or channel that is not there (any more),
    /// with `InvalidInput` for a text or list out of bounds, and with the
    /// codes `USIR_COMMUNITY_*` when a server does not take the change.
    ///
    /// [`Change::JoinMode`] for invited people only may need two events; if
    /// the second one fails, the first stays: the community is out of the
    /// directory.
    pub async fn change(&self, space: &RoomId, change: Change) -> Result<Effect> {
        let waiters = {
            let _op = self.ops.lock().await;
            self.may(space, &change.permission())?;
            self.note_picture(space, &change).await?;
            let draft = self.draft(space, &change).await?;
            let waiters = self.write(draft).await?;
            self.remember(space, &change).await?;
            waiters
        };
        if change == Change::Dissolve {
            // The reconciler takes everyone out instead of reporting.
            return Ok(Effect::Applied);
        }
        self.confirmed(waiters).await
    }

    /// Removes `user` from the community, with `reason` for them, or takes
    /// their invitation back. For the owner and admins, by
    /// [`view::actions_on`]. An admin whom the owner removes is no admin any
    /// more, also if they come back.
    pub async fn remove(&self, space: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let _op = self.ops.lock().await;
        self.may(space, &Permission::Member(MemberAction::Remove, user))?;
        let reason = reason_given(reason)?;
        self.take_admin_role(space, user).await?;
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.in_room(space, || self.matrix.kick(space, user, reason))
        })
        .await?;
        Ok(())
    }

    /// Bans `user` from the community, with `reason` for them: a member, an
    /// applicant, or an account that is not in it. Otherwise like
    /// [`Self::remove`].
    pub async fn ban(&self, space: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let _op = self.ops.lock().await;
        self.may(space, &Permission::Member(MemberAction::Ban, user))?;
        let reason = reason_given(reason)?;
        self.take_admin_role(space, user).await?;
        // A server with nobody in the space hears of an invitation taken
        // back, but not of a ban: the invitation would stay there.
        if self.membership_in(space, user) == Some(Membership::Invite) {
            let taken_back = with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
                self.in_room(space, || self.matrix.kick(space, user, reason))
            });
            match taken_back.await {
                // They declined it just now.
                Err(e) if e.kind == ErrorKind::Forbidden => {}
                other => drop(other?),
            }
        }
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.in_room(space, || self.matrix.ban(space, user, reason))
        })
        .await?;
        Ok(())
    }

    /// Lifts the ban of `user`, who may then join, apply or be invited
    /// again. For the owner and admins.
    pub async fn unban(&self, space: &RoomId, user: &UserId) -> Result<()> {
        let _op = self.ops.lock().await;
        self.may(space, &Permission::Community(Action::ManageBans))?;
        if self.membership_in(space, user) != Some(Membership::Ban) {
            return Err(UsirError::not_found("the account is not banned"));
        }
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.in_room(space, || self.matrix.unban(space, user, None))
        })
        .await?;
        Ok(())
    }

    /// The accounts banned from one community, the latest ban first; empty
    /// unless the member is the owner or an admin.
    pub fn banned(&self, space: &RoomId) -> Option<Vec<BannedAccount>> {
        let inner = self.lock();
        Some(inner.followed.get(space)?.banned(&self.me))
    }

    /// Fails as a call for `action` would when the account may not do it in
    /// the community now. For whoever prepares such a call, such as with a
    /// picture that has to be on the server first.
    pub fn check_allowed(&self, space: &RoomId, action: Action) -> Result<()> {
        self.may(space, &Permission::Community(action))
    }

    pub(super) fn may(&self, space: &RoomId, permission: &Permission<'_>) -> Result<()> {
        let now = self.clock.now();
        let inner = self.lock();
        let f = inner.followed.get(space).ok_or_else(not_followed)?;
        let allowed = match permission {
            Permission::Community(action) => inner.view(f, &self.me, now).actions.contains(action),
            Permission::Member(action, user) => {
                let actions = view::actions_on(&f.space, &self.me, user, &f.community.server_name);
                let there = f.space.members.get(user).is_some_and(view::listed);
                if !actions.contains(action) && !there {
                    return Err(UsirError::not_found("not a member of the community"));
                }
                actions.contains(action)
            }
        };
        if allowed { Ok(()) } else { Err(not_allowed()) }
    }

    /// The membership of `user` in `space`, if this device has it.
    pub(super) fn membership_in(&self, space: &RoomId, user: &UserId) -> Option<Membership> {
        self.lock().followed.get(space)?.space.membership_of(user)
    }

    /// Takes `user`, who is about to leave the community, off the list of
    /// admins ([`Draft::edit_admins`]). Only the owner removes admins.
    async fn take_admin_role(&self, space: &RoomId, user: &UserId) -> Result<()> {
        let role = self.lock().followed.get(space).map(|f| f.space.role_of(user));
        if role == Some(Role::Admin) {
            let draft = self.draft(space, &Change::RevokeAdmin(user.clone())).await?;
            self.write(draft).await?;
        }
        Ok(())
    }

    /// Takes the picture `uri`, whose file is gone, away from the community,
    /// unless it has another one by now. The server refuses that when the
    /// account may not do it any more, and then nothing is left to do.
    pub(super) async fn take_picture_down(&self, space: &RoomId, uri: &MediaUri) -> Result<()> {
        let shown = self.content(space, AVATAR, "").await?.unwrap_or_default();
        if shown.get("url") != Some(&json!(uri)) {
            return Ok(());
        }
        let draft = self.draft(space, &Change::Avatar(None)).await?;
        match self.write(draft).await {
            Err(e) if e.kind.is_retryable() => Err(e),
            _ => Ok(()),
        }
    }

    /// The state events that bring `change` about, in order; none if the
    /// community is that way already.
    async fn draft<'a>(&'a self, space: &'a RoomId, change: &Change) -> Result<Draft<'a>> {
        let mut draft = Draft {
            engine: self,
            space,
            events: Vec::new(),
            earlier: Vec::new(),
        };
        match change {
            Change::Name(name) => {
                let name = text(name, events::MAX_NAME)?;
                draft.put("m.room.name", "", json!({ "name": name })).await?;
            }
            Change::Description(new) => {
                let topic = json!({ "topic": description(new.as_deref())? });
                draft.put("m.room.topic", "", topic).await?;
            }
            Change::Avatar(picture) => {
                let shown = picture.as_ref().map(|picture| json!({ "url": picture.uri }));
                draft.put(AVATAR, "", shown.unwrap_or_else(|| json!({}))).await?;
            }
            Change::JoinMode(mode) => {
                let encrypted = self.lock().followed.get(space).is_some_and(|f| f.space.encrypted());
                if encrypted && !mode.encrypted() {
                    return Err(unsupported_change("an encrypted community cannot become open"));
                }
                if *mode == JoinMode::Invite {
                    draft.unlist().await?;
                }
                draft.set("join_mode", json!(mode)).await?;
            }
            Change::Retention { days } => draft.set("retention_days", json!(days)).await?,
            Change::HistoryVisible(visible) => draft.set("history_visible", json!(visible)).await?,
            Change::FileUploaders(uploaders) => draft.set("file_uploaders", json!(uploaders)).await?,
            Change::AddChannel { name } => {
                let name = text(name, events::MAX_NAME)?;
                let key = self.new_channel_key();
                draft
                    .edit_channels(|channels| {
                        let orders = channels.iter().filter_map(|c| c.get("order")?.as_u64());
                        let order = orders.max().map_or(0, |last| last.saturating_add(1));
                        channels.push(json!({ "key": key, "name": name, "kind": ChannelKind::Chat, "order": order }));
                        Ok(())
                    })
                    .await?;
            }
            Change::RenameChannel { key, name } => {
                let name = text(name, events::MAX_NAME)?;
                draft
                    .edit_channels(|channels| {
                        let channel = channels.iter_mut().find(|c| has_key(c, key)).ok_or_else(no_channel)?;
                        channel["name"] = json!(name);
                        Ok(())
                    })
                    .await?;
            }
            Change::MoveChannel { key, position } => {
                draft
                    .edit_channels(|channels| {
                        let sorted = events::sorted_channels(channels);
                        let mut keys: Vec<String> = sorted.into_iter().map(|c| c.key).collect();
                        let from = keys.iter().position(|k| k == key).ok_or_else(no_channel)?;
                        let moved = keys.remove(from);
                        keys.insert((*position).min(keys.len()), moved);
                        for channel in channels {
                            if let Some(order) = keys.iter().position(|k| has_key(channel, k)) {
                                channel["order"] = json!(order);
                            }
                        }
                        Ok(())
                    })
                    .await?;
            }
            Change::RemoveChannel { key } => {
                draft
                    .edit_channels(|channels| {
                        let at = channels.iter().position(|c| has_key(c, key)).ok_or_else(no_channel)?;
                        if channels[at]["kind"] != json!(ChannelKind::Chat) {
                            return Err(unsupported_change("the announcements and group files stay"));
                        }
                        channels.remove(at);
                        Ok(())
                    })
                    .await?;
            }
            Change::MakeAdmin(user) => draft.edit_admins(Some(user), None).await?,
            Change::RevokeAdmin(user) => draft.edit_admins(None, Some(user)).await?,
            Change::TransferTo(user) => draft.set("owner", json!(user)).await?,
            Change::Mute { user, until } => {
                if *until <= self.clock.now() {
                    return Err(UsirError::invalid_input("the mute would be over already"));
                }
                let content = json!({ "v": 1, "until_ts": until.as_millis() });
                draft.put(events::MUTE, events::mute_state_key(user), content).await?;
            }
            Change::Unmute(user) => draft.clear(events::MUTE, events::mute_state_key(user)).await?,
            Change::MuteAll(enabled) => {
                let before = self.content(space, events::MUTE_ALL, "").await?.unwrap_or_default();
                let mut after = before.clone();
                if events::parse_mute_all(&Value::Object(before.clone())) != *enabled {
                    after = with(after, [("enabled", json!(enabled))]);
                }
                draft.write(events::MUTE_ALL, "", Some(&before), after);
            }
            Change::List { category, tags, lang } => {
                let (category, tags, lang) = (category_key(category)?, tag_list(tags)?, language(lang)?);
                let fields = [
                    ("listed", json!(true)),
                    ("category", json!(category)),
                    ("tags", json!(tags)),
                    ("lang", json!(lang)),
                ];
                draft.edit_or_new(events::LISTING, fields).await?;
            }
            Change::Unlist => draft.unlist().await?,
            Change::JoinQuestion(Some(question)) => {
                let question = text(question, events::MAX_JOIN_QUESTION)?;
                draft
                    .edit_or_new(events::JOIN_QUESTION, [("question", json!(question))])
                    .await?;
            }
            Change::JoinQuestion(None) => draft.clear(events::JOIN_QUESTION, "").await?,
            Change::Dissolve => {
                let content = json!({ "v": 1, "dissolved_ts": self.clock.now().as_millis() });
                draft.put(events::DISSOLVED, "", content).await?;
            }
        }
        Ok(draft)
    }

    /// The content of a state event of the space: what this device wrote
    /// last while no sync has brought it, otherwise what the gateway has.
    async fn content(&self, space: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Content>> {
        let unsynced = {
            let inner = self.lock();
            let changes = inner.followed.get(space).map(|f| &f.changes);
            changes.and_then(|c| c.unsynced(event_type, state_key).cloned())
        };
        let content = match unsynced {
            Some(content) => Some(content),
            None => self.matrix.state(space, event_type, state_key).await?,
        };
        Ok(content.and_then(object))
    }

    /// Writes the events of `draft` one after the other. Gives waiters for
    /// their outcomes, and for those of the earlier changes that brought
    /// about what `draft` asks for.
    async fn write(&self, draft: Draft<'_>) -> Result<Vec<oneshot::Receiver<Outcome>>> {
        let (space, mut waiters) = (draft.space, draft.earlier);
        for event in draft.events {
            let (id, _) = with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
                self.in_room(space, || self.matrix.send_state(space, event.clone()))
            })
            .await?;
            let now = self.clock.now();
            let had_refused = self.lock().followed.get_mut(space).is_some_and(|f| {
                let had_refused = f.refused.remove(&event.event_type).is_some();
                let waiter = f
                    .changes
                    .wrote(id, &event.event_type, &event.state_key, event.content, now);
                waiters.push(waiter);
                had_refused
            });
            if had_refused {
                self.tell_later(Update::Changed(space.clone()));
            }
        }
        Ok(waiters)
    }

    /// Notes what holds from now on, whatever the server shows: that the
    /// community is encrypted, or dissolved.
    async fn remember(&self, space: &RoomId, change: &Change) -> Result<()> {
        let encrypted = matches!(change, Change::JoinMode(mode) if mode.encrypted());
        // When, as the event says that every other phone reads.
        let dissolved = if *change == Change::Dissolve {
            let written = self.content(space, events::DISSOLVED, "").await?;
            written.and_then(|content| events::parse_dissolved(&Value::Object(content)))
        } else {
            None
        };
        if !encrypted && dissolved.is_none() {
            return Ok(());
        }
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.space.seen_encrypted |= encrypted;
            f.space.dissolved = f.space.dissolved.or(dissolved);
        }
        self.tell_later(Update::Changed(space.clone()));
        self.persist(space).await?;
        self.ensure_all_key_rules(space).await;
        Ok(())
    }

    async fn confirmed(&self, waiters: Vec<oneshot::Receiver<Outcome>>) -> Result<Effect> {
        let mut timeout = self.clock.sleep(CONFIRM_WITHIN);
        for waiter in waiters {
            match select(waiter, &mut timeout).await {
                Either::Left((Ok(Outcome::Applied), _)) => {}
                Either::Left((Ok(Outcome::Rejected { reason }), _)) => return Err(rejection(reason)),
                Either::Left((Err(_), _)) | Either::Right(_) => return Ok(Effect::Unconfirmed),
            }
        }
        Ok(Effect::Applied)
    }

    /// A key no channel of the community has had.
    fn new_channel_key(&self) -> String {
        let mut bytes = [0u8; 8];
        self.rng.fill_bytes(&mut bytes);
        format!("c{:016x}", u64::from_be_bytes(bytes))
    }
}

/// The state events of a change, as they come together.
struct Draft<'a> {
    engine: &'a Engine,
    space: &'a RoomId,
    events: Vec<StateEvent>,
    /// What an earlier change of this device wrote already, while its
    /// outcome is open: this one waits for the same.
    earlier: Vec<oneshot::Receiver<Outcome>>,
}

impl Draft<'_> {
    /// Writes `after` over `before`, unless it is the same.
    fn write(&mut self, event_type: &str, state_key: &str, before: Option<&Content>, after: Content) {
        if before != Some(&after) {
            let event = StateEvent::with_key(event_type, state_key, Value::Object(after));
            self.events.push(event);
        } else if let Some(f) = self.engine.lock().followed.get_mut(self.space) {
            self.earlier.extend(f.changes.wait_too(event_type, state_key));
        }
    }

    async fn put(&mut self, event_type: &str, state_key: &str, content: Value) -> Result<()> {
        let before = self.engine.content(self.space, event_type, state_key).await?;
        self.write(
            event_type,
            state_key,
            before.as_ref(),
            object(content).unwrap_or_default(),
        );
        Ok(())
    }

    /// Writes the empty content that takes an event back, if there is one.
    async fn clear(&mut self, event_type: &str, state_key: &str) -> Result<()> {
        let before = self.engine.content(self.space, event_type, state_key).await?;
        self.write(event_type, state_key, Some(&before.unwrap_or_default()), Content::new());
        Ok(())
    }

    /// Changes an event that every community has, keeping the fields this
    /// version does not know. Fails while the event is not known: written
    /// anew it would drop what it said.
    async fn edit(&mut self, event_type: &str, edit: impl FnOnce(&mut Content) -> Result<()>) -> Result<()> {
        let before = self.engine.content(self.space, event_type, "").await?;
        let before = before.ok_or_else(|| UsirError::not_found("the community's state is not known yet"))?;
        let mut after = before.clone();
        edit(&mut after)?;
        self.write(event_type, "", Some(&before), after);
        Ok(())
    }

    /// Sets `fields` of an event that a community may not have yet.
    async fn edit_or_new<const N: usize>(&mut self, event_type: &str, fields: [(&str, Value); N]) -> Result<()> {
        let before = self.engine.content(self.space, event_type, "").await?;
        let after = with(before.clone().unwrap_or_default(), fields);
        self.write(event_type, "", before.as_ref(), after);
        Ok(())
    }

    /// Sets one field of the settings.
    async fn set(&mut self, field: &str, value: Value) -> Result<()> {
        self.edit(events::SETTINGS, |settings| {
            settings.insert(field.to_owned(), value);
            Ok(())
        })
        .await
    }

    async fn edit_channels(&mut self, edit: impl FnOnce(&mut Vec<Value>) -> Result<()>) -> Result<()> {
        self.edit(events::CHANNELS, |content| {
            let channels = content.get_mut("channels").and_then(Value::as_array_mut);
            edit(channels.ok_or_else(no_channel)?)
        })
        .await
    }

    /// Puts `add` on the list of admins and takes `out` off it, together
    /// with those who left or were taken out: the server keeps them on it,
    /// and they would be admins again as soon as they came back.
    async fn edit_admins(&mut self, add: Option<&UserId>, out: Option<&UserId>) -> Result<()> {
        let (engine, space) = (self.engine, self.space);
        let gone = |admin: &Value| {
            let membership = admin.as_str().and_then(|a| engine.membership_in(space, &a.into()));
            membership.is_some_and(|m| m != Membership::Join)
        };
        self.edit(events::ROLES, |roles| {
            let admins = roles.get_mut("admins").and_then(Value::as_array_mut);
            let admins = admins.ok_or_else(|| UsirError::not_found("the list of admins is not known yet"))?;
            admins.retain(|admin| !gone(admin) && out.is_none_or(|user| admin != user.as_str()));
            if let Some(user) = add.filter(|user| !admins.iter().any(|admin| admin == user.as_str())) {
                admins.push(json!(user));
            }
            Ok(())
        })
        .await
    }

    async fn unlist(&mut self) -> Result<()> {
        let before = self.engine.content(self.space, events::LISTING, "").await?;
        let before = before.unwrap_or_default();
        let mut after = before.clone();
        if let Some(listed) = after.get_mut("listed") {
            *listed = json!(false);
        }
        self.write(events::LISTING, "", Some(&before), after);
        Ok(())
    }
}

/// The content of a state event; `None` if it is not one.
fn object(content: Value) -> Option<Content> {
    match content {
        Value::Object(content) => Some(content),
        _ => None,
    }
}

/// `content` with `fields` set, version 1 unless it says another.
fn with<const N: usize>(mut content: Content, fields: [(&str, Value); N]) -> Content {
    content.entry("v").or_insert(json!(1));
    for (field, value) in fields {
        content.insert(field.to_owned(), value);
    }
    content
}

fn has_key(channel: &Value, key: &str) -> bool {
    channel.get("key").and_then(Value::as_str) == Some(key)
}

fn no_channel() -> UsirError {
    UsirError::not_found("no such channel in the community")
}

/// The change a server would refuse the same way.
fn unsupported_change(detail: &str) -> UsirError {
    UsirError::new(ErrorKind::Forbidden, USIR_COMMUNITY_UNSUPPORTED_CHANGE, detail)
}

/// Why a change failed that the reconciler rejected: with the code with
/// which the account's own server refuses the same.
fn rejection(reason: RejectReason) -> UsirError {
    let code = match reason {
        RejectReason::InvalidMuteTarget => USIR_COMMUNITY_INVALID_MUTE_TARGET,
        RejectReason::LimitExceeded => USIR_COMMUNITY_LIMIT_EXCEEDED,
        RejectReason::UnsupportedChange => USIR_COMMUNITY_UNSUPPORTED_CHANGE,
        RejectReason::InvalidFormat | RejectReason::InsufficientPower | RejectReason::Other => {
            USIR_COMMUNITY_INVALID_STATE
        }
    };
    UsirError::new(ErrorKind::Forbidden, code, "the community's server rejected the change")
}

/// `text` without the white space around it, if that leaves 1 to `max`
/// characters.
pub(super) fn text(text: &str, max: usize) -> Result<&str> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max {
        return Err(UsirError::invalid_input(format!("not 1 to {max} characters")));
    }
    Ok(text)
}

/// The description of a community without the white space around it, if it
/// has at most [`events::MAX_DESCRIPTION`] characters; empty for none.
pub(super) fn description(text: Option<&str>) -> Result<&str> {
    let text = text.unwrap_or_default().trim();
    if text.chars().count() > events::MAX_DESCRIPTION {
        return Err(UsirError::invalid_input("the description is too long"));
    }
    Ok(text)
}

/// The reason of a removal or ban; a blank one is none.
fn reason_given(reason: Option<&str>) -> Result<Option<&str>> {
    reason
        .filter(|r| !r.trim().is_empty())
        .map(|r| text(r, events::MAX_CLOSING_REASON))
        .transpose()
}

/// The key of an interest category as the directory writes it.
fn category_key(key: &str) -> Result<&str> {
    let mut chars = key.bytes();
    let fits = key.len() <= 32
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
    if fits {
        Ok(key)
    } else {
        Err(UsirError::invalid_input("not the key of an interest category"))
    }
}

fn tag_list(tags: &[String]) -> Result<Vec<&str>> {
    let tags: Vec<&str> = tags.iter().map(|t| text(t, events::MAX_TAG)).collect::<Result<_>>()?;
    let different: BTreeSet<&str> = tags.iter().copied().collect();
    if tags.is_empty() || tags.len() > events::MAX_TAGS || different.len() < tags.len() {
        return Err(UsirError::invalid_input("not 1 to 5 different tags"));
    }
    Ok(tags)
}

/// A language tag in the shape C4 takes.
fn language(tag: &str) -> Result<&str> {
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    let fits = tag.len() <= 35
        && (2..=3).contains(&primary.len())
        && primary.bytes().all(|c| c.is_ascii_alphabetic())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphanumeric()));
    if fits {
        Ok(tag)
    } else {
        Err(UsirError::invalid_input("not a language tag"))
    }
}
