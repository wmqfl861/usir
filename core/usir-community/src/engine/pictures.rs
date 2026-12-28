// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures that the account has put on its server for a community: the
//! community's ([`Change::Avatar`]), and its own there in place of the one of
//! its global profile ([`Engine::set_avatar`]).
//!
//! A server keeps a file by a claim (docs/adr/0038): for a day at first, and
//! once the app has said which event shows it, until somebody gives the claim
//! up. The file of a message goes with the message, but nobody can delete the
//! event of a picture. So one that another took the place of would stay for
//! ever, although the user meant it to be gone, and take the space of the
//! community and of the account.
//!
//! So this device notes a picture before anything shows it. When it looks
//! over the community ([`Engine::look_over`]) it says of a picture that shows
//! which event does it, and gives up one that showed and does not any more.
//! One that it never saw it leaves to the server, which drops it after the
//! day: the answer to a change may have been lost, and then the picture shows
//! later after all.
//!
//! Whoever takes a picture away need not have put it there:
//!
//! - The account's last phone may have, for the account's own. Its claim is
//!   in the account data, next to its address.
//! - The owner's last phone may have, or the last owner, for the community's.
//!   The last owner's phone sees that it shows no more. There may be no such
//!   phone by now: then the one that took the picture away finds the claim
//!   among the files that the server keeps for the community. Every owner has
//!   an account on that server.

use usir_types::MediaUri;
use usir_types::error_codes::{USIR_MEDIA_CLAIM_EXPIRED, USIR_MEDIA_CLAIM_NOT_FOUND};
use usir_types::media::InCommunity;

use super::*;
use crate::events::{Picture, ProfileChange};

/// The state event with the picture of a community.
pub(super) const AVATAR: &str = "m.room.avatar";

/// How long this device remembers a picture that it never saw anywhere. The
/// server has dropped it by then.
pub(super) const REMEMBERED_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// Whose picture it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Whose {
    /// The community's.
    Community,
    /// The account's own there.
    Member,
}

/// How far a picture has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    /// This device has not seen it anywhere yet.
    New,
    /// It showed, and the server may have heard which event does it.
    Shown,
    /// The server has heard it, and keeps the file until it is given up.
    Confirmed,
}

/// A picture that the account has on its server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    uri: MediaUri,
    whose: Whose,
    noted: Timestamp,
    stage: Stage,
}

/// What this device knows of the pictures that the account has on its server
/// for one community. The archive keeps it with what else is at hand there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Pictures {
    /// The claim of the account's own picture, by the account data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<String>,
    /// All of them, by their claims.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    kept: BTreeMap<String, Kept>,
    /// Pictures of the community whose claims this device does not have, and
    /// in whose place it put another one or none.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    replaced: BTreeSet<MediaUri>,
}

impl Pictures {
    /// This device knows of none.
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn note(&mut self, picture: &Picture, whose: Whose, now: Timestamp) -> &mut Kept {
        let new = || Kept {
            uri: picture.uri.clone(),
            whose,
            noted: now,
            stage: Stage::New,
        };
        self.kept.entry(picture.claim_id.clone()).or_insert_with(new)
    }

    /// The account's own picture is `own`, by the account data, and those
    /// `before` it were, the latest first.
    pub(super) fn adopt(&mut self, own: Option<Picture>, before: impl Iterator<Item = Picture>, now: Timestamp) {
        for picture in own.iter().cloned().chain(before) {
            if self.own.as_ref() == Some(&picture.claim_id) {
                // This device has heard of it, and of all before it.
                break;
            }
            let kept = self.note(&picture, Whose::Member, now);
            kept.stage = kept.stage.max(Stage::Shown);
        }
        self.own = own.map(|own| own.claim_id);
    }

    /// The account's own picture, while the server is still to hear which
    /// event shows it.
    pub(super) fn unconfirmed(&self) -> Option<&MediaUri> {
        let own = self.kept.get(self.own.as_ref()?)?;
        (own.stage < Stage::Confirmed).then_some(&own.uri)
    }
}

/// The picture that `event` says a community or a member has.
fn picture_in(event: &RoomEvent, field: &str) -> Option<MediaUri> {
    MediaUri::parse(event.content.get(field)?.as_str()?)
}

impl Engine {
    /// Notes the picture that `change` gives the community, and the one that
    /// it takes away, before the server hears of it: the answer may be lost.
    pub(super) async fn note_picture(&self, space: &RoomId, change: &Change) -> Result<()> {
        let Change::Avatar(picture) = change else {
            return Ok(());
        };
        let shown = self.picture_event(space).await?;
        let shown = shown.and_then(|event| picture_in(&event, "url"));
        if let Some(f) = self.lock().followed.get_mut(space) {
            let pictures = &mut f.pictures;
            if let Some(picture) = picture {
                pictures.note(picture, Whose::Community, self.clock.now());
            }
            let is_known = |uri: &MediaUri| pictures.kept.values().any(|kept| kept.uri == *uri);
            pictures.replaced.extend(shown.filter(|uri| !is_known(uri)));
        }
        self.persist(space).await
    }

    /// Says of the pictures of the account that show in a community by now
    /// which event does it, and gives up those that do not any more. Fails
    /// when the network or the server stopped it: what is left is for the
    /// next look.
    pub(super) async fn settle_pictures(&self, space: &RoomId) -> Result<()> {
        if self.pictures_in(space).is_empty() {
            return Ok(());
        }
        let (kept, replaced) = {
            let _op = self.ops.lock().await;
            let event = self.picture_event(space).await?;
            let kept = self.settle_kept(space, event.as_ref()).await;
            let mut replaced = self.pictures_in(space).replaced;
            match &event {
                Some(event) => {
                    let shown = picture_in(event, "url");
                    replaced.retain(|uri| shown.as_ref() != Some(uri));
                }
                None => replaced.clear(),
            }
            (kept, replaced)
        };
        // There can be many files, and nobody should wait for the list.
        self.give_up_by_list(space, &replaced).await?;
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.pictures.replaced.retain(|uri| !replaced.contains(uri));
        }
        kept
    }

    pub(super) fn pictures_in(&self, space: &RoomId) -> Pictures {
        let inner = self.lock();
        let followed = inner.followed.get(space);
        followed.map(|f| f.pictures.clone()).unwrap_or_default()
    }

    /// The part of [`Self::settle_pictures`] about those whose claims this
    /// device has. `event` is that of the community's picture.
    async fn settle_kept(&self, space: &RoomId, event: Option<&RoomEvent>) -> Result<()> {
        let pictures = self.pictures_in(space);
        let now = self.clock.now();
        let mut settled = Ok(());
        for (claim_id, kept) in &pictures.kept {
            let shows = match kept.whose {
                Whose::Member => pictures.own.as_ref() == Some(claim_id),
                Whose::Community => match event {
                    Some(event) => picture_in(event, "url").as_ref() == Some(&kept.uri),
                    // This device does not have it yet.
                    None => continue,
                },
            };
            let done = if shows {
                self.confirm(space, claim_id, kept, event).await
            } else if kept.stage > Stage::New {
                self.give_up(space, claim_id).await
            } else {
                if kept.noted.saturating_add(REMEMBERED_FOR) <= now {
                    self.forget_picture(space, claim_id);
                }
                Ok(())
            };
            settled = settled.and(done);
        }
        settled
    }

    /// Tells the server which event shows the picture `kept`, once a sync has
    /// brought it. `event` is that of the community's picture.
    async fn confirm(&self, space: &RoomId, claim_id: &str, kept: &Kept, event: Option<&RoomEvent>) -> Result<()> {
        if kept.stage == Stage::Confirmed {
            return Ok(());
        }
        let event = match kept.whose {
            // The server takes only an event of the account.
            Whose::Community => event.filter(|event| event.sender == self.me).cloned(),
            Whose::Member => self.own_event_with(space, &kept.uri).await?,
        };
        let Some(event) = event else {
            return Ok(());
        };
        if kept.stage < Stage::Shown {
            // The answer may be lost, and the picture still has to go one day.
            self.set_stage(space, claim_id, Stage::Shown);
            self.persist(space).await?;
        }
        match self
            .server
            .confirm_media(claim_id, Some((space, &event.event_id)))
            .await
        {
            Ok(()) => self.set_stage(space, claim_id, Stage::Confirmed),
            // It comes too late: the server has deleted the file.
            Err(e) if is_gone(&e) => {
                if self.names_own(space, claim_id).await? {
                    self.show_as(space, ProfileChange::Picture(None)).await?;
                    self.lock().unsaved.insert(space.clone());
                }
                self.forget_picture(space, claim_id);
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// Has the server delete the picture of the claim `claim_id`, which shows
    /// no more.
    async fn give_up(&self, space: &RoomId, claim_id: &str) -> Result<()> {
        if self.names_own(space, claim_id).await? {
            // It shows again. The next sync says so.
            return Ok(());
        }
        match self.server.release_media(claim_id).await {
            Err(e) if !is_gone(&e) => Err(e),
            _ => {
                self.forget_picture(space, claim_id);
                Ok(())
            }
        }
    }

    /// Whether the account's own picture is the one of the claim `claim_id`,
    /// by the account data as the server has it now.
    async fn names_own(&self, space: &RoomId, claim_id: &str) -> Result<bool> {
        let content = self.matrix.room_account_data(space, events::PROFILE).await?;
        let own = content.as_ref().and_then(events::parse_own_picture);
        Ok(own.is_some_and(|own| own.claim_id == claim_id))
    }

    fn set_stage(&self, space: &RoomId, claim_id: &str, stage: Stage) {
        let mut inner = self.lock();
        let followed = inner.followed.get_mut(space);
        if let Some(kept) = followed.and_then(|f| f.pictures.kept.get_mut(claim_id)) {
            kept.stage = stage;
        }
    }

    fn forget_picture(&self, space: &RoomId, claim_id: &str) {
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.pictures.kept.remove(claim_id);
        }
    }

    /// The event that says which picture the community has, or that it has
    /// none any more, once a sync has brought one.
    async fn picture_event(&self, space: &RoomId) -> Result<Option<RoomEvent>> {
        let events = self.matrix.state_events(space, AVATAR).await?;
        Ok(events.into_iter().find(|event| event.state_key.as_deref() == Some("")))
    }

    /// The event with which the account shows itself in `space` with the
    /// picture `uri`, once a sync has brought it.
    async fn own_event_with(&self, space: &RoomId, uri: &MediaUri) -> Result<Option<RoomEvent>> {
        let members = self.member_events(space).await?;
        Ok(members.into_iter().find(|event| {
            let is_own = event.state_key.as_deref() == Some(self.me.as_str());
            is_own && picture_in(event, "avatar_url").as_ref() == Some(uri)
        }))
    }

    /// Gives up `replaced`, pictures of the community that the last owner put
    /// on the server, or the account's last phone, by the list of files that
    /// the server keeps for the community. It is for the owner and the admins.
    async fn give_up_by_list(&self, space: &RoomId, replaced: &BTreeSet<MediaUri>) -> Result<()> {
        let Some(community) = self.lock().followed.get(space).map(|f| f.community.clone()) else {
            return Ok(());
        };
        let mut left = replaced.clone();
        let mut cursor = None;
        while !left.is_empty() {
            let page = match self.server.community_media(&community, cursor.as_deref()).await {
                Ok(page) => page,
                // The account is no admin any more, or there is no community.
                Err(e) if matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => return Ok(()),
                Err(e) => return Err(e),
            };
            for file in page.files {
                // Another app can have shown a file of the group as well.
                if file.used_for != InCommunity::Picture || !left.remove(&file.uri) {
                    continue;
                }
                match self.server.release_media(&file.claim_id).await {
                    Err(e) if !is_gone(&e) => return Err(e),
                    _ => {}
                }
            }
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        Ok(())
    }
}

/// The server does not have the file any more.
fn is_gone(e: &UsirError) -> bool {
    [USIR_MEDIA_CLAIM_EXPIRED, USIR_MEDIA_CLAIM_NOT_FOUND].contains(&&*e.code)
}
