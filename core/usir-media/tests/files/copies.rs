// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures of accounts and communities that the app shows, and what this
//! phone keeps of them.

use std::time::Duration;

use futures::FutureExt;
use usir_media::here;
use usir_media::picture::{Kind, Picture};
use usir_testkit::matrix::FakeMatrix;
use usir_testkit::matrix::FileRequest::{Declare, Download, Reserve, Upload};
use usir_types::archive::{FileOwner, FileRecord, Mutation};
use usir_types::error::codes::{CANCELLED, M_FORBIDDEN, NOT_FOUND, TIMEOUT};
use usir_types::media::{InCommunity, MediaUri};
use usir_types::{Archive, Clock, ErrorKind, NetworkState, Result, UsirError};

use crate::images::{bare, is_bare, is_the_photo, noise, on_a_canvas, photo, picture};
use crate::phone::{Begun, Phone, network, now};
use crate::pixels::{png, png_with};

const MILLISECOND: Duration = Duration::from_millis(1);
const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

fn address(name: &str) -> MediaUri {
    MediaUri::parse(&format!("mxc://hs2.usir.test/{name}")).unwrap()
}

impl Phone {
    /// Puts `file` on another server.
    fn put_there(&self, name: &str, file: &[u8]) -> MediaUri {
        let uri = address(name);
        self.server.put_file(&uri, file);
        uri
    }

    /// Begins to ask for the picture at `uri`.
    fn begin_to_show(&mut self, uri: &MediaUri) -> Begun<Vec<u8>> {
        let (media, uri) = (self.media.clone(), uri.clone());
        self.begin(async move { media.avatar(&uri).await })
    }

    fn show(&mut self, uri: &MediaUri) -> Result<Vec<u8>> {
        self.begin_to_show(uri).end(self)
    }

    /// The names of the pictures that the server was asked for since the last
    /// look.
    fn asked_since(&self) -> Vec<String> {
        let requests = self.requests().into_iter();
        let names = requests.map(|request| match request {
            Download(uri) => uri.media_id().to_owned(),
            request => panic!("{request:?}"),
        });
        names.collect()
    }

    /// The copy that is on this phone, whether or not anything is at work.
    fn copy(&self, uri: &MediaUri) -> Option<Vec<u8>> {
        now(here::avatar(&*self.archive, uri)).unwrap()
    }

    fn copy_with(&self, name: &str) -> Option<FileRecord> {
        now(self.archive.copied_file(name)).unwrap()
    }

    /// Puts a copy of something else with so many bytes into the archive.
    fn keeps(&self, name: &str, length: usize) {
        let mut writer = now(self.archive.create_file(None)).unwrap();
        now(writer.write(&vec![0; length])).unwrap();
        now(writer.finish()).unwrap();
        let owner = FileOwner::Copy { name: name.to_owned() };
        let id = writer.id().clone();
        self.commit(Mutation::PutFile { id, owner });
    }
}

#[test]
fn a_picture_comes_once() {
    let mut phone = Phone::new();
    let uri = phone.put_there("bob", &photo(300, 200, 80));
    assert_eq!(phone.copy(&uri), None);
    // Several rows of a list show it at a time.
    phone.server.stop_files_after(Some(0));
    let rows = [(); 3].map(|()| phone.begin_to_show(&uri));
    phone.server.stop_files_after(None);
    let [shown, second, third] = rows.map(|row| row.end(&mut phone).unwrap());
    is_the_photo(&shown);
    assert!(shown == second && shown == third);
    assert_eq!(phone.asked_since(), ["bob"]);

    // From now on it is here.
    phone.server.fail_files(Some(network()));
    assert!(phone.show(&uri).unwrap() == shown);
    phone.restart();
    assert!(phone.show(&uri).unwrap() == shown);
    assert!(phone.copy(&uri).unwrap() == shown);
    assert!(phone.asked_since().is_empty() && phone.left_over() == 0);
}

/// Whoever put it there has made it small, and may have left in it what
/// nobody needs.
#[test]
fn a_small_picture_keeps_its_pixels() {
    let mut phone = Phone::new();
    let clear = png(512, 4, &noise(512 * 500 * 4));
    assert!((1_000_000..1 << 20).contains(&clear.len()));
    for (n, file) in [
        &photo(512, 512, 80)[..],
        include_bytes!("pictures/camera.jpg"),
        include_bytes!("pictures/camera.png"),
        include_bytes!("pictures/camera.webp"),
        include_bytes!("pictures/plain.gif"),
        &clear,
    ]
    .into_iter()
    .enumerate()
    {
        let uri = phone.put_there(&n.to_string(), file);
        assert!(phone.show(&uri).unwrap() == bare(file), "{n}");
    }
}

#[test]
fn any_other_picture_is_made_smaller() {
    let mut phone = Phone::new();
    let film = on_a_canvas(include_bytes!("pictures/camera-moves.webp"), 600, 300);
    // No larger than others, but it has two bytes for each colour.
    let heavy = png_with(512, 512, &noise(512 * 512 * 6), |info| {
        info.color_type = png::ColorType::Rgb;
        info.bit_depth = png::BitDepth::Sixteen;
    });
    for (n, (file, expected)) in [
        (&photo(2000, 1500, 95)[..], picture(Kind::Jpeg, 384, 512)),
        (&photo(513, 100, 80), picture(Kind::Jpeg, 100, 512)),
        (&film, picture(Kind::Png, 512, 256)),
        (include_bytes!("pictures/camera-moves.png"), picture(Kind::Jpeg, 33, 21)),
        (include_bytes!("pictures/camera-moves.gif"), picture(Kind::Jpeg, 33, 21)),
        (&heavy, picture(Kind::Jpeg, 512, 512)),
    ]
    .into_iter()
    .enumerate()
    {
        let uri = phone.put_there(&n.to_string(), file);
        let shown = phone.show(&uri).unwrap();
        assert_eq!(Picture::of(&shown), Some(expected), "{n}");
        assert!(is_bare(&shown) && phone.copy(&uri).unwrap() == shown, "{n}");
    }
}

/// It shows on this phone before it does anywhere else.
#[test]
fn a_picture_of_the_user_is_here_already() {
    let mut phone = Phone::new();
    let avatar = phone.avatar(&photo(64, 64, 80), InCommunity::Picture).unwrap();
    let (_, file) = phone.server.file_at(&avatar.uri).unwrap();
    phone.requests();
    assert!(phone.show(&avatar.uri).unwrap() == file);
    assert!(phone.asked_since().is_empty());

    // What the server refuses shows nowhere.
    let refusal = UsirError::new(ErrorKind::Forbidden, M_FORBIDDEN, "no");
    phone.server.refuse_uploads([refusal]);
    phone.avatar(&photo(64, 64, 80), InCommunity::Picture).unwrap_err();
    let requests = phone.requests();
    let [Reserve, Declare(_), Upload(uri), ..] = &requests[..] else {
        panic!("{requests:?}");
    };
    assert_eq!((phone.copy(uri), phone.left_over()), (None, 0));
}

/// Nobody gets more of it than what shows that.
#[test]
fn what_is_no_picture_is_not_there() {
    let mut phone = Phone::new();
    let large = [photo(64, 64, 80), vec![0; 10 << 20]].concat();
    let pieces = (10 << 20) / FakeMatrix::PIECE + 1;
    // One that says it, and one that does not.
    for (n, (file, pieces)) in [
        (&b"%PDF-1.7 and so on"[..], None),
        (b"", None),
        (&large, Some(1)),
        (&large, Some(pieces)),
    ]
    .into_iter()
    .enumerate()
    {
        if n == 3 {
            phone.server.hide_file_sizes();
        }
        let uri = phone.put_there(&n.to_string(), file);
        phone.server.stop_files_after(pieces);
        for _ in 0..2 {
            let error = phone.show(&uri).unwrap_err();
            assert_eq!((error.kind, &*error.code), (ErrorKind::NotFound, NOT_FOUND), "{n}");
        }
        assert_eq!(phone.asked_since(), [n.to_string()]);
        assert_eq!((phone.copy(&uri), phone.left_over()), (None, 0));
    }
}

/// Lists ask for it each time that they show it.
#[test]
fn what_is_not_there_is_asked_for_again_later() {
    let mut phone = Phone::new();
    let uri = address("later");
    let refusal = UsirError::new(ErrorKind::Forbidden, M_FORBIDDEN, "no");
    for (wrong, kind) in [(None, ErrorKind::NotFound), (Some(refusal), ErrorKind::Forbidden)] {
        phone.server.fail_files(wrong);
        assert_eq!(phone.show(&uri).unwrap_err().kind, kind);
        assert_eq!(phone.asked_since(), ["later"]);
        phone.wait(5 * MINUTE - MILLISECOND);
        assert_eq!(phone.show(&uri).unwrap_err().kind, kind);
        assert!(phone.asked_since().is_empty());
        // Another one says nothing about it.
        for uri in [&address("other"), &uri] {
            assert_eq!(phone.show(uri).unwrap_err().kind, kind);
        }
        assert_eq!(phone.asked_since(), ["other"]);
        phone.wait(MILLISECOND);
    }
    // Or somebody sets the clock back.
    phone.server.fail_files(None);
    phone.show(&uri).unwrap_err();
    phone.clock.set(phone.clock.now().saturating_sub(MILLISECOND));
    phone.put_there("later", &photo(64, 64, 80));
    phone.show(&uri).unwrap();
    assert_eq!(phone.asked_since(), ["later", "later"]);
}

#[test]
fn what_does_not_come_is_asked_for_a_few_times() {
    let mut phone = Phone::new();
    let file = photo(64, 64, 80);
    let uris = ["a", "b", "c", "d"].map(|name| phone.put_there(name, &file));
    phone.server.fail_files(Some(network()));
    let mut rows = uris.each_ref().map(|uri| phone.begin_to_show(uri));
    let media = phone.media.clone();
    let mut slow = Box::pin(media.avatar(&uris[0]));
    assert!(slow.as_mut().now_or_never().is_none());
    for (n, wait) in [1, 2, 4, 8].into_iter().enumerate() {
        assert_eq!(phone.asked_since(), ["a", "b", "c", "d"]);
        if n == 1 {
            // None of them is in the way of others while it waits.
            phone.server.fail_files(None);
            let other = phone.put_there("other", &file);
            phone.show(&other).unwrap();
            assert_eq!(phone.asked_since(), ["other"]);
            phone.server.fail_files(Some(network()));
        }
        phone.wait(wait * SECOND - MILLISECOND);
        assert!(phone.asked_since().is_empty() && rows.iter_mut().all(|row| row.now().is_none()));
        phone.wait(MILLISECOND);
    }
    assert_eq!(phone.asked_since(), ["a", "b", "c", "d"]);
    assert!(rows.iter_mut().all(|row| row.now() == Some(Err(network()))));

    // Whoever asks from now on begins anew, even if somebody has not heard of
    // it yet.
    phone.server.fail_files(None);
    phone.show(&uris[0]).unwrap();
    assert_eq!(phone.asked_since(), ["a"]);
    assert_eq!(slow.now_or_never(), Some(Err(network())));
}

/// Then the user goes on scrolling, and sees what is here.
#[test]
fn a_picture_waits_for_a_network() {
    let mut phone = Phone::new();
    let file = photo(64, 64, 80);
    let here = phone.put_there("here", &file);
    phone.show(&here).unwrap();
    phone.requests();
    let uris: Vec<_> = (0..6).map(|n| phone.put_there(&n.to_string(), &file)).collect();
    phone.network.set(NetworkState::Offline);
    let mut rows: Vec<_> = uris.iter().map(|uri| phone.begin_to_show(uri)).collect();
    phone.show(&here).unwrap();
    phone.wait(10 * MINUTE);
    assert!(phone.asked_since().is_empty() && rows.iter_mut().all(|row| row.now().is_none()));
    phone.network.set(NetworkState::Cellular);
    for row in rows {
        row.end(&mut phone).unwrap();
    }
    assert_eq!(phone.asked_since(), ["0", "1", "2", "3", "5", "4"]);
}

#[test]
fn a_connection_over_which_no_picture_comes_is_broken() {
    let mut phone = Phone::new();
    let uri = phone.put_there("a", &photo(400, 400, 95));
    phone.server.stop_files_after(Some(0));
    let mut row = phone.begin_to_show(&uri);
    assert_eq!(phone.asked_since(), ["a"]);
    // The second time it breaks off after the beginning.
    for (limit, pause, pieces) in [(30, 1, 1), (60, 2, 0), (30, 4, 0), (30, 8, 0)] {
        phone.wait(limit * SECOND - MILLISECOND);
        phone.wait(MILLISECOND);
        phone.server.stop_files_after(Some(pieces));
        phone.wait(pause * SECOND - MILLISECOND);
        assert!(phone.asked_since().is_empty());
        phone.wait(MILLISECOND);
        assert_eq!(phone.asked_since(), ["a"]);
    }
    assert!(row.now().is_none());
    phone.wait(30 * SECOND);
    assert_eq!(row.now().unwrap().unwrap_err().code, TIMEOUT);
    assert_eq!(phone.left_over(), 0);
}

/// The rows of a list go away while the user scrolls.
#[test]
fn a_picture_comes_for_as_long_as_somebody_waits() {
    let mut phone = Phone::new();
    let file = photo(400, 400, 95);
    assert!(file.len() > 2 * FakeMatrix::PIECE);
    let uris: Vec<_> = (0..6).map(|n| phone.put_there(&n.to_string(), &file)).collect();
    phone.server.stop_files_after(Some(1));
    let first = phone.begin_to_show(&uris[0]);
    let second = phone.begin_to_show(&uris[0]);
    drop(first);
    phone.settle();
    phone.server.stop_files_after(None);
    second.end(&mut phone).unwrap();
    assert_eq!(phone.asked_since(), ["0"]);

    // Those for which nobody waits any more make way.
    phone.server.stop_files_after(Some(1));
    let rows: Vec<_> = uris[1..].iter().map(|uri| phone.begin_to_show(uri)).collect();
    assert_eq!(phone.asked_since(), ["1", "2", "3", "4"]);
    drop(rows);
    phone.settle();
    assert!(phone.asked_since().is_empty());
    let four: Vec<_> = uris[1..5].iter().map(|uri| phone.begin_to_show(uri)).collect();
    assert_eq!(phone.asked_since(), ["1", "2", "3", "4"]);
    phone.server.stop_files_after(None);
    assert!(four.into_iter().all(|row| row.end(&mut phone).is_ok()));
    assert_eq!(phone.left_over(), 0);
}

#[test]
fn what_the_user_looks_at_now_is_first() {
    let mut phone = Phone::new();
    let file = photo(64, 64, 80);
    let uris: Vec<_> = (0..66).map(|n| phone.put_there(&n.to_string(), &file)).collect();
    phone.server.stop_files_after(Some(0));
    let mut rows: Vec<_> = uris.iter().map(|uri| phone.begin_to_show(uri)).collect();
    assert_eq!(phone.asked_since(), ["0", "1", "2", "3"]);
    // So many wait. The user has scrolled past the others.
    let made_way: Vec<_> = rows
        .iter_mut()
        .enumerate()
        .filter_map(|(n, row)| Some((n, row.now()?.unwrap_err().code)))
        .collect();
    assert_eq!(made_way, [(4, CANCELLED.to_owned()), (5, CANCELLED.to_owned())]);
    phone.server.stop_files_after(None);
    for (n, row) in rows.into_iter().enumerate() {
        if !(4..=5).contains(&n) {
            row.end(&mut phone).unwrap();
        }
    }
    let last_first: Vec<_> = (6..66).rev().map(|n| n.to_string()).collect();
    assert_eq!(phone.asked_since(), last_first);
    phone.show(&uris[4]).unwrap();
    assert_eq!(phone.asked_since(), ["4"]);
}

#[test]
fn who_has_gone_is_in_nobodys_way() {
    let mut phone = Phone::new();
    let file = photo(64, 64, 80);
    let uris: Vec<_> = (0..65).map(|n| phone.put_there(&n.to_string(), &file)).collect();
    phone.server.stop_files_after(Some(0));
    let rows: Vec<_> = uris[..5].iter().map(|uri| phone.begin_to_show(uri)).collect();
    for uri in &uris[5..] {
        drop(phone.begin_to_show(uri));
        phone.settle();
    }
    phone.server.stop_files_after(None);
    assert!(rows.into_iter().all(|row| row.end(&mut phone).is_ok()));
    assert_eq!(phone.asked_since(), ["0", "1", "2", "3", "4"]);
}

#[test]
fn a_full_phone_shows_it_all_the_same() {
    let mut phone = Phone::new();
    let uri = phone.put_there("a", &photo(64, 64, 80));
    phone.archive.fill_up();
    let shown = phone.show(&uri).unwrap();
    assert_eq!((phone.copy(&uri), phone.left_over()), (None, 0));
    phone.archive.make_room();
    phone.archive.fail_next_commit();
    assert!(phone.show(&uri).unwrap() == shown);
    assert_eq!((phone.copy(&uri), phone.left_over()), (None, 0));
    assert!(phone.show(&uri).unwrap() == shown);
    assert_eq!(phone.asked_since(), ["a", "a", "a"]);
    assert!(phone.copy(&uri).unwrap() == shown);
}

#[test]
fn the_oldest_copies_make_way() {
    let mut phone = Phone::new();
    let file = photo(64, 64, 80);
    let (all, length) = (50 << 20, bare(&file).len());
    for (name, length) in [("oldest", length), ("older", length), ("old", all - 3 * length)] {
        phone.keeps(name, length);
    }
    let mut left = |name: &str, more: usize| {
        phone.keeps("more", more);
        let uri = phone.put_there(name, &file);
        phone.show(&uri).unwrap();
        assert!(phone.copy(&uri).is_some());
        ["oldest", "older", "old"].map(|name| phone.copy_with(name).is_some())
    };
    assert_eq!(left("a", 0), [true, true, true]);
    assert_eq!(left("b", 0), [false, true, true]);
    // Now one is not enough, by a single byte.
    assert_eq!(left("c", 1), [false, false, false]);
}

#[test]
fn a_damaged_copy_comes_again() {
    let mut phone = Phone::new();
    let uri = phone.put_there("a", &photo(64, 64, 80));
    let shown = phone.show(&uri).unwrap();
    let damage = |phone: &Phone| {
        let copy = phone.copy_with("picture/mxc://hs2.usir.test/a").unwrap();
        phone.archive.damage_file(&copy.id);
    };
    damage(&phone);
    assert!(phone.show(&uri).unwrap() == shown);
    assert_eq!(phone.asked_since(), ["a", "a"]);
    assert!(phone.copy(&uri).unwrap() == shown);
    damage(&phone);
    assert_eq!((phone.copy(&uri), phone.left_over()), (None, 0));
}
