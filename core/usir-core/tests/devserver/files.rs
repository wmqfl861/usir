// SPDX-License-Identifier: AGPL-3.0-only

//! Files that go through both servers: that of the reader gets them from that
//! of the sender. What one server does is in the shared cases.

use futures::{StreamExt as _, TryStreamExt as _, stream};
use usir_community::Role;
use usir_core::files::export;
use usir_media::{Media, NewFile, here};
use usir_types::archive::RecalledBy;
use usir_types::media::{MediaUri, MediaUse};
use usir_types::{Archive as _, ConversationId, ErrorKind, MessageId};

use super::account::Phone;
use super::apps::eventually;
use super::online::App;
use super::*;

/// An account of its own, with its server.
async fn somebody(server: &SynapseHarness) -> (Device, Arc<dyn ServerApi>) {
    let login = server.dev.login().await.unwrap();
    let device = server.device().await;
    let session = device.matrix.login_with_token(&login.login_token, &login.device_id);
    let api = server.with_login(&session.await.unwrap());
    (device, api)
}

async fn upload(device: &Device, uri: &MediaUri, media_type: Option<&str>, file: &[u8]) -> Result<()> {
    let pieces: Vec<_> = file.chunks(65_536).map(|piece| Ok(piece.to_vec())).collect();
    let (size, bytes) = (file.len() as u64, stream::iter(pieces).boxed());
    let media_type = media_type.unwrap_or("application/octet-stream");
    device.matrix.upload_media(uri, media_type, size, bytes).await
}

async fn download(device: &Device, uri: &MediaUri) -> Result<Vec<u8>> {
    let file = device.matrix.download_media(uri).await?;
    let bytes = file.bytes.try_concat().await?;
    assert_eq!(file.size, Some(bytes.len() as u64));
    Ok(bytes)
}

/// A picture that has nothing to see, and as many bytes as pixels: no format
/// makes it smaller.
pub(super) fn noise(width: u32, height: u32) -> Vec<u8> {
    let mut samples = vec![0; (width * height) as usize];
    OsRng.fill_bytes(&mut samples);
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_compression(png::Compression::NoCompression);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&samples).unwrap();
    writer.finish().unwrap();
    file
}

/// The media of a phone that is online.
pub(super) async fn media_of(app: &App) -> Media {
    let media = app.online.with(|modules| async move { Ok(modules.media) });
    media.await.unwrap()
}

/// What somebody sends to a channel gets to a phone on another server, although
/// the app is closed a few times on the way: the small version of an image when
/// somebody looks at it, and the image when they ask.
#[test]
fn an_image_goes_from_phone_to_phone() {
    usir_testkit::block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (mut alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let (his, gets) = (bob.account.state().archive.unwrap(), media_of(&bob).await);
        let dir = tempfile::tempdir().unwrap();
        // Only in the second one files are encrypted.
        for mode in [JoinMode::Open, JoinMode::Approval] {
            let community = alice.create_community(mode).await;
            alice.has_community(&community, Role::Owner).await;
            let room = &alice.general(&community).await;
            match mode {
                JoinMode::Open => bob.join(&community).await,
                _ => {
                    bob.apply(&community).await;
                    alice.approve(&community, &bob.user()).await;
                }
            }
            bob.has_community(&community, Role::Member).await;
            // What is said before that comes only once somebody scrolls back.
            let chat = &ConversationId::of_channel(room);
            let is_in = async || his.conversation(chat).await.unwrap().is_some();
            eventually("Bob does not get into the channel", is_in).await;

            let chosen = dir.path().join("chosen");
            std::fs::write(&chosen, noise(3000, 2000)).unwrap();
            let (original, name) = (true, None);
            let image = NewFile::Image { original, name };
            let taken = media_of(&alice).await.take_in(&chosen, image).await.unwrap();
            let files = |id: &MessageId| [taken.belong_to(chat, id), taken.to_upload()].concat();
            let own = &alice.submits_with(room, taken.content.clone(), files).await;
            for moment in [20, 80, 200] {
                SystemClock.sleep(Duration::from_millis(moment)).await;
                drop(alice);
                alice = App::open(&alices).await;
            }
            let sent = alice.has_sent(room, own).await;
            // The server hears that it is to keep both files.
            let server = &alice.account.state().login.unwrap().server;
            let are_kept = async || {
                let files = server.community_media(&community, None).await.unwrap().files;
                let with_it = files.iter().filter(|file| file.event_id.as_ref() == Some(&sent));
                with_it.count() == 2 && files.len() == 2
            };
            eventually("the server does not keep the files", are_kept).await;

            let message = &MessageId::of_event(&sent);
            let is_there = async || his.message(chat, message).await.unwrap().is_some();
            eventually("the message does not come", is_there).await;
            let said = his.message(chat, message).await.unwrap().unwrap().content;
            assert_eq!(said.get("file").is_some(), mode != JoinMode::Open);
            assert_eq!(said.get("url").is_some(), mode == JoinMode::Open);
            let (hers, sends) = (alice.account.state().archive.unwrap(), media_of(&alice).await);
            let small = gets.small(chat, message).await.unwrap();
            assert!(small == sends.small(chat, own).await.unwrap());
            assert_eq!(here::file(&*his, chat, message).await.unwrap(), None);
            gets.fetch(chat, message).await.unwrap();
            let is_here = async || here::file(&*his, chat, message).await.unwrap().is_some();
            eventually("the image does not come", is_here).await;
            let [there, here] =
                [("there", &hers, own), ("here", &his, message)].map(async |(name, archive, message)| {
                    let file = here::file(&**archive, chat, message).await.unwrap().unwrap();
                    let path = dir.path().join(format!("{name}-{room}"));
                    export(&**archive, &file, path.clone()).await.unwrap();
                    std::fs::read(path).unwrap()
                });
            let (there, here) = tokio::join!(there, here);
            assert!(there == here && here.len() > 6_000_000);
        }
    });
}

#[test]
fn a_file_comes_from_another_server() {
    usir_testkit::block_on(async {
        let there = SynapseHarness::with(DevServer::second_from_env()).await;
        let here = SynapseHarness::new().await;
        let (sender, api) = somebody(&there).await;
        let (reader, _) = somebody(&here).await;

        let mut file = vec![0; 3_000_000];
        OsRng.fill_bytes(&mut file);
        let uri = sender.matrix.reserve_media().await.unwrap();
        assert_eq!(uri.server_name(), there.address.name);
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            used_for: MediaUse::DirectChat,
            size: file.len() as u64,
            media_type: None,
        };
        api.declare_media(&declaration).await.unwrap();
        upload(&sender, &uri, None, &file).await.unwrap();
        assert!(download(&reader, &uri).await.unwrap() == file, "it is another file");

        // This one goes before anybody here has asked for it.
        let uri = sender.matrix.reserve_media().await.unwrap();
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            ..declaration
        };
        let claim = api.declare_media(&declaration).await.unwrap();
        upload(&sender, &uri, None, &file).await.unwrap();
        api.release_media(&claim.id).await.unwrap();
        let gone = download(&reader, &uri).await.unwrap_err();
        assert_eq!(gone.kind, ErrorKind::NotFound, "{gone:?}");
        let nowhere = MediaUri::parse("mxc://nowhere.usir.test/file").unwrap();
        let unreachable = download(&reader, &nowhere).await.unwrap_err();
        assert_eq!(unreachable.kind, ErrorKind::Unavailable, "{unreachable:?}");
    });
}

/// The owner deletes a group file that somebody on another server has uploaded.
/// It goes from the phones and from that server, where it takes no space any
/// more.
#[test]
fn what_the_owner_deletes_is_gone_from_the_server_that_had_it() {
    usir_testkit::block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = &alice.create_community(JoinMode::Approval).await;
        alice.has_community(community, Role::Owner).await;
        let room = &alice.channel(community, "files").await;
        bob.apply(community).await;
        alice.approve(community, &bob.user()).await;
        bob.has_community(community, Role::Member).await;

        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("chosen");
        std::fs::write(&chosen, vec![7; 300_000]).unwrap();
        let file = NewFile::Other {
            name: "photos.zip".to_owned(),
        };
        let taken = media_of(&bob).await.take_in(&chosen, file).await.unwrap();
        let chat = &ConversationId::of_channel(room);
        let files = |id: &MessageId| [taken.belong_to(chat, id), taken.to_upload()].concat();
        let own = &bob.submits_with(room, taken.content.clone(), files).await;
        let message = &MessageId::of_event(&bob.has_sent(room, own).await);
        let server = &bob.account.state().login.unwrap().server;
        let takes = async |bytes: u64| {
            let usage = server.media_usage(Some(community)).await.unwrap();
            let used = [usage.account.used, usage.community.unwrap().used];
            used == [bytes; 2]
        };
        eventually("the file does not count", async || takes(300_000).await).await;

        let [hers, his] = [&alice, &bob].map(|app| app.account.state().archive.unwrap());
        let is_there = async || hers.message(chat, message).await.unwrap().is_some();
        eventually("the message does not come", is_there).await;
        media_of(&alice).await.fetch(chat, message).await.unwrap();
        let is_here = async || here::file(&*hers, chat, message).await.unwrap().is_some();
        eventually("the file does not come", is_here).await;
        let said = hers.message(chat, message).await.unwrap().unwrap().content;
        let uri = MediaUri::parse(said["file"]["url"].as_str().unwrap()).unwrap();

        alice.deletes(room, message).await;
        for (whose, archive, message) in [("hers", &hers, message), ("his", &his, own)] {
            let is_gone = async || {
                let now = archive.message(chat, message).await.unwrap().unwrap();
                let file = here::file(&**archive, chat, message).await.unwrap();
                now.recalled_by() == Some(RecalledBy::Admin) && file.is_none()
            };
            eventually(&format!("the phone has it still, {whose}"), is_gone).await;
        }
        eventually("the file still counts", async || takes(0).await).await;
        let refused = bob.matrix().download_media(&uri).await.map(|_| ()).unwrap_err();
        assert_eq!(refused.kind, ErrorKind::NotFound);
    });
}
