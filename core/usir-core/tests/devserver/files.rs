// SPDX-License-Identifier: AGPL-3.0-only

//! Files that go through both servers: that of the reader gets them from that
//! of the sender. What one server does is in the shared cases.

use futures::{StreamExt as _, TryStreamExt as _, stream};
use usir_community::Role;
use usir_core::files::export;
use usir_media::here;
use usir_types::media::{InCommunity, MediaUri, MediaUse};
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

/// A PNG of `size` bytes that has nothing to see.
fn png(width: u32, height: u32, size: usize) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    file.extend([width, height].map(u32::to_be_bytes).concat());
    file.extend(b"\x08\x06\0\0\0.CRC\0\0\0\0IEND.CRC");
    let begun = file.len();
    file.resize(size, 0);
    OsRng.fill_bytes(&mut file[begun..]);
    file
}

/// What somebody on another server sends to a channel: the small version of
/// an image comes when somebody looks at it, and the image when they ask.
#[test]
fn an_image_in_a_channel_comes_to_the_phone() {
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
        let archive = &bob.account.state().archive.unwrap();
        // What is said before that comes only once somebody scrolls back.
        let is_in = async || archive.conversation(chat).await.unwrap().is_some();
        eventually("the other phone is in the channel", is_in).await;

        let login = alice.account.state().login.unwrap();
        let (small, whole) = (png(300, 200, 40_000), png(3000, 2000, 9_000_000));
        let (mut addresses, mut claims) = (Vec::new(), Vec::new());
        for file in [&small, &whole] {
            let uri = login.device.matrix.reserve_media().await.unwrap();
            let declaration = MediaDeclaration {
                uri: uri.clone(),
                used_for: MediaUse::Community(community.clone(), InCommunity::Channel("general".to_owned())),
                size: file.len() as u64,
                media_type: Some("image/png".to_owned()),
            };
            claims.push(login.server.declare_media(&declaration).await.unwrap().id);
            upload(&login.device, &uri, Some("image/png"), file).await.unwrap();
            addresses.push(uri.as_str().to_owned());
        }
        let content = json!({
            "msgtype": "m.image",
            "body": "a.png",
            "url": addresses[1],
            "info": {
                "mimetype": "image/png",
                "size": whole.len(),
                "w": 3000,
                "h": 2000,
                "thumbnail_url": addresses[0],
                "thumbnail_info": { "mimetype": "image/png", "size": small.len(), "w": 300, "h": 200 },
            },
        });
        let sent = alice.writes(room, content).await;
        for claim in &claims {
            login.server.confirm_media(claim, Some((room, &sent))).await.unwrap();
        }

        let message = &MessageId::of_event(&sent);
        let is_there = async || archive.message(chat, message).await.unwrap().is_some();
        eventually("the message comes", is_there).await;
        let media = bob
            .online
            .with(|modules| async move { Ok(modules.media) })
            .await
            .unwrap();
        assert!(media.small(chat, message).await.unwrap() == small);
        assert_eq!(here::file(&**archive, chat, message).await.unwrap(), None);
        media.fetch(chat, message).await.unwrap();
        let is_here = async || here::file(&**archive, chat, message).await.unwrap().is_some();
        eventually("the image comes", is_here).await;
        let file = here::file(&**archive, chat, message).await.unwrap().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        export(&**archive, &file, path.clone()).await.unwrap();
        assert!(std::fs::read(path).unwrap() == whole);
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
