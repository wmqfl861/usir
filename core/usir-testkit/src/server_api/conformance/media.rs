// SPDX-License-Identifier: AGPL-3.0-only

//! The part of the suite about files on their way to the server and back:
//! what [`ServerApi`] says about them, with the bytes that the Matrix side
//! ([`MatrixGateway`](usir_types::MatrixGateway)) carries.

use futures::{StreamExt as _, TryStreamExt as _, stream};
use usir_types::error::codes::INVALID_INPUT;
use usir_types::matrix::{KeyRule, RoomEvent, RoomProfile, StateEvent};
use usir_types::media::{InCommunity, MediaClaim, MediaDeclaration, MediaStream, MediaUri, MediaUse};
use usir_types::{EventId, RoomId, UsirError};

use super::communities::{at_last, book_club, channel, open_community, somebody};
use super::*;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// The media type of what only those with the key can read.
const ANYTHING: &str = "application/octet-stream";

/// `size` bytes, no two parts of them alike.
fn made_up(size: usize) -> Vec<u8> {
    let numbers = (0..size as u64).map(|n| (n.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 56) as u8);
    numbers.collect()
}

/// `file` in pieces, as somebody reads it from a disk.
fn read(file: &[u8]) -> MediaStream {
    let pieces: Vec<_> = file.chunks(65_536).map(|piece| Ok(piece.to_vec())).collect();
    stream::iter(pieces).boxed()
}

async fn upload(device: &Device, uri: &MediaUri, file: &[u8]) -> Result<()> {
    let size = file.len() as u64;
    device.matrix.upload_media(uri, ANYTHING, size, read(file)).await
}

async fn download(device: &Device, uri: &MediaUri) -> Result<Vec<u8>> {
    let mut there = device.matrix.download_media(uri).await?;
    let mut file = Vec::new();
    while let Some(piece) = there.bytes.try_next().await? {
        file.extend(piece);
    }
    assert_eq!(there.size, Some(file.len() as u64));
    Ok(file)
}

fn refusal<T: Debug>(result: Result<T>) -> (ErrorKind, String) {
    let refused = result.expect_err("a refusal");
    (refused.kind, refused.code)
}

fn refused(kind: ErrorKind, code: &str) -> (ErrorKind, String) {
    (kind, code.to_owned())
}

/// A file of `size` bytes in the channel `key`.
fn in_channel(community: &CommunityRef, key: &str, uri: &MediaUri, size: u64) -> MediaDeclaration {
    MediaDeclaration {
        uri: uri.clone(),
        used_for: MediaUse::Community(community.clone(), InCommunity::Channel(key.to_owned())),
        size,
        media_type: None,
    }
}

/// `device` puts `file` on its server for `used_for`.
async fn put(device: &Device, server: &dyn ServerApi, used_for: MediaUse, file: &[u8]) -> (MediaUri, MediaClaim) {
    let uri = device.matrix.reserve_media().await.unwrap();
    let declaration = MediaDeclaration {
        uri: uri.clone(),
        used_for,
        size: file.len() as u64,
        media_type: None,
    };
    let claim = server.declare_media(&declaration).await.unwrap();
    upload(device, &uri, file).await.unwrap();
    (uri, claim)
}

pub async fn files_take_space<H: ServerHarness>(h: &H) {
    let (owner, session, server) = somebody(h).await;
    let community = server.create_community(&book_club(), "request").await.unwrap();
    let before = server.media_usage(None).await.unwrap();
    assert_eq!((before.account.used, before.community), (0, None));
    assert!(before.account.limit > 0);
    let empty = server.community_media(&community, None).await.unwrap();
    assert!(empty.files.is_empty() && empty.members.is_empty() && empty.next_cursor.is_none());

    let uri = owner.matrix.reserve_media().await.unwrap();
    let declaration = in_channel(&community, "general", &uri, 12_345);
    server.declare_media(&declaration).await.unwrap();
    let after = server.media_usage(Some(&community)).await.unwrap();
    let of_the_community = after.community.unwrap();
    assert_eq!((after.account.used, of_the_community.used), (12_345, 12_345));
    assert!(of_the_community.limit > 0);
    let listed = server.community_media(&community, None).await.unwrap();
    let [file] = &listed.files[..] else {
        panic!("one file, not {listed:?}");
    };
    assert_eq!((&file.uri, file.size), (&uri, 12_345));
    let in_the_channel = InCommunity::Channel("general".to_owned());
    assert_eq!((&file.user_id, &file.used_for), (&session.user_id, &in_the_channel));
    let [member] = &listed.members[..] else {
        panic!("one member, not {listed:?}");
    };
    assert_eq!((&member.user_id, member.used), (&session.user_id, 12_345));
    assert_eq!(listed.next_cursor, None);

    // Nobody else sees who has which files.
    let (_, _, stranger) = somebody(h).await;
    let refused = stranger.community_media(&community, None).await.unwrap_err();
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Forbidden, M_FORBIDDEN)
    );
}

pub async fn a_file_goes_there_and_back<H: ServerHarness>(h: &H) {
    let (owner, _, server) = somebody(h).await;
    let community = server.create_community(&open_community(), "request").await.unwrap();
    let uri = owner.matrix.reserve_media().await.unwrap();
    assert_eq!(uri.server_name(), community.server_name);
    let early = download(&owner, &uri).await;
    assert_eq!(refusal(early), refused(ErrorKind::Unavailable, "M_NOT_YET_UPLOADED"));

    let file = made_up(300_000);
    let declaration = in_channel(&community, "general", &uri, 300_000);
    let claim = server.declare_media(&declaration).await.unwrap();
    assert!(about(claim.valid_for, DAY), "{claim:?}");
    // The answer may have got lost.
    assert_eq!(server.declare_media(&declaration).await.unwrap().id, claim.id);
    upload(&owner, &uri, &file).await.unwrap();
    assert_eq!(download(&owner, &uri).await.unwrap(), file);
    let again = upload(&owner, &uri, &file).await;
    assert_eq!(refusal(again), refused(ErrorKind::Conflict, "M_CANNOT_OVERWRITE_MEDIA"));

    // It is there for as long as the message that shows it.
    let room = channel(&owner, &community, "general").await;
    owner.matrix.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
    let say = async |content: Value| {
        let sent = owner.matrix.send_message(&room, "m.room.message", content).await;
        sent.unwrap()
    };
    let other = say(json!({ "msgtype": "m.text", "body": uri.as_str() })).await;
    let message = say(json!({ "msgtype": "m.file", "body": "a.pdf", "url": uri.as_str() })).await;
    let nowhere = EventId::new("$nobody-said-this");
    for wrong in [&other, &nowhere] {
        let wrong = server.confirm_media(&claim.id, Some((&room, wrong))).await;
        assert_eq!(refusal(wrong), refused(ErrorKind::InvalidInput, M_INVALID_PARAM));
    }
    // From then on it stays with that one.
    for shown_by in [&message, &message, &other] {
        server.confirm_media(&claim.id, Some((&room, shown_by))).await.unwrap();
    }
    let listed = server.community_media(&community, None).await.unwrap().files;
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (&listed[0].claim_id, &listed[0].event_id),
        (&claim.id, &Some(message.clone()))
    );

    let (reader, _, _) = somebody(h).await;
    assert_eq!(download(&reader, &uri).await.unwrap(), file);
    owner.matrix.redact(&room, &message).await.unwrap();
    let is_gone = async || {
        let answer = download(&reader, &uri).await.err()?;
        assert_eq!(answer.kind, ErrorKind::NotFound);
        Some(())
    };
    at_last(h, "the file goes with its message", is_gone).await;
    let claims = async || {
        let left = server.community_media(&community, None).await.unwrap().files;
        left.is_empty().then_some(())
    };
    at_last(h, "it takes no space any more", claims).await;
}

pub async fn an_encrypted_message_shows_several_files<H: ServerHarness>(h: &H) {
    let (owner, _, server) = somebody(h).await;
    owner.crypto.bootstrap_cross_signing().await.unwrap();
    // Whoever has to be let in reads encrypted channels.
    let community = server.create_community(&book_club(), "request").await.unwrap();
    let room = channel(&owner, &community, "files").await;
    let rule = KeyRule::Community {
        space: community.space_id.clone(),
    };
    owner.matrix.set_key_rule(&room, rule).await.unwrap();
    let there = MediaUse::Community(community.clone(), InCommunity::Channel("files".to_owned()));
    let (photo, small) = (made_up(5000), made_up(500));
    let (photo, claim) = put(&owner, &*server, there.clone(), &photo).await;
    let (small, claim_of_the_small) = put(&owner, &*server, there, &small).await;

    // The server cannot see whether the message names them.
    let content = json!({ "msgtype": "m.text", "body": "🔒" });
    let sent = owner.matrix.send_message(&room, "m.room.message", content).await;
    let message = sent.unwrap();
    for claim in [&claim, &claim_of_the_small] {
        server.confirm_media(&claim.id, Some((&room, &message))).await.unwrap();
    }
    owner.matrix.redact(&room, &message).await.unwrap();
    let are_gone = async || {
        let answers = [download(&owner, &photo).await, download(&owner, &small).await];
        answers.iter().all(Result::is_err).then_some(())
    };
    at_last(h, "both files go with the message", are_gone).await;
}

pub async fn only_its_own_message_confirms_a_file<H: ServerHarness>(h: &H) {
    let (owner, _, server) = somebody(h).await;
    let community = server.create_community(&open_community(), "request").await.unwrap();
    let general = channel(&owner, &community, "general").await;
    let files = channel(&owner, &community, "files").await;
    let (member, _, _) = somebody(h).await;
    let via = [community.server_name.clone()];
    member.matrix.join_via(&community.space_id, &via).await.unwrap();
    member.matrix.join_via(&general, &via).await.unwrap();
    for (device, room) in [(&owner, &general), (&owner, &files), (&member, &general)] {
        device.matrix.set_key_rule(room, KeyRule::Unencrypted).await.unwrap();
    }
    let say = async |device: &Device, room: &RoomId, content: Value| {
        let sent = device.matrix.send_message(room, "m.room.message", content).await;
        sent.unwrap()
    };

    let there = MediaUse::Community(community.clone(), InCommunity::Channel("general".to_owned()));
    let (uri, claim) = put(&owner, &*server, there.clone(), &made_up(10)).await;
    let shows_it = json!({ "msgtype": "m.file", "body": "a.pdf", "url": uri.as_str() });
    let of_another = say(&member, &general, shows_it.clone()).await;
    let elsewhere = say(&owner, &files, shows_it.clone()).await;
    let deleted = say(&owner, &general, shows_it).await;
    owner.matrix.redact(&general, &deleted).await.unwrap();
    for wrong in [(&general, &of_another), (&files, &elsewhere), (&general, &deleted)] {
        let refusal = refusal(server.confirm_media(&claim.id, Some(wrong)).await);
        assert_eq!(refusal, refused(ErrorKind::InvalidInput, M_INVALID_PARAM));
    }

    // One message can show four.
    let mut there_are = Vec::new();
    for _ in 0..4 {
        there_are.push(put(&owner, &*server, there.clone(), &made_up(10)).await);
    }
    let shows = |at: usize| there_are[at].0.as_str();
    let all_of_them = json!({
        "msgtype": "m.image",
        "body": "a.jpg",
        "url": shows(0),
        "file": { "url": shows(1) },
        "info": { "thumbnail_url": shows(2), "thumbnail_file": { "url": shows(3) } },
    });
    let message = say(&owner, &general, all_of_them).await;
    for (_, claim) in &there_are {
        server
            .confirm_media(&claim.id, Some((&general, &message)))
            .await
            .unwrap();
    }
}

pub async fn a_file_is_given_up<H: ServerHarness>(h: &H) {
    let (device, _, server) = somebody(h).await;
    let file = made_up(1000);
    let used = async || server.media_usage(None).await.unwrap().account.used;
    let (uri, claim) = put(&device, &*server, MediaUse::DirectChat, &file).await;
    assert_eq!(
        (download(&device, &uri).await.unwrap(), used().await),
        (file.clone(), 1000)
    );

    // Nobody else's word counts for it.
    let (_, _, stranger) = somebody(h).await;
    let unknown = || refused(ErrorKind::NotFound, USIR_MEDIA_CLAIM_NOT_FOUND);
    let shown_by = (&RoomId::new("!room"), &EventId::new("$event"));
    assert_eq!(refusal(stranger.release_media(&claim.id).await), unknown());
    assert_eq!(
        refusal(stranger.confirm_media(&claim.id, Some(shown_by)).await),
        unknown()
    );

    server.release_media(&claim.id).await.unwrap();
    assert_eq!(used().await, 0);
    assert_eq!(refusal(download(&device, &uri).await).0, ErrorKind::NotFound);
    assert_eq!(refusal(server.release_media(&claim.id).await), unknown());
    assert_eq!(
        refusal(server.confirm_media(&claim.id, Some(shown_by)).await),
        unknown()
    );

    // Also when it is not there yet: then the address waits for another one.
    let uri = device.matrix.reserve_media().await.unwrap();
    let declaration = MediaDeclaration {
        uri: uri.clone(),
        used_for: MediaUse::DirectChat,
        size: 1000,
        media_type: None,
    };
    let claim = server.declare_media(&declaration).await.unwrap();
    let early = server.confirm_media(&claim.id, Some(shown_by)).await;
    assert_eq!(refusal(early), unknown());
    server.release_media(&claim.id).await.unwrap();
    assert_eq!(used().await, 0);
    let next = server
        .declare_media(&MediaDeclaration {
            size: 500,
            ..declaration
        })
        .await;
    assert_ne!(next.unwrap().id, claim.id);
    upload(&device, &uri, &file[..500]).await.unwrap();
    assert_eq!(download(&device, &uri).await.unwrap(), file[..500]);
}

pub async fn only_the_declared_file_gets_there<H: ServerHarness>(h: &H) {
    let (device, _, server) = somebody(h).await;
    let file = made_up(200_000);
    let uri = device.matrix.reserve_media().await.unwrap();
    let declaration = MediaDeclaration {
        uri: uri.clone(),
        used_for: MediaUse::DirectChat,
        size: 200_000,
        media_type: None,
    };
    let claim = server.declare_media(&declaration).await.unwrap();

    let shorter = upload(&device, &uri, &file[..199_999]).await;
    assert_eq!(refusal(shorter).0, ErrorKind::InvalidInput);
    // These are not even sent.
    for (media_type, some) in [(ANYTHING, &file[..199_999]), ("text/plain\r\nx: y", &file)] {
        let refused = device.matrix.upload_media(&uri, media_type, 200_000, read(some)).await;
        assert_eq!(refusal(refused), self::refused(ErrorKind::InvalidInput, INVALID_INPUT));
    }
    // The storage of the phone gives up in the middle.
    let broken = stream::iter([Ok(file[..70_000].to_vec()), Err(UsirError::internal("damaged"))]);
    let broken = device
        .matrix
        .upload_media(&uri, ANYTHING, 200_000, broken.boxed())
        .await;
    assert_eq!(broken.unwrap_err().message, "damaged");
    // So does the person, who drops it.
    let (first, rest) = (file[..70_000].to_vec(), stream::pending());
    let stuck = stream::iter([Ok(first)]).chain(rest).boxed();
    let upload_of_it = device.matrix.upload_media(&uri, ANYTHING, 200_000, stuck);
    assert!(futures::FutureExt::now_or_never(upload_of_it).is_none());
    let nothing = download(&device, &uri).await;
    assert_eq!(refusal(nothing), refused(ErrorKind::Unavailable, "M_NOT_YET_UPLOADED"));

    // The address is as good as before.
    assert_eq!(server.declare_media(&declaration).await.unwrap().id, claim.id);
    upload(&device, &uri, &file).await.unwrap();
    assert_eq!(download(&device, &uri).await.unwrap(), file);
}

pub async fn an_address_is_for_one_file<H: ServerHarness>(h: &H) {
    let (device, session, server) = somebody(h).await;
    let (other, _, of_another) = somebody(h).await;
    let uri = device.matrix.reserve_media().await.unwrap();
    let declaration = |uri: &MediaUri, size: u64| MediaDeclaration {
        uri: uri.clone(),
        used_for: MediaUse::DirectChat,
        size,
        media_type: None,
    };
    let invalid = || refused(ErrorKind::InvalidInput, USIR_MEDIA_ADDRESS_INVALID);
    let taken = of_another.declare_media(&declaration(&uri, 10)).await;
    assert_eq!(refusal(taken), invalid());
    server.declare_media(&declaration(&uri, 10)).await.unwrap();
    let taken = of_another.declare_media(&declaration(&uri, 10)).await;
    assert_eq!(refusal(taken), invalid());
    let changed = MediaDeclaration {
        used_for: MediaUse::Profile,
        ..declaration(&uri, 10)
    };
    for changed in [declaration(&uri, 11), changed] {
        assert_eq!(refusal(server.declare_media(&changed).await), invalid());
    }
    assert_eq!(
        refusal(upload(&other, &uri, &made_up(10)).await).0,
        ErrorKind::Forbidden
    );

    // Nobody made these up here.
    let own_server = session.user_id.server_name().unwrap();
    for server_name in [own_server, "elsewhere.usir.test"] {
        let made_up_one = MediaUri::parse(&format!("mxc://{server_name}/NobodyReservedThisOne")).unwrap();
        let unknown = server.declare_media(&declaration(&made_up_one, 10)).await;
        assert_eq!(refusal(unknown), invalid());
        let nowhere = upload(&device, &made_up_one, &made_up(10)).await;
        assert_eq!(refusal(nowhere).0, ErrorKind::NotFound);
    }
    let made_up_one = MediaUri::parse(&format!("mxc://{own_server}/NobodyReservedThisOne")).unwrap();
    assert_eq!(refusal(download(&device, &made_up_one).await).0, ErrorKind::NotFound);
}

pub async fn a_server_says_why_it_takes_no_file<H: ServerHarness>(h: &H) {
    let (owner, _, server) = somebody(h).await;
    let community = server.create_community(&open_community(), "request").await.unwrap();
    let (member, _, of_the_member) = somebody(h).await;
    let uri = member.matrix.reserve_media().await.unwrap();
    let not_allowed = || refused(ErrorKind::Forbidden, USIR_MEDIA_NOT_ALLOWED);
    let own_picture = MediaDeclaration {
        used_for: MediaUse::Community(community.clone(), InCommunity::MemberPicture),
        ..in_channel(&community, "", &uri, 10)
    };
    let in_general = in_channel(&community, "general", &uri, 10);
    for from_outside in [&in_general, &own_picture] {
        let refused = of_the_member.declare_media(from_outside).await;
        assert_eq!(refusal(refused), not_allowed());
    }

    let via = [community.server_name.clone()];
    member.matrix.join_via(&community.space_id, &via).await.unwrap();
    // The community alone is not enough.
    assert_eq!(refusal(of_the_member.declare_media(&in_general).await), not_allowed());
    for key in ["general", "files", "announcements"] {
        let room = channel(&owner, &community, key).await;
        member.matrix.join_via(&room, &via).await.unwrap();
    }
    // Only the owner and the admins write there, and only the owner changes
    // the picture.
    let picture = MediaDeclaration {
        used_for: MediaUse::Community(community.clone(), InCommunity::Picture),
        ..in_channel(&community, "", &uri, 10)
    };
    let nowhere = CommunityRef {
        space_id: RoomId::new("!nowhere"),
        ..community.clone()
    };
    for not_there in [
        in_channel(&community, "announcements", &uri, 10),
        in_channel(&community, "no-such-channel", &uri, 10),
        in_channel(&nowhere, "general", &uri, 10),
        picture,
    ] {
        assert_eq!(refusal(of_the_member.declare_media(&not_there).await), not_allowed());
    }

    let too_large = in_channel(&community, "files", &uri, 1 << 40);
    let too_large = of_the_member.declare_media(&too_large).await.unwrap_err();
    assert_eq!(
        (too_large.kind, too_large.code.as_str()),
        (ErrorKind::InvalidInput, USIR_MEDIA_TOO_LARGE)
    );
    let most = too_large.params.unwrap().max_bytes.expect("how large it may be");
    assert!((1..1 << 40).contains(&most), "{most}");
    let no_community = CommunityRef {
        space_id: RoomId::new("nowhere"),
        ..community.clone()
    };
    for nonsense in [
        in_channel(&community, "files", &uri, 0),
        in_channel(&no_community, "files", &uri, 10),
        MediaDeclaration {
            media_type: Some("x".repeat(256)),
            ..in_channel(&community, "files", &uri, 10)
        },
    ] {
        let refusal = refusal(of_the_member.declare_media(&nonsense).await);
        assert_eq!(refusal, refused(ErrorKind::InvalidInput, M_INVALID_PARAM));
    }
    of_the_member
        .declare_media(&in_channel(&community, "files", &uri, 10))
        .await
        .unwrap();
}

pub async fn pictures_are_shown_by_their_events<H: ServerHarness>(h: &H) {
    let (owner, session, server) = somebody(h).await;
    let community = server.create_community(&open_community(), "request").await.unwrap();
    let space = &community.space_id;
    owner.matrix.sync_once(Duration::ZERO).await.unwrap();
    let place = |place: InCommunity| MediaUse::Community(community.clone(), place);
    let invalid = || refused(ErrorKind::InvalidInput, M_INVALID_PARAM);

    let file = made_up(5000);
    let (uri, claim) = put(&owner, &*server, place(InCommunity::Picture), &file).await;
    let shows_it = json!({ "url": uri.as_str() });
    let name = StateEvent::new("m.room.name", json!({ "name": "Books", "url": uri.as_str() }));
    let other = StateEvent::with_key("m.room.avatar", "other", shows_it.clone());
    for wrong in [name, other] {
        let wrong = owner.matrix.send_state(space, wrong).await.unwrap();
        let refused = server.confirm_media(&claim.id, Some((space, &wrong))).await;
        assert_eq!(refusal(refused), invalid());
    }
    let picture = StateEvent::new("m.room.avatar", shows_it);
    let picture = owner.matrix.send_state(space, picture).await.unwrap();
    server.confirm_media(&claim.id, Some((space, &picture))).await.unwrap();
    // An event of the space does not go. The next picture ends this one.
    server.release_media(&claim.id).await.unwrap();
    assert_eq!(refusal(download(&owner, &uri).await).0, ErrorKind::NotFound);

    let (uri, claim) = put(&owner, &*server, place(InCommunity::MemberPicture), &file).await;
    let own_event = async || {
        let state = owner.matrix.room_state(space).await.unwrap();
        let is_own = |event: &RoomEvent| {
            event.event_type == "m.room.member" && event.state_key.as_deref() == Some(session.user_id.as_str())
        };
        state.into_iter().find(is_own).expect("the owner is in it")
    };
    let before = own_event().await.event_id;
    let wrong = server.confirm_media(&claim.id, Some((space, &before))).await;
    assert_eq!(refusal(wrong), invalid());
    let profile = RoomProfile {
        displayname: None,
        avatar_url: Some(uri.as_str().to_owned()),
    };
    owner.matrix.set_own_room_profile(space, &profile).await.unwrap();
    let shown = own_event().await;
    assert_eq!(shown.content["avatar_url"], uri.as_str());
    server
        .confirm_media(&claim.id, Some((space, &shown.event_id)))
        .await
        .unwrap();

    // That of the global profile has no event: the profile has to show it.
    let (uri, claim) = put(&owner, &*server, MediaUse::Profile, &file).await;
    assert_eq!(refusal(server.confirm_media(&claim.id, None).await), invalid());
    let event = StateEvent::new("m.room.avatar", json!({ "url": uri.as_str() }));
    let event = owner.matrix.send_state(space, event).await.unwrap();
    let shown_by = Some((space, &event));
    assert_eq!(refusal(server.confirm_media(&claim.id, shown_by).await), invalid());
    owner.matrix.set_global_avatar(Some(&uri)).await.unwrap();
    server.confirm_media(&claim.id, None).await.unwrap();
    // It stays after that, until the account gives it up.
    owner.matrix.set_global_avatar(None).await.unwrap();
    server.confirm_media(&claim.id, None).await.unwrap();
    assert_eq!(download(&owner, &uri).await.unwrap(), file);
    server.release_media(&claim.id).await.unwrap();
    assert_eq!(refusal(download(&owner, &uri).await).0, ErrorKind::NotFound);
}

pub async fn files_need_a_login<H: ServerHarness>(h: &H) {
    let nobody = h.device().await;
    let server = h.server();
    let uri = MediaUri::parse(&format!("mxc://{}/anything", server.address().name)).unwrap();
    let declaration = MediaDeclaration {
        uri: uri.clone(),
        used_for: MediaUse::DirectChat,
        size: 1,
        media_type: None,
    };
    let refusals = [
        code(nobody.matrix.reserve_media().await),
        code(upload(&nobody, &uri, &[0]).await),
        code(download(&nobody, &uri).await),
        code(server.declare_media(&declaration).await),
        code(server.confirm_media("claim", None).await),
        code(server.release_media("claim").await),
    ];
    assert!(refusals.iter().all(|refusal| refusal == NO_SESSION), "{refusals:?}");
}
