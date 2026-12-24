// SPDX-License-Identifier: AGPL-3.0-only

//! Files that go through both servers: that of the reader gets them from that
//! of the sender. What one server does is in the shared cases.

use futures::{StreamExt as _, TryStreamExt as _, stream};
use usir_types::ErrorKind;
use usir_types::media::{MediaUri, MediaUse};

use super::*;

/// An account of its own, with its server.
async fn somebody(server: &SynapseHarness) -> (Device, Arc<dyn ServerApi>) {
    let login = server.dev.login().await.unwrap();
    let device = server.device().await;
    let session = device.matrix.login_with_token(&login.login_token, &login.device_id);
    let api = server.with_login(&session.await.unwrap());
    (device, api)
}

async fn upload(device: &Device, uri: &MediaUri, file: &[u8]) -> Result<()> {
    let pieces: Vec<_> = file.chunks(65_536).map(|piece| Ok(piece.to_vec())).collect();
    let (size, bytes) = (file.len() as u64, stream::iter(pieces).boxed());
    let media_type = "application/octet-stream";
    device.matrix.upload_media(uri, media_type, size, bytes).await
}

async fn download(device: &Device, uri: &MediaUri) -> Result<Vec<u8>> {
    let file = device.matrix.download_media(uri).await?;
    let bytes = file.bytes.try_concat().await?;
    assert_eq!(file.size, Some(bytes.len() as u64));
    Ok(bytes)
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
        upload(&sender, &uri, &file).await.unwrap();
        assert!(download(&reader, &uri).await.unwrap() == file, "it is another file");

        // This one goes before anybody here has asked for it.
        let uri = sender.matrix.reserve_media().await.unwrap();
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            ..declaration
        };
        let claim = api.declare_media(&declaration).await.unwrap();
        upload(&sender, &uri, &file).await.unwrap();
        api.release_media(&claim.id).await.unwrap();
        let gone = download(&reader, &uri).await.unwrap_err();
        assert_eq!(gone.kind, ErrorKind::NotFound, "{gone:?}");
        let nowhere = MediaUri::parse("mxc://nowhere.usir.test/file").unwrap();
        let unreachable = download(&reader, &nowhere).await.unwrap_err();
        assert_eq!(unreachable.kind, ErrorKind::Unavailable, "{unreachable:?}");
    });
}
