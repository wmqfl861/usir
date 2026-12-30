// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures of communities and of their members, on their way to the
//! server.

use std::time::Duration;

use serde_json::json;
use usir_media::picture::{Kind, Picture};
use usir_media::{Avatar, codes};
use usir_testkit::matrix::FileRequest::{Declare, Release, Reserve, Upload};
use usir_types::error::codes::{INVALID_INPUT, TIMEOUT};
use usir_types::error_codes::USIR_MEDIA_QUOTA_EXCEEDED;
use usir_types::matrix::StateEvent;
use usir_types::media::{InCommunity, MediaDeclaration, MediaUse};
use usir_types::{CommunityRef, ErrorKind, MatrixGateway, NetworkState, Result, ServerApi, UsirError};

use crate::images::{is_bare, is_the_photo, on_a_canvas, photo, picture};
use crate::phone::{Begun, Phone, now};

const SECOND: Duration = Duration::from_secs(1);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl Phone {
    fn community(&self) -> &CommunityRef {
        match &self.used_for {
            MediaUse::Community(community, _) => community,
            _ => panic!("no community"),
        }
    }

    /// Begins to put the picture in a file with these bytes on the server.
    fn begin_avatar(&mut self, file: &[u8], what: InCommunity) -> Begun<Avatar> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chosen");
        std::fs::write(&path, file).unwrap();
        let used_for = MediaUse::Community(self.community().clone(), what);
        let (media, file) = (self.media.clone(), file.to_vec());
        self.begin(async move {
            let avatar = media.upload_avatar(&path, &used_for).await;
            // It is the app's, which deletes it.
            assert_eq!(std::fs::read(dir.path().join("chosen")).unwrap(), file);
            avatar
        })
    }

    /// Goes on until that is done.
    pub fn avatar(&mut self, file: &[u8], what: InCommunity) -> Result<Avatar> {
        self.begin_avatar(file, what).end(self)
    }

    /// Goes on until the server is to take so many files.
    fn until_uploads(&mut self, count: usize) {
        for _ in 0..10_000 {
            let requests = self.server.file_requests();
            if requests.iter().filter(|request| matches!(request, Upload(_))).count() == count {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
            self.settle();
        }
        panic!("the server is to take other files");
    }
}

/// Everybody sees it next to a name.
#[test]
fn the_picture_of_somebody_is_small_and_tells_nothing() {
    let mut phone = Phone::new();
    let photo = photo(2000, 1500, 95);
    for what in [InCommunity::Picture, InCommunity::MemberPicture] {
        let Avatar { uri, .. } = phone.avatar(&photo, what.clone()).unwrap();
        let (media_type, file) = phone.server.file_at(&uri).unwrap();
        assert_eq!(media_type, "image/jpeg");
        assert_eq!(Picture::of(&file), Some(picture(Kind::Jpeg, 384, 512)));
        assert!(is_bare(&file));
        is_the_photo(&file);
        assert!((5_000..50_000).contains(&file.len()), "{}", file.len());
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            used_for: MediaUse::Community(phone.community().clone(), what),
            size: file.len() as u64,
            media_type: Some(media_type),
        };
        assert_eq!(phone.requests(), [Reserve, Declare(declaration), Upload(uri)]);
    }
}

/// Also one that is small already, or that moves.
#[test]
fn every_picture_is_made_anew() {
    let mut phone = Phone::new();
    let film = on_a_canvas(include_bytes!("pictures/camera-moves.webp"), 600, 300);
    for (file, expected) in [
        // What is clear stays so.
        (&include_bytes!("pictures/camera.png")[..], picture(Kind::Png, 33, 21)),
        (include_bytes!("pictures/camera.webp"), picture(Kind::Png, 21, 33)),
        (&film, picture(Kind::Png, 512, 256)),
        (include_bytes!("pictures/camera.jpg"), picture(Kind::Jpeg, 21, 33)),
        (
            include_bytes!("pictures/camera-lossless.webp"),
            picture(Kind::Jpeg, 21, 33),
        ),
        (include_bytes!("pictures/camera-moves.png"), picture(Kind::Jpeg, 33, 21)),
        (include_bytes!("pictures/camera-moves.gif"), picture(Kind::Jpeg, 33, 21)),
    ] {
        let Avatar { uri, .. } = phone.avatar(file, InCommunity::Picture).unwrap();
        let (media_type, file) = phone.server.file_at(&uri).unwrap();
        assert_eq!(Picture::of(&file), Some(expected));
        assert_eq!(media_type, expected.kind.media_type());
        assert!(is_bare(&file));
    }
}

#[test]
fn what_is_no_picture_stays_here() {
    let mut phone = Phone::new();
    // `image-webp` 0.2.5 panics on that.
    let mut wrong = on_a_canvas(include_bytes!("pictures/moves.webp"), 1000, 500);
    wrong[61] = 0;
    for (file, code) in [
        (&b""[..], codes::EMPTY),
        (b"%PDF-1.7 and so on", INVALID_INPUT),
        (b"\x89PNG\r\n\x1a\n", INVALID_INPUT),
        (&wrong, INVALID_INPUT),
    ] {
        let error = phone.avatar(file, InCommunity::Picture).unwrap_err();
        assert_eq!((error.kind, &*error.code), (ErrorKind::InvalidInput, code));
    }
    assert_eq!(phone.requests(), []);

    // Nor does one for which there is no space.
    phone.modules.set_file_limits(100, 100);
    let error = phone.avatar(&photo(64, 64, 80), InCommunity::Picture).unwrap_err();
    assert_eq!(error.code, USIR_MEDIA_QUOTA_EXCEEDED);
    let requests = phone.requests();
    assert!(matches!(&requests[..], [Reserve, Declare(_)]), "{requests:?}");
}

#[test]
fn what_did_not_get_there_is_given_up() {
    let mut phone = Phone::new();
    let photo = photo(64, 64, 80);
    let refusal = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
    phone.server.refuse_uploads([refusal.clone()]);
    assert_eq!(phone.avatar(&photo, InCommunity::Picture), Err(refusal.clone()));
    // The way breaks off when the server has all of it.
    phone.server.cut_off_uploads(true);
    let error = phone.avatar(&photo, InCommunity::Picture).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    phone.settle();
    let requests = phone.requests();
    let [
        Reserve,
        Declare(_),
        Upload(_),
        Release(first),
        Reserve,
        Declare(_),
        Upload(_),
        Release(second),
    ] = &requests[..]
    else {
        panic!("{requests:?}");
    };
    assert_ne!(first, second);
    assert_eq!((phone.used(), phone.left()), (0, 0));
    phone.server.cut_off_uploads(false);

    // It does not go on. The server hears of that once there is a network.
    phone.server.stop_files_after(Some(0));
    let mut upload = phone.begin_avatar(&photo, InCommunity::Picture);
    phone.until_uploads(3);
    // For the answer, and for a slow network.
    let within = Duration::from_secs(20 + phone.used() / (12 << 10));
    phone.wait(10 * SECOND);
    phone.network.set(NetworkState::Offline);
    phone.wait(within - 10 * SECOND - Duration::from_millis(1));
    assert!(upload.now().is_none());
    phone.wait(Duration::from_millis(1));
    let error = upload.now().unwrap().unwrap_err();
    assert_eq!((error.kind, &*error.code), (ErrorKind::Network, TIMEOUT));
    assert!(phone.used() > 0 && phone.left() == 1);
    phone.network.set(NetworkState::Cellular);
    phone.settle();
    assert_eq!((phone.used(), phone.left()), (0, 0));

    // The user hears what the server has said, also when the phone can note
    // nothing.
    phone.server.stop_files_after(None);
    phone.server.refuse_uploads([refusal.clone()]);
    phone.archive.fail_next_commit();
    assert_eq!(phone.avatar(&photo, InCommunity::Picture), Err(refusal));
}

/// Nobody else tells the server to keep it, or to let it go.
#[test]
fn it_stays_when_an_event_shows_it() {
    let mut phone = Phone::new();
    let photo = photo(64, 64, 80);
    let [shown, other] = [(); 2].map(|()| phone.avatar(&photo, InCommunity::Picture).unwrap());
    let space = phone.community().space_id.clone();
    let event = StateEvent::new("m.room.avatar", json!({ "url": shown.uri }));
    let event = now(phone.client.send_state(&space, event)).unwrap();
    now(phone.api.confirm_media(&shown.claim_id, Some((&space, &event)))).unwrap();
    // The user leaves the page while it is on its way.
    phone.server.stop_files_after(Some(0));
    let upload = phone.begin_avatar(&photo, InCommunity::Picture);
    phone.until_uploads(3);
    drop(upload);
    phone.wait(DAY - SECOND);
    let size = phone.server.file_at(&shown.uri).unwrap().1.len() as u64;
    assert_eq!(phone.used(), 3 * size);
    phone.wait(SECOND);
    assert_eq!(phone.used(), size);
    assert!(phone.server.file_at(&shown.uri).is_some() && phone.server.file_at(&other.uri).is_none());
}

/// An account may have so many addresses that wait for their files.
#[test]
fn only_a_few_go_at_a_time() {
    let mut phone = Phone::new();
    let photo = photo(64, 64, 80);
    phone.server.stop_files_after(Some(0));
    let mut uploads: Vec<_> = (0..6)
        .map(|_| phone.begin_avatar(&photo, InCommunity::MemberPicture))
        .collect();
    phone.until_uploads(4);
    // The other two are ready to go by then.
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(1));
        phone.settle();
    }
    let requests = phone.server.file_requests();
    assert_eq!(requests.iter().filter(|request| matches!(request, Reserve)).count(), 4);
    phone.server.stop_files_after(None);
    phone.until_uploads(6);
    phone.settle();
    assert!(
        uploads
            .iter_mut()
            .all(|upload| upload.now().is_some_and(|avatar| avatar.is_ok()))
    );
}
