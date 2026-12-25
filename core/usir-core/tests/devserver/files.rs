// SPDX-License-Identifier: AGPL-3.0-only

//! Files that go through both servers: that of the reader gets them from that
//! of the sender. What one server does is in the shared cases.

use futures::{StreamExt as _, TryStreamExt as _, stream};
use usir_community::Role;
use usir_core::files::export;
use usir_media::{Media, NewFile, here};
use usir_types::archive::{MessageRecord, Mutation};
use usir_types::clock::timeout;
use usir_types::media::{InCommunity, MediaUri, MediaUse};
use usir_types::{Archive as _, ConversationId, ErrorKind, MessageId, Timestamp};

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
fn noise(width: u32, height: u32) -> Vec<u8> {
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
async fn media_of(app: &App) -> Media {
    let media = app.online.with(|modules| async move { Ok(modules.media) });
    media.await.unwrap()
}

/// What somebody sends to a channel gets to a phone on another server: the
/// small version of an image when somebody looks at it, and the image when
/// they ask.
#[test]
fn an_image_goes_from_phone_to_phone() {
    usir_testkit::block_on(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let community = alice.create_community(JoinMode::Open).await;
        alice.has_community(&community, Role::Owner).await;
        let room = &alice.general(&community).await;
        bob.join(&community).await;
        bob.has_community(&community, Role::Member).await;
        let chat = &ConversationId::of_channel(room);
        let [hers, his] = &[&alice, &bob].map(|app| app.account.state().archive.unwrap());
        // What is said before that comes only once somebody scrolls back.
        for archive in [hers, his] {
            let is_in = async || archive.conversation(chat).await.unwrap().is_some();
            eventually("the phone is in the channel", is_in).await;
        }

        let (sends, gets) = (media_of(&alice).await, media_of(&bob).await);
        let used_for = MediaUse::Community(community.clone(), InCommunity::Channel("general".to_owned()));
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("chosen");
        for is_encrypted in [false, true] {
            std::fs::write(&chosen, noise(3000, 2000)).unwrap();
            let (original, name) = (true, None);
            let taken_in = sends.take_in(&chosen, NewFile::Image { original, name }).await.unwrap();
            let own = &MessageId::new(format!("own-{is_encrypted}"));
            let message = MessageRecord {
                conversation: chat.clone(),
                id: own.clone(),
                sender: alice.user(),
                timestamp: Timestamp::from_millis(0),
                event_id: None,
                content: taken_in.content.clone(),
            };
            let mut mutations = vec![Mutation::InsertMessage(message)];
            mutations.extend(taken_in.belong_to(chat, own));
            mutations.extend(taken_in.to_upload());
            hers.commit(mutations).await.unwrap();

            // The way breaks off somewhere, and whoever sends it begins again.
            let upload = || sends.upload(chat, own, &used_for, is_encrypted);
            for moment in [20, 80, 200] {
                let _ = timeout(&SystemClock, Duration::from_millis(moment), upload()).await;
            }
            let content = loop {
                match upload().await {
                    Err(error) if error.is_retryable() => SystemClock.sleep(Duration::from_millis(200)).await,
                    content => break content.unwrap(),
                }
            };
            let sent = alice.writes(room, content).await;
            let shown = sends.shown(chat, own, room, &sent).await.unwrap();
            hers.commit(shown).await.unwrap();
            // The server hears that it is to keep both files.
            let server = &alice.account.state().login.unwrap().server;
            let are_kept = async || {
                let files = server.community_media(&community, None).await.unwrap().files;
                let with_it = files.iter().filter(|file| file.event_id.as_ref() == Some(&sent));
                with_it.count() == 2
            };
            eventually("the files stay with their message", are_kept).await;

            let message = &MessageId::of_event(&sent);
            let is_there = async || his.message(chat, message).await.unwrap().is_some();
            eventually("the message comes", is_there).await;
            let small = gets.small(chat, message).await.unwrap();
            assert!(small == sends.small(chat, own).await.unwrap());
            assert_eq!(here::file(&**his, chat, message).await.unwrap(), None);
            gets.fetch(chat, message).await.unwrap();
            let is_here = async || here::file(&**his, chat, message).await.unwrap().is_some();
            eventually("the image comes", is_here).await;
            let [there, here] = [("there", hers, own), ("here", his, message)].map(async |(name, archive, message)| {
                let file = here::file(&**archive, chat, message).await.unwrap().unwrap();
                let path = dir.path().join(format!("{name}-{is_encrypted}"));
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
