// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures that an account uploads for a community: the community's, and
//! its own there. The server keeps one from when it hears which event shows
//! it until somebody gives it up, and without that for a day.

use usir_testkit::server_api::file_of;
use usir_types::MediaUri;
use usir_types::error_codes::{USIR_MEDIA_CLAIM_EXPIRED, USIR_MEDIA_CLAIM_NOT_FOUND};
use usir_types::media::InCommunity;
use usir_types::server_api::CommunityFile;

use super::manage::applied;
use super::members::{all_members, unanswered};
use super::*;
use crate::events::Picture;

/// How long the server waits to hear which event shows a picture.
const VALID_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// The pictures on the servers of the accounts.
#[derive(Default)]
pub(super) struct Uploads {
    /// Those that are there, by their claims.
    there: std::sync::Mutex<BTreeMap<String, Upload>>,
    /// Claims that somebody gave up, in order.
    given_up: std::sync::Mutex<Vec<String>>,
    /// What comes of the calls about them, also for the list.
    replies: Replies,
    /// How many there were.
    asked: AtomicU32,
    /// The server does not answer to a confirmation while set.
    is_slow: AtomicBool,
}

struct Upload {
    space: RoomId,
    file: CommunityFile,
}

impl Uploads {
    pub(super) async fn confirm(
        &self,
        modules: &Modules,
        claim_id: &str,
        shown_by: Option<(&RoomId, &EventId)>,
    ) -> usir_types::Result<()> {
        let reply = self.next_reply()?;
        while self.is_slow.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        let (space, uri, used_for) = {
            let now = modules.clock.now();
            let mut there = self.there.lock().unwrap();
            let upload = there.get(claim_id).ok_or_else(|| gone(USIR_MEDIA_CLAIM_NOT_FOUND))?;
            assert_eq!(upload.file.user_id, modules.id, "somebody else's claim");
            if upload.file.event_id.is_none() && upload.file.uploaded.saturating_add(VALID_FOR) <= now {
                there.remove(claim_id);
                return Err(gone(USIR_MEDIA_CLAIM_EXPIRED));
            }
            let file = &upload.file;
            (upload.space.clone(), file.uri.clone(), file.used_for.clone())
        };
        let (room, id) = shown_by.expect("a picture in a community has an event");
        let event = modules.service.event(room, id).await.expect("the event is there");
        let shows = match used_for {
            InCommunity::Picture => {
                (&*event.event_type, event.state_key.as_deref()) == ("m.room.avatar", Some(""))
                    && event.content["url"] == json!(uri)
            }
            InCommunity::MemberPicture => {
                event.event_type == "m.room.member"
                    && event.content["membership"] == "join"
                    && event.content["avatar_url"] == json!(uri)
            }
            InCommunity::Channel(_) => false,
        };
        // As the server checks it.
        assert!(shows && event.sender == modules.id && *room == space, "{event:?}");
        {
            let mut there = self.there.lock().unwrap();
            there.get_mut(claim_id).expect("still there").file.event_id = Some(id.clone());
        }
        // The app may end before it hears of it.
        tokio::task::yield_now().await;
        reply
    }

    pub(super) fn release(&self, claim_id: &str) -> usir_types::Result<()> {
        let reply = self.next_reply()?;
        let gave_up = self.there.lock().unwrap().remove(claim_id);
        gave_up.ok_or_else(|| gone(USIR_MEDIA_CLAIM_NOT_FOUND))?;
        self.given_up.lock().unwrap().push(claim_id.to_owned());
        reply
    }

    /// `page` without what somebody gave up.
    pub(super) fn list(&self, mut page: CommunityMedia) -> usir_types::Result<CommunityMedia> {
        let reply = self.next_reply()?;
        let given_up = self.given_up.lock().unwrap();
        page.files.retain(|file| !given_up.contains(&file.claim_id));
        reply.map(|()| page)
    }

    fn next_reply(&self) -> usir_types::Result<usir_types::Result<()>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.replies.next()
    }
}

fn gone(code: &str) -> UsirError {
    UsirError::new(usir_types::ErrorKind::NotFound, code, "no such claim")
}

impl Community {
    /// `member` has uploaded a picture for the community, or for itself there.
    pub(super) fn upload(&self, member: &Member, used_for: InCommunity) -> Picture {
        let mut there = self.script.uploads.there.lock().unwrap();
        let number = 1 + there.len() + self.script.uploads.given_up.lock().unwrap().len();
        let uri = format!("mxc://{}/picture{number}", member.id.server_name().unwrap());
        let mut file = file_of(&member.id, &format!("mc_{number}"), "files", 60_000, self.clock.now());
        (file.uri, file.used_for, file.event_id) = (MediaUri::parse(&uri).unwrap(), used_for, None);
        let picture = Picture {
            uri: file.uri.clone(),
            claim_id: file.claim_id.clone(),
        };
        self.modules.add_file(&self.space, file.clone());
        let space = self.space.clone();
        there.insert(picture.claim_id.clone(), Upload { space, file });
        picture
    }

    /// The community has the picture `picture`, whoever put it there.
    async fn show(&self, picture: &Picture) {
        let event = StateEvent::new("m.room.avatar", json!({ "url": picture.uri }));
        self.service.send_state(&self.space, event).await.unwrap();
    }

    /// The claims that the server has, and whether it knows an event of each.
    fn uploads(&self) -> Vec<(String, bool)> {
        let there = self.script.uploads.there.lock().unwrap();
        let known = there
            .iter()
            .map(|(id, upload)| (id.clone(), upload.file.event_id.is_some()));
        known.collect()
    }

    /// This comes of the next calls about pictures.
    fn reply_about_media(&self, replies: impl IntoIterator<Item = Reply>) {
        self.script.uploads.replies.say(replies);
    }

    /// How often the server was asked about pictures since the last call.
    fn asked_about_media(&self) -> u32 {
        self.script.uploads.asked.swap(0, Ordering::SeqCst)
    }

    /// The pictures with which the space and the [`CHANNELS`] show `user`.
    async fn pictures_of(&self, user: &UserId) -> Vec<Option<String>> {
        let mut pictures = Vec::new();
        for room in std::iter::once(&self.space).chain(CHANNELS.iter().map(|(key, ..)| self.room(key))) {
            let shown = self.service.state(room, "m.room.member", user.as_str()).await.unwrap();
            let picture = shown.unwrap()["avatar_url"].as_str().map(ToOwned::to_owned);
            pictures.push(picture);
        }
        pictures
    }
}

impl Member {
    async fn set_avatar(&self, c: &Community, picture: Option<&Picture>) -> usir_types::Result<()> {
        let updates = self.engine.set_avatar(&c.space, picture).await?;
        assert_eq!(updates, [Update::Changed(c.space.clone())]);
        Ok(())
    }

    /// The account data in which it keeps how it wants to show.
    async fn kept(&self, c: &Community) -> Value {
        let kept = self.client.room_account_data(&c.space, events::PROFILE).await;
        kept.unwrap().unwrap_or_default()
    }

    /// Lets the engine do what it wants to do soon, until there is nothing.
    pub(super) async fn does_the_rest(&self, c: &Community) {
        for _ in 0..10 {
            self.settle().await;
            let soon = c.clock.now().saturating_add(Duration::from_secs(10));
            if self.engine.next_deadline().is_none_or(|at| at > soon) {
                return;
            }
            self.at_the_deadline(c).await;
        }
        panic!("the engine never rests");
    }

    /// The same with what it puts off for longer.
    async fn does_it_all(&self, c: &Community) {
        for _ in 0..10 {
            self.settle().await;
            if self.engine.next_deadline().is_none() {
                return;
            }
            self.at_the_deadline(c).await;
        }
        panic!("the engine never rests");
    }
}

fn everywhere(picture: Option<&Picture>) -> Vec<Option<String>> {
    vec![picture.map(|picture| picture.uri.as_str().to_owned()); 5]
}

/// How the account data names `picture`.
fn in_the_profile(picture: &Picture) -> Value {
    json!({ "avatar_url": picture.uri.as_str(), "avatar_claim_id": picture.claim_id })
}

fn known(picture: &Picture) -> (String, bool) {
    (picture.claim_id.clone(), true)
}

fn unknown(picture: &Picture) -> (String, bool) {
    (picture.claim_id.clone(), false)
}

/// R04-18: the account has another picture in one community, for all others
/// in the space and in every channel. Its nickname there stays, and the
/// server hears which event shows the picture.
#[tokio::test]
async fn a_member_shows_a_picture_of_its_own() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    alice.set_nickname(&c, Some("书虫")).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!((alice.view(&c).own_avatar, c.asked_about_media()), (None, 0));

    let picture = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&picture)).await.unwrap();
    // The space shows it at once, and with it the member list.
    let uri = picture.uri.as_str().to_owned();
    assert_eq!(alice.view(&c).own_avatar.as_ref(), Some(&uri));
    assert_eq!(c.pictures_of(&alice.id).await[..2], [Some(uri.clone()), None]);
    alice.does_the_rest(&c).await;
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&picture)));
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&picture)], 1));
    let kept = json!({ "v": 1, "displayname": "书虫", "avatar_url": uri, "avatar_claim_id": "mc_1" });
    assert_eq!(alice.kept(&c).await, kept);
    let owner = c.owner_app().await;
    let listed = owner.engine.members(&c.space).unwrap();
    let shown = listed.iter().find(|m| m.user_id.as_ref() == Some(&alice.id)).unwrap();
    assert_eq!(
        (shown.display_name.as_deref(), shown.avatar.as_ref()),
        (Some("书虫"), Some(&uri))
    );

    // Another nickname is no reason to say it again.
    alice.set_nickname(&c, Some("书生")).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&picture)], 0));

    // Nothing is left to do, also after a restart.
    let restarted = alice.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    restarted.does_the_rest(&c).await;
    assert_eq!(restarted.view(&c).own_avatar, Some(uri));
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&picture)], 0));
}

/// The server writes a new picture of the account into every room, and its
/// name along with it. What the account shows only here is back soon; what
/// it shows everywhere stays new.
#[tokio::test]
async fn a_new_picture_of_the_account_covers_nothing_for_long() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    alice.set_nickname(&c, Some("书虫")).await.unwrap();
    alice.does_the_rest(&c).await;
    let takes = async |picture: &str| {
        c.server.set_global_avatar(&alice.id, Some(picture)).unwrap();
        alice.settle().await;
        let shown = vec![Some(picture.to_owned()); 5];
        assert_eq!(c.pictures_of(&alice.id).await, shown);
        assert_ne!(c.names_of(&alice.id).await, [const { "书虫" }; 5]);
        alice.does_the_rest(&c).await;
        assert_eq!(c.names_of(&alice.id).await, [const { "书虫" }; 5]);
        shown
    };
    let shown = takes("mxc://usir.test/moon").await;
    assert_eq!(c.pictures_of(&alice.id).await, shown);

    let own = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&own)).await.unwrap();
    alice.does_the_rest(&c).await;
    let shown = takes("mxc://usir.test/worm").await;
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&own)));
    assert_eq!(c.uploads(), [known(&own)]);
    alice.set_avatar(&c, None).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!(c.pictures_of(&alice.id).await, shown);
    assert_eq!(c.uploads(), []);
}

/// What another picture takes the place of goes from the server, but not
/// before every room shows the other one; so does one that is taken away.
#[tokio::test]
async fn a_picture_that_shows_no_more_goes() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    let first = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&first)).await.unwrap();
    alice.does_the_rest(&c).await;

    let second = c.upload(&alice, InCommunity::MemberPicture);
    // Two rooms show it, and the network is gone.
    knobs.names_until_offline.store(2, Ordering::SeqCst);
    alice.set_avatar(&c, Some(&second)).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [known(&first), unknown(&second)]);
    knobs.names_until_offline.store(u32::MAX, Ordering::SeqCst);
    alice.at_the_deadline(&c).await;
    alice.does_the_rest(&c).await;
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&second)));
    assert_eq!(c.uploads(), [known(&second)]);

    alice.set_avatar(&c, None).await.unwrap();
    assert_eq!(alice.view(&c).own_avatar, None);
    alice.does_the_rest(&c).await;
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(None));
    assert_eq!(
        alice.kept(&c).await,
        json!({ "v": 1, "former": [in_the_profile(&second), in_the_profile(&first)] })
    );
    assert_eq!(c.uploads(), []);
    c.asked_about_media();
    let restarted = alice.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    restarted.does_the_rest(&c).await;
    assert_eq!(c.asked_about_media(), 0);
}

/// The account data says by which claim the server keeps the picture, so
/// that the next phone can give it up. The last one leaves it alone then.
#[tokio::test]
async fn the_next_phone_sees_to_the_picture() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    let first = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&first)).await.unwrap();
    // It stopped before it told the server.
    let (phone, _) = c.other_phone(&alice).await;
    assert_eq!(c.uploads(), [unknown(&first)]);
    phone.does_the_rest(&c).await;
    assert_eq!(phone.view(&c).own_avatar.as_deref(), Some(first.uri.as_str()));
    assert_eq!(c.uploads(), [known(&first)]);
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&first)));

    let second = c.upload(&phone, InCommunity::MemberPicture);
    phone.set_avatar(&c, Some(&second)).await.unwrap();
    phone.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [known(&second)]);
    alice.does_the_rest(&c).await;
    assert_eq!(alice.view(&c).own_avatar.as_deref(), Some(second.uri.as_str()));
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&second)));
    assert_eq!(c.uploads(), [known(&second)]);

    // A phone that never told the server about the picture gives it up too.
    let (phone, _) = c.other_phone(&alice).await;
    let third = c.upload(&phone, InCommunity::MemberPicture);
    phone.set_avatar(&c, Some(&third)).await.unwrap();
    phone.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [known(&third)]);
}

/// Nor does a picture stay that was taken away when the next phone had not
/// heard of it yet, by that one or by the last one, which did not get to the
/// rest.
#[tokio::test]
async fn the_next_phone_gives_up_a_picture_it_never_knew() {
    for by_the_last in [true, false] {
        let c = Community::new("open").await;
        let (alice, knobs) = c.named_member("alice").await;
        let backup = alice.backup().await;
        let first = c.upload(&alice, InCommunity::MemberPicture);
        alice.set_avatar(&c, Some(&first)).await.unwrap();
        alice.does_the_rest(&c).await;
        assert_eq!(c.uploads(), [known(&first)]);
        if by_the_last {
            // Two rooms show the next one.
            let second = c.upload(&alice, InCommunity::MemberPicture);
            knobs.names_until_offline.store(2, Ordering::SeqCst);
            alice.set_avatar(&c, Some(&second)).await.unwrap();
            alice.does_the_rest(&c).await;
            assert_eq!(c.uploads(), [known(&first), unknown(&second)]);
            alice.set_avatar(&c, None).await.unwrap();
        }
        let phone = alice.new_phone(&c, backup).await;
        if !by_the_last {
            phone.set_avatar(&c, None).await.unwrap();
        }
        phone.does_the_rest(&c).await;
        assert_eq!(phone.view(&c).own_avatar, None);
        assert_eq!(c.pictures_of(&alice.id).await, everywhere(None), "{by_the_last}");
        assert_eq!(c.uploads(), [], "{by_the_last}");
    }
}

/// In a large community the device may have to wait for the members, and with
/// them for the event that shows the picture.
#[tokio::test]
async fn the_event_comes_with_the_members() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    unanswered(&knobs, true);
    let picture = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&picture)).await.unwrap();
    with_time(&c.clock, alice.settle()).await;
    while alice.engine.next_deadline().is_some() {
        with_time(&c.clock, alice.engine.tick()).await.unwrap();
    }
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&picture)));
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![unknown(&picture)], 0));

    unanswered(&knobs, false);
    alice.engine.handle(&all_members(&c)).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&picture)], 1));
    alice.engine.handle(&all_members(&c)).await.unwrap();
    assert_eq!(alice.engine.next_deadline(), None);
}

/// Anybody can show themselves with the address of the picture.
#[tokio::test]
async fn an_event_of_another_member_does_not_count() {
    let c = Community::new("open").await;
    let ((aaron, _), (alice, _)) = (c.named_member("aaron").await, c.named_member("alice").await);
    let picture = c.upload(&alice, InCommunity::MemberPicture);
    let as_her = RoomProfile {
        displayname: None,
        avatar_url: Some(picture.uri.as_str().to_owned()),
    };
    aaron.client.set_own_room_profile(&c.space, &as_her).await.unwrap();
    alice.settle().await;
    alice.set_avatar(&c, Some(&picture)).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&picture)], 1));
}

/// The account data stay when the account leaves, and so does the picture:
/// it is back with the account.
#[tokio::test]
async fn the_picture_is_there_when_the_account_comes_back() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    let picture = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&picture)).await.unwrap();
    alice.does_the_rest(&c).await;
    alice.engine.leave(&c.space).await.unwrap();
    alice.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [known(&picture)]);

    let restarted = alice.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    restarted.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    restarted.does_the_rest(&c).await;
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&picture)));
    assert_eq!(restarted.view(&c).own_avatar.as_deref(), Some(picture.uri.as_str()));
    restarted.set_avatar(&c, None).await.unwrap();
    restarted.does_the_rest(&c).await;
    assert_eq!(c.uploads(), []);
}

/// A sync that began before the last change brings what the account wanted
/// before it. That is no reason to delete the picture that shows now.
#[tokio::test]
async fn an_old_answer_takes_no_picture_away() {
    let c = Community::new("open").await;
    let (alice, _) = c.named_member("alice").await;
    let first = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&first)).await.unwrap();
    let before = SyncItem::RoomAccountData {
        room_id: c.space.clone(),
        event_type: events::PROFILE.to_owned(),
        content: alice.kept(&c).await,
    };
    alice.does_the_rest(&c).await;
    let second = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&second)).await.unwrap();
    alice.engine.handle(&before).await.unwrap();
    assert_eq!(alice.view(&c).own_avatar.as_deref(), Some(first.uri.as_str()));
    // The space shows the second one, and with that nothing is to correct.
    let looked = alice.engine.settle_pictures(&c.space).await;
    looked.unwrap();
    assert!(c.uploads().contains(&unknown(&second)));
    alice.does_the_rest(&c).await;
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&second)));
    assert_eq!(c.uploads(), [known(&second)]);
}

/// Whatever the server does not answer is asked again, also after a restart.
#[tokio::test]
async fn a_bad_network_leaves_no_picture_behind() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    let first = c.upload(&alice, InCommunity::MemberPicture);
    knobs.account_data_offline.store(true, Ordering::SeqCst);
    let error = alice.set_avatar(&c, Some(&first)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    alice.does_the_rest(&c).await;
    assert_eq!((alice.view(&c).own_avatar, c.asked_about_media()), (None, 0));
    knobs.account_data_offline.store(false, Ordering::SeqCst);

    // From the second picture on, the first call is about the one before.
    for (replies, calls, is_known) in [
        (vec![Reply::Fails(no_network())], 1, false),
        (vec![Reply::Lost, Reply::Lost], 2, true),
        (vec![Reply::Fails(no_network())], 2, true),
    ] {
        let picture = c.upload(&alice, InCommunity::MemberPicture);
        c.reply_about_media(replies);
        alice.set_avatar(&c, Some(&picture)).await.unwrap();
        alice.does_the_rest(&c).await;
        assert_eq!(c.asked_about_media(), calls);
        assert_eq!(c.uploads().contains(&known(&picture)), is_known);
        assert!(alice.engine.next_deadline().is_some());
        let restarted = alice.restart_flaky(&c, &knobs).await;
        restarted.engine.begin().await.unwrap();
        for phone in [&restarted, &alice] {
            phone.does_it_all(&c).await;
        }
        assert_eq!(c.uploads(), [unknown(&first), known(&picture)]);
        c.asked_about_media();
    }
}

/// When nobody told the server for a day which event shows a picture, it is
/// gone. The account then shows as in its global profile, and not with an
/// address with nothing behind it.
#[tokio::test]
async fn a_picture_that_the_server_dropped_is_taken_away() {
    let c = Community::new("open").await;
    let (alice, knobs) = c.named_member("alice").await;
    alice.set_nickname(&c, Some("书虫")).await.unwrap();
    let picture = c.upload(&alice, InCommunity::MemberPicture);
    alice.set_avatar(&c, Some(&picture)).await.unwrap();
    c.clock.advance(VALID_FOR);

    let restarted = alice.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    restarted.settle().await;
    assert!(restarted.view(&c).own_avatar.is_some());
    let at = restarted.engine.next_deadline().unwrap();
    c.clock.advance(at.saturating_duration_since(c.clock.now()));
    let told = restarted.engine.tick().await.unwrap();
    assert!(changed(&told, &c.space));
    assert_eq!(restarted.view(&c).own_avatar, None);
    restarted.does_the_rest(&c).await;
    let view = restarted.view(&c);
    assert_eq!((view.own_avatar, view.nickname.as_deref()), (None, Some("书虫")));
    let kept = json!({ "v": 1, "displayname": "书虫", "former": [in_the_profile(&picture)] });
    assert_eq!(restarted.kept(&c).await, kept);
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(None));
    assert_eq!(c.uploads(), []);

    // Another phone has another one by then, although no room shows it yet.
    let second = c.upload(&restarted, InCommunity::MemberPicture);
    c.reply_about_media([Reply::Fails(no_network())]);
    restarted.set_avatar(&c, Some(&second)).await.unwrap();
    restarted.does_the_rest(&c).await;
    c.clock.advance(VALID_FOR);
    let third = c.upload(&restarted, InCommunity::MemberPicture);
    let (phone, offline) = c.other_phone(&alice).await;
    offline.names_until_offline.store(0, Ordering::SeqCst);
    phone.set_avatar(&c, Some(&third)).await.unwrap();
    restarted.engine.tick().await.unwrap();
    assert_eq!(phone.kept(&c).await["avatar_claim_id"], json!(third.claim_id));
    offline.names_until_offline.store(u32::MAX, Ordering::SeqCst);
    restarted.does_the_rest(&c).await;
    phone.does_the_rest(&c).await;
    assert_eq!(restarted.view(&c).own_avatar.as_deref(), Some(third.uri.as_str()));
    assert_eq!(c.pictures_of(&alice.id).await, everywhere(Some(&third)));
    assert_eq!(c.uploads(), [known(&third)]);
}

/// The community's goes as well, as soon as the phone can say so.
#[tokio::test]
async fn the_server_dropped_the_picture_of_the_community() {
    let c = Community::new("open").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let picture = c.upload(&owner, InCommunity::Picture);
    c.clock.advance(VALID_FOR);
    applied(&c, &owner, Change::Avatar(Some(picture.clone()))).await;
    // Nobody can see it any more, but the network is gone again.
    knobs.states_sent.say([Reply::Fails(no_network())]);
    owner.does_the_rest(&c).await;
    assert_eq!((c.uploads(), c.asked_about_media()), (Vec::new(), 1));
    assert_eq!(owner.view(&c).avatar.as_deref(), Some(picture.uri.as_str()));
    owner.does_it_all(&c).await;
    assert_eq!((owner.view(&c).avatar, c.asked_about_media()), (None, 1));

    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    restarted.does_the_rest(&c).await;
    assert_eq!((restarted.view(&c).avatar, c.asked_about_media()), (None, 0));
}

/// Another picture that comes before the server answers stays.
#[tokio::test]
async fn a_dropped_picture_takes_no_other_one_along() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let [first, second] = [(); 2].map(|()| c.upload(&owner, InCommunity::Picture));
    c.clock.advance(VALID_FOR);
    applied(&c, &owner, Change::Avatar(Some(first))).await;
    owner.settle().await;
    c.script.uploads.is_slow.store(true, Ordering::SeqCst);
    let another_app = async {
        while c.asked_about_media() == 0 {
            tokio::task::yield_now().await;
        }
        c.show(&second).await;
        let items = owner.client.sync_once(Duration::ZERO).await.unwrap();
        c.script.uploads.is_slow.store(false, Ordering::SeqCst);
        for item in &items {
            owner.engine.handle(item).await.unwrap();
        }
    };
    futures::join!(owner.at_the_deadline(&c), another_app);
    let there = c.owner.room_state(&c.space).await.unwrap();
    let there = there.iter().find(|event| event.event_type == "m.room.avatar");
    assert_eq!(there.unwrap().content, json!({ "url": second.uri }));
}

/// The same for the picture of the community, which the owner changes.
#[tokio::test]
async fn the_community_has_a_picture() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let (alice, _) = c.named_member("alice").await;
    alice.does_the_rest(&c).await;
    let first = c.upload(&owner, InCommunity::Picture);
    applied(&c, &owner, Change::Avatar(Some(first.clone()))).await;
    assert_eq!(owner.view(&c).avatar.as_deref(), Some(first.uri.as_str()));
    // The phones of the others have nothing to do for it.
    alice.settle().await;
    assert_eq!(alice.view(&c).avatar.as_deref(), Some(first.uri.as_str()));
    assert_eq!(alice.engine.next_deadline(), None);
    owner.does_the_rest(&c).await;
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&first)], 1));

    let second = c.upload(&owner, InCommunity::Picture);
    applied(&c, &owner, Change::Avatar(Some(second.clone()))).await;
    owner.does_the_rest(&c).await;
    // The device knew the claim of the first one.
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&second)], 2));

    // Nothing else in the space has to do with it.
    c.owner.send_state(&c.space, topic("每周一本")).await.unwrap();
    owner.settle().await;
    assert_eq!(owner.engine.next_deadline(), None);

    applied(&c, &owner, Change::Avatar(None)).await;
    owner.does_the_rest(&c).await;
    assert_eq!((c.uploads(), c.asked_about_media()), (Vec::new(), 1));
    assert_eq!(owner.view(&c).avatar, None);

    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    restarted.does_the_rest(&c).await;
    assert_eq!(c.asked_about_media(), 0);
}

/// The answer to the change is lost, or the app ends right after it. The
/// device noted both pictures before: it tells the server of the one that
/// shows now when it sees it, and gives up the other one then, also when
/// somebody else had put it there.
#[tokio::test]
async fn a_change_that_nobody_heard_of_is_seen_to() {
    for is_own in [true, false] {
        let c = Community::new("open").await;
        let (owner, knobs) = c.owner_app_flaky().await;
        let first = if is_own {
            let first = c.upload(&owner, InCommunity::Picture);
            applied(&c, &owner, Change::Avatar(Some(first.clone()))).await;
            owner.does_the_rest(&c).await;
            first
        } else {
            let first = c.upload(&c.joined("erin").await, InCommunity::Picture);
            c.show(&first).await;
            owner.settle().await;
            first
        };
        assert_eq!(c.uploads(), [(first.claim_id.clone(), is_own)]);

        let second = c.upload(&owner, InCommunity::Picture);
        knobs.states_sent.say([Reply::Lost]);
        knobs.hold(&c, &["m.room.avatar"]).await;
        let error = owner
            .engine
            .change(&c.space, Change::Avatar(Some(second.clone())))
            .await;
        assert_eq!(error.unwrap_err().kind, ErrorKind::Network);
        // As before the next sync: the device still has the first one.
        let restarted = owner.restart_flaky(&c, &knobs).await;
        restarted.engine.begin().await.unwrap();
        restarted.at_the_deadline(&c).await;
        assert_eq!(c.uploads(), [(first.claim_id.clone(), is_own), unknown(&second)]);
        // And as if it had none at all.
        knobs.unsynced.lock().unwrap().insert("m.room.avatar");
        restarted.engine.settle_pictures(&c.space).await.unwrap();
        assert_eq!(c.uploads(), [(first.claim_id, is_own), unknown(&second)]);

        knobs.unsynced.lock().unwrap().clear();
        knobs.release();
        restarted.settle().await;
        restarted.does_the_rest(&c).await;
        assert_eq!(restarted.view(&c).avatar.as_deref(), Some(second.uri.as_str()));
        assert_eq!(c.uploads(), [known(&second)]);
        assert_eq!(restarted.engine.next_deadline(), None);
    }
}

/// The server knows which event shows a picture, but the device never heard
/// so. When another one takes its place, it still has to go.
#[tokio::test]
async fn what_the_server_knows_without_the_device_goes_too() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let first = c.upload(&owner, InCommunity::Picture);
    applied(&c, &owner, Change::Avatar(Some(first.clone()))).await;
    // The app ends while it waits for the answer.
    let mut tick = Box::pin(owner.engine.tick());
    while c.asked_about_media() == 0 {
        assert!(futures::poll!(tick.as_mut()).is_pending());
        tokio::task::yield_now().await;
    }
    drop(tick);
    assert_eq!(c.uploads(), [known(&first)]);

    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    let second = c.upload(&restarted, InCommunity::Picture);
    applied(&c, &restarted, Change::Avatar(Some(second.clone()))).await;
    restarted.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [known(&second)]);
}

/// The server takes only an event of whoever uploaded the picture.
#[tokio::test]
async fn an_event_of_somebody_else_does_not_count() {
    let c = Community::new("open").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let picture = c.upload(&owner, InCommunity::Picture);
    knobs.states_sent.say([Reply::Fails(no_network())]);
    let change = Change::Avatar(Some(picture.clone()));
    owner.engine.change(&c.space, change.clone()).await.unwrap_err();
    c.show(&picture).await;
    owner.does_the_rest(&c).await;
    assert_eq!(owner.view(&c).avatar.as_deref(), Some(picture.uri.as_str()));
    assert_eq!((c.uploads(), c.asked_about_media()), (vec![unknown(&picture)], 0));
}

/// A change that did not come about needs nothing: the server drops the
/// picture, and the device forgets it.
#[tokio::test]
async fn a_picture_that_never_showed_is_left_to_the_server() {
    let c = Community::new("open").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let picture = c.upload(&owner, InCommunity::Picture);
    knobs.states_sent.say([Reply::Fails(no_network())]);
    let failed = owner
        .engine
        .change(&c.space, Change::Avatar(Some(picture.clone())))
        .await;
    assert_eq!(failed.unwrap_err().kind, ErrorKind::Network);
    let noted = |member: &Member| !member.engine.pictures_in(&c.space).is_empty();
    assert!(noted(&owner));

    // The community shows another one, or it would be unknown what it shows.
    let owners = c.upload(&owner, InCommunity::Picture);
    applied(&c, &owner, Change::Avatar(Some(owners.clone()))).await;
    owner.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [unknown(&picture), known(&owners)]);
    applied(&c, &owner, Change::Avatar(None)).await;
    owner.does_the_rest(&c).await;
    assert_eq!(c.uploads(), [unknown(&picture)]);
    assert!(noted(&owner));

    c.clock.advance(VALID_FOR);
    c.asked_about_media();
    let restarted = owner.restart_flaky(&c, &knobs).await;
    restarted.engine.begin().await.unwrap();
    restarted.does_the_rest(&c).await;
    assert!(!noted(&restarted));
    assert_eq!(c.asked_about_media(), 0);

    // Somebody who may not change it does not get so far.
    let bob = c.joined("bob").await;
    let bobs = c.upload(&bob, InCommunity::Picture);
    let refused = bob.engine.change(&c.space, Change::Avatar(Some(bobs))).await;
    assert_eq!(refused.unwrap_err().kind, ErrorKind::Forbidden);
    assert!(!noted(&bob));
}

/// Whoever has taken the community over takes the picture of the last owner
/// away. Both phones see to it: the one that uploaded it, and in case that is
/// gone, the one that took it away.
#[tokio::test]
async fn the_next_owner_takes_the_picture_away() {
    let c = Community::new("open").await;
    let (owner, erin) = (c.owner_app().await, c.joined("erin").await);
    // They come first in the list, which has more than one page.
    for number in 0..150 {
        let file = file_of(&owner.id, &format!("a{number:03}"), "files", 10, c.clock.now());
        c.modules.add_file(&c.space, file);
    }

    for (last, next, is_there) in [(&owner, &erin, true), (&erin, &owner, false)] {
        let theirs = c.upload(last, InCommunity::Picture);
        applied(&c, last, Change::Avatar(Some(theirs.clone()))).await;
        last.does_the_rest(&c).await;
        applied(&c, last, Change::TransferTo(next.id.clone())).await;
        next.settle().await;
        next.does_the_rest(&c).await;
        assert!(c.uploads().contains(&known(&theirs)));
        c.asked_about_media();

        let own = c.upload(next, InCommunity::Picture);
        applied(&c, next, Change::Avatar(Some(own.clone()))).await;
        if is_there {
            last.does_the_rest(&c).await;
            assert_eq!((c.uploads(), c.asked_about_media()), (vec![unknown(&own)], 1));
        }
        next.does_the_rest(&c).await;
        assert_eq!(c.uploads(), [known(&own)]);
        // About the new one, and both pages.
        assert_eq!(c.asked_about_media(), 3 + u32::from(!is_there));
        last.does_the_rest(&c).await;
        assert_eq!(c.asked_about_media(), u32::from(!is_there));
        assert_eq!(last.engine.next_deadline(), None);
    }
}

/// The list may not come, or be for the account no more.
#[tokio::test]
async fn the_list_of_files_does_not_come() {
    let c = Community::new("open").await;
    let (owner, erin) = (c.owner_app().await, c.joined("erin").await);
    let refusal = UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, "for the owner and the admins");
    for (then, is_gone) in [
        // The list comes, and the answer about the picture on it is lost.
        (vec![Reply::Done, Reply::Lost], true),
        (vec![Reply::Done, Reply::Fails(no_network())], true),
        (vec![Reply::Fails(refusal)], false),
    ] {
        let theirs = c.upload(&erin, InCommunity::Picture);
        c.show(&theirs).await;
        owner.settle().await;
        c.reply_about_media([Reply::Fails(no_network())]);
        applied(&c, &owner, Change::Avatar(None)).await;
        owner.does_the_rest(&c).await;
        assert_eq!((c.uploads(), c.asked_about_media()), (vec![unknown(&theirs)], 1));
        assert!(!owner.engine.pictures_in(&c.space).is_empty());

        c.reply_about_media(then);
        owner.does_it_all(&c).await;
        assert_eq!(c.uploads().is_empty(), is_gone);
        assert!(owner.engine.pictures_in(&c.space).is_empty());
        c.asked_about_media();
    }
}

/// Another app can give a community the address of a file in one of its
/// channels. That one stays when the community shows something else.
#[tokio::test]
async fn a_file_of_the_group_stays() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let file = file_of(&owner.id, "worm", "files", 10, c.clock.now());
    c.modules.add_file(&c.space, file.clone());
    let (uri, claim_id) = (file.uri, file.claim_id);
    c.show(&Picture { uri, claim_id }).await;
    owner.settle().await;
    applied(&c, &owner, Change::Avatar(None)).await;
    owner.does_the_rest(&c).await;
    // For the list alone.
    assert_eq!((c.asked_about_media(), owner.engine.next_deadline()), (1, None));
}

/// Somebody else gives up a picture while this device reads the list.
#[tokio::test]
async fn a_picture_is_gone_before_its_turn() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let mut file = file_of(&owner.id, "worm", "files", 10, c.clock.now());
    file.used_for = InCommunity::Picture;
    c.modules.add_file(&c.space, file.clone());
    let (uri, claim_id) = (file.uri, file.claim_id);
    c.show(&Picture { uri, claim_id }).await;
    owner.settle().await;
    applied(&c, &owner, Change::Avatar(None)).await;
    owner.does_the_rest(&c).await;
    assert_eq!((c.asked_about_media(), owner.engine.next_deadline()), (2, None));
}

/// The server hears of the event as soon as this device has it.
#[tokio::test]
async fn the_server_hears_of_the_event_after_the_sync() {
    for used_for in [InCommunity::MemberPicture, InCommunity::Picture] {
        let c = Community::new("open").await;
        let (owner, knobs) = c.owner_app_flaky().await;
        c.reconcile_join(&owner.id);
        owner.does_the_rest(&c).await;
        *knobs.unsynced.lock().unwrap() = ["m.room.member", "m.room.avatar"].into();
        let picture = c.upload(&owner, used_for.clone());
        if used_for == InCommunity::MemberPicture {
            owner.set_avatar(&c, Some(&picture)).await.unwrap();
        } else {
            let change = owner.engine.change(&c.space, Change::Avatar(Some(picture.clone())));
            assert_eq!(with_time(&c.clock, change).await.unwrap(), Effect::Unconfirmed);
        }
        while owner.engine.next_deadline().is_some_and(|at| at <= c.clock.now()) {
            owner.engine.tick().await.unwrap();
        }
        assert_eq!((c.uploads(), c.asked_about_media()), (vec![unknown(&picture)], 0));
        assert_eq!(owner.engine.next_deadline(), None);

        knobs.unsynced.lock().unwrap().clear();
        owner.settle().await;
        assert_eq!(owner.engine.next_deadline(), Some(c.clock.now()));
        owner.does_the_rest(&c).await;
        assert_eq!((c.uploads(), c.asked_about_media()), (vec![known(&picture)], 1));
    }
}
