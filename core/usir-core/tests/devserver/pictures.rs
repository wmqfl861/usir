// SPDX-License-Identifier: AGPL-3.0-only

//! The picture of a community, that of a member in it and that of an account,
//! from a file on one phone to the phones on both servers. How long a server
//! keeps the first two is tested where the community engine is.

use std::path::Path;

use futures::StreamExt;
use usir_community::{Change, Effect, Role};
use usir_media::here;
use usir_media::picture::{Kind, Picture};
use usir_types::media::{InCommunity, MediaUri, MediaUse};

use super::account::Phone;
use super::apps::eventually;
use super::files::noise;
use super::online::App;
use super::*;

impl App {
    /// Puts the picture in the file at `path` on the account's server, to show
    /// in `community`.
    async fn uploads(&self, path: &Path, community: &CommunityRef, shown: InCommunity) -> usir_community::Picture {
        let used_for = MediaUse::Community(community.clone(), shown);
        let upload = self
            .online
            .with(|modules| async move { modules.media.upload_avatar(path, &used_for).await });
        let avatar = upload.await.unwrap();
        usir_community::Picture {
            uri: avatar.uri,
            claim_id: avatar.claim_id,
        }
    }

    /// The pictures that this phone shows for `community` and in the list of
    /// its members.
    async fn pictures(&self, community: &CommunityRef) -> Vec<String> {
        let space = &community.space_id;
        let shown = self.online.with(|modules| async move {
            let engine = modules.communities.engine().await;
            let members = engine.members(space).unwrap_or_default().into_iter();
            let of_the_community = engine.view(space).and_then(|view| view.avatar);
            Ok(of_the_community
                .into_iter()
                .chain(members.filter_map(|member| member.avatar)))
        });
        shown.await.unwrap().collect()
    }

    /// The picture at `uri`, as the app gets it. From then on it is on this
    /// phone.
    async fn gets(&self, uri: &MediaUri) -> Vec<u8> {
        let picture = self.online.with(|modules| async move {
            let picture = modules.media.avatar(uri).await?;
            Ok((picture, here::avatar(&*modules.archive, uri).await?))
        });
        let (picture, copy) = picture.await.unwrap();
        assert!(copy.is_some_and(|copy| copy == picture));
        picture
    }
}

#[test]
fn pictures_get_to_the_other_server() {
    usir_testkit::block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = &alice.create_community(JoinMode::Open).await;
        alice.has_community(community, Role::Owner).await;
        bob.join(community).await;
        bob.has_community(community, Role::Member).await;

        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("chosen");
        std::fs::write(&chosen, noise(1200, 900)).unwrap();
        let ours = &alice.uploads(&chosen, community, InCommunity::Picture).await;
        let his = &bob.uploads(&chosen, community, InCommunity::MemberPicture).await;
        let changed = alice.online.with(|modules| async move {
            let engine = modules.communities.engine().await;
            engine
                .change(&community.space_id, Change::Avatar(Some(ours.clone())))
                .await
        });
        assert_eq!(changed.await.unwrap(), Effect::Applied);
        let shown = bob.online.with(|modules| async move {
            let communities = modules.communities;
            let updates = communities
                .engine()
                .await
                .set_avatar(&community.space_id, Some(his))
                .await?;
            communities.tell(updates);
            Ok(())
        });
        shown.await.unwrap();

        let expected = [&ours.uri, &his.uri].map(|uri| uri.as_str().to_owned());
        for app in [&alice, &bob] {
            let shows = async || app.pictures(community).await == expected;
            eventually("a phone does not show the pictures", shows).await;
            for uri in [&ours.uri, &his.uri] {
                let expected = Picture {
                    kind: Kind::Jpeg,
                    width: 512,
                    height: 384,
                };
                assert_eq!(Picture::of(&app.gets(uri).await), Some(expected));
            }
        }
        // Nobody but the phone tells the server that they show.
        let server = &alice.account.state().login.unwrap().server;
        let are_kept = async || {
            let files = server.community_media(community, None).await.unwrap().files;
            let [file] = &files[..] else {
                panic!("{files:?}");
            };
            file.uri == ours.uri && file.event_id.is_some()
        };
        eventually("the server does not keep the picture", are_kept).await;
    });
}

/// Everybody sees the picture of an account wherever they meet it. The server
/// keeps its file until the account shows another one, or none.
#[test]
fn the_picture_of_an_account_gets_to_the_other_server() {
    usir_testkit::block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = &alice.create_community(JoinMode::Open).await;
        alice.has_community(community, Role::Owner).await;
        bob.join(community).await;
        bob.has_community(community, Role::Member).await;

        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("chosen");
        let login = alice.account.state().login.unwrap();
        for (width, height) in [(1200, 900), (900, 900)] {
            std::fs::write(&chosen, noise(width, height)).unwrap();
            alice.online.set_avatar(Some(&chosen)).await.unwrap();
            let own = alice.online.own_profile().next().await.unwrap().unwrap();
            let uri = MediaUri::parse(&own.avatar.unwrap()).unwrap();
            for app in [&alice, &bob] {
                let shows = async || app.pictures(community).await == [uri.as_str()];
                eventually("a phone does not show the picture", shows).await;
                let expected = Picture {
                    kind: Kind::Jpeg,
                    width: 512,
                    height: 512 * height / width,
                };
                assert_eq!(Picture::of(&app.gets(&uri).await), Some(expected));
            }
            let size = alice.gets(&uri).await.len() as u64;
            let keeps_it_alone = async || login.server.media_usage(None).await.unwrap().account.used == size;
            eventually("the server does not keep this one alone", keeps_it_alone).await;
        }
        alice.online.set_avatar(None).await.unwrap();
        let shows_none = async || bob.pictures(community).await.is_empty();
        eventually("the picture stays", shows_none).await;
        let keeps_none = async || login.server.media_usage(None).await.unwrap().account.used == 0;
        eventually("the server keeps the file", keeps_none).await;
    });
}
