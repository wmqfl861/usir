// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures in `pictures/` were made with Pillow. Each has 33 by 21
//! pixels; those named `moves` have three frames.

use usir_media::content::MAX_IMAGE_PIXELS;
use usir_media::picture::{Kind, Most, Picture};

const PLAIN_JPEG: &[u8] = include_bytes!("pictures/plain.jpg");
const GREY_PNG: &[u8] = include_bytes!("pictures/grey.png");
const MOVING_PNG: &[u8] = include_bytes!("pictures/moves.png");
const PLAIN_GIF: &[u8] = include_bytes!("pictures/plain.gif");
const MOVING_GIF: &[u8] = include_bytes!("pictures/moves.gif");
const LOSSY_WEBP: &[u8] = include_bytes!("pictures/lossy.webp");
const CLEAR_WEBP: &[u8] = include_bytes!("pictures/clear.webp");
const MOVING_WEBP: &[u8] = include_bytes!("pictures/moves.webp");

const ALL: [(&[u8], Kind); 12] = [
    (PLAIN_JPEG, Kind::Jpeg),
    (include_bytes!("pictures/progressive.jpg"), Kind::Jpeg),
    // Lies on its side, and has a small version of 11 by 7 in it.
    (include_bytes!("pictures/turned.jpg"), Kind::Jpeg),
    (GREY_PNG, Kind::Png),
    (include_bytes!("pictures/clear.png"), Kind::Png),
    (MOVING_PNG, Kind::Png),
    (PLAIN_GIF, Kind::Gif),
    (MOVING_GIF, Kind::Gif),
    (LOSSY_WEBP, Kind::WebP),
    (include_bytes!("pictures/lossless.webp"), Kind::WebP),
    (CLEAR_WEBP, Kind::WebP),
    (MOVING_WEBP, Kind::WebP),
];

fn size(file: &[u8]) -> Option<(u32, u32)> {
    Picture::of(file).map(|picture| (picture.width, picture.height))
}

/// Where `part` begins in `file`, the last time.
fn last(file: &[u8], part: &[u8]) -> usize {
    file.windows(part.len()).rposition(|window| window == part).unwrap()
}

/// `file` with other bytes at `at`.
fn with(file: &[u8], at: usize, bytes: &[u8]) -> Vec<u8> {
    let mut file = file.to_vec();
    file[at..at + bytes.len()].copy_from_slice(bytes);
    file
}

#[test]
fn a_picture_says_what_it_is() {
    for (number, (file, kind)) in ALL.into_iter().enumerate() {
        let expected = Picture {
            kind,
            width: 33,
            height: 21,
        };
        assert_eq!(Picture::of(file), Some(expected), "{number}");
    }
    for other in [
        &b""[..],
        b"\xff\xd8",
        b"GIF88a",
        b"<svg/>",
        b"RIFF\x04\0\0\0WAVE",
        b"BM",
    ] {
        assert_eq!(Picture::of(other), None);
    }
}

/// Whatever is wrong with a file: this ends, and does not make it smaller
/// than what is there of it.
#[test]
fn a_broken_file_is_no_trap() {
    for (file, _) in ALL {
        // What there is of one that broke off can be shown.
        assert_eq!(size(&file[..file.len() - 20]), Some((33, 21)));
        for length in 0..file.len() {
            assert!([None, Some((33, 21))].contains(&size(&file[..length])), "{length}");
        }
        for at in 0..file.len() {
            for byte in [0, 1, 0x7f, 0xff] {
                let _ = Picture::of(&with(file, at, &[byte]));
            }
        }
    }
}

#[test]
fn a_picture_needs_a_size() {
    // The width and the height, where they are only once in the file.
    for (file, at) in [(GREY_PNG, 16), (GREY_PNG, 20), (LOSSY_WEBP, 26), (LOSSY_WEBP, 28)] {
        let bytes = if file == GREY_PNG { 4 } else { 2 };
        assert_eq!(size(&with(file, at, &vec![0; bytes])), None, "{at}");
    }
}

#[test]
fn frames_count_beyond_the_picture() {
    // How wide the last frame of each is, which begins 8 pixels from the left.
    let png = last(MOVING_PNG, b"fcTL") + 8;
    let gif = last(MOVING_GIF, b"\x21\xf9\x04") + 13;
    let webp = last(MOVING_WEBP, b"ANMF") + 14;
    let wide = [
        with(MOVING_PNG, png, &5000_u32.to_be_bytes()),
        with(MOVING_GIF, gif, &5000_u16.to_le_bytes()),
        with(MOVING_WEBP, webp, &4999_u32.to_le_bytes()[..3]),
    ];
    // And how far from the top it begins; 10 or 11 pixels of it follow.
    let far = [
        with(MOVING_PNG, png + 12, &1000_u32.to_be_bytes()),
        with(MOVING_GIF, gif - 2, &1000_u16.to_le_bytes()),
        with(MOVING_WEBP, webp - 3, &500_u32.to_le_bytes()[..3]),
    ];
    assert_eq!(wide.map(|file| size(&file)), [Some((5008, 21)); 3]);
    assert_eq!(
        far.map(|file| size(&file)),
        [Some((33, 1010)), Some((33, 1010)), Some((33, 1011))]
    );
    // There is no more than all.
    let endless = with(MOVING_PNG, png + 8, &[0xff; 4]);
    assert_eq!(size(&endless), Some((u32::MAX, 21)));

    // Two bits beside the size are about something else.
    let scaled = with(LOSSY_WEBP, 26, &(33_u16 | 0x4000).to_le_bytes());
    assert_eq!(size(&scaled), Some((33, 21)));
    // The picture itself is no frame, but counts as well.
    let still = last(CLEAR_WEBP, b"\x9d\x01\x2a") + 3;
    assert_eq!(
        size(&with(CLEAR_WEBP, still, &5000_u16.to_le_bytes())),
        Some((5000, 21))
    );
}

#[test]
fn what_comes_after_the_end_does_not_count() {
    let frame = last(MOVING_PNG, b"fcTL") - 4;
    let mut chunk = MOVING_PNG[frame..frame + 38].to_vec();
    chunk[12..16].copy_from_slice(&5000_u32.to_be_bytes());
    assert_eq!(size(&[MOVING_PNG, &chunk].concat()), Some((33, 21)));

    let frame = last(MOVING_GIF, b"\x21\xf9\x04") + 8;
    let mut image = MOVING_GIF[frame..].to_vec();
    image[5..7].copy_from_slice(&5000_u16.to_le_bytes());
    assert_eq!(size(&[MOVING_GIF, &image].concat()), Some((33, 21)));
}

#[test]
fn a_file_that_does_not_say_its_size_has_none() {
    assert_eq!(size(&with(GREY_PNG, 12, b"tEXt")), None);
    assert_eq!(size(&with(LOSSY_WEBP, 12, b"EXIF")), None);
    assert_eq!(size(&with(LOSSY_WEBP, 23, &[0])), None);
    let lossless: &[u8] = include_bytes!("pictures/lossless.webp");
    assert_eq!(size(&with(lossless, 20, &[0])), None);
}

/// The beginning of a JPEG, what comes between that and its first scan, piece
/// by piece, and the rest.
pub fn segments(file: &[u8]) -> Vec<Vec<u8>> {
    let mut segments = vec![file[..2].to_vec()];
    let mut at = 2;
    while file[at + 1] != 0xda {
        let length = usize::from(u16::from_be_bytes([file[at + 2], file[at + 3]]));
        segments.push(file[at..at + 2 + length].to_vec());
        at += 2 + length;
    }
    segments.push(file[at..].to_vec());
    segments
}

#[test]
fn a_jpeg_has_one_size_before_its_first_scan() {
    let plain = segments(PLAIN_JPEG);
    let frame = plain.iter().position(|segment| segment[1] == 0xc0).unwrap();
    let scan = plain.len() - 1;
    let said = Some((33, 21));

    // After the tables, of which some have a number like that of a frame.
    let mut late = plain.clone();
    let header = late.remove(frame);
    late.insert(scan - 1, header.clone());
    assert_eq!(size(&late.concat()), said);

    // Between the segments, and before them, there can be other bytes.
    let mut loose = plain.clone();
    loose.insert(frame, b"\xff\x00\xd8\x00\xff\xd0\xff\x01\xff\xff\xff".to_vec());
    assert_eq!(size(&loose.concat()), said);

    let without = |number: usize| {
        let mut rest = plain.clone();
        rest.remove(number);
        size(&rest.concat())
    };
    assert_eq!(without(frame), None);
    assert_eq!(without(scan), None);

    // Whoever unpacks it could take either of two.
    for at in [frame, scan] {
        let mut twice = plain.clone();
        let mut other = header.clone();
        other[5..9].copy_from_slice(&[0xff; 4]);
        twice.insert(at, other);
        assert_eq!(size(&twice.concat()), None);
    }
    // After the scan nobody looks for one, nor after the end.
    assert_eq!(size(&[PLAIN_JPEG, &header].concat()), said);
    let mut ended = plain.clone();
    ended.insert(frame + 1, b"\xff\xd9".to_vec());
    assert_eq!(size(&ended.concat()), None);
    // This one ends before it has said how large it is.
    let mut short = plain;
    short[frame][3] = 5;
    assert_eq!(size(&short.concat()), None);
}

#[test]
fn a_long_picture_stays_as_wide_as_it_can() {
    let most = Most {
        long: 1600,
        short: 1080,
        side: 16_000,
    };
    for (old, new) in [
        ((1600, 1600), (1600, 1600)),
        ((1, 1), (1, 1)),
        // By the long side, and by the short one.
        ((4000, 3000), (1600, 1200)),
        ((4000, 2000), (2160, 1080)),
        ((12_000, 1080), (12_000, 1080)),
        ((3200, 1440), (2400, 1080)),
        // Not even so.
        ((20_000, 1000), (16_000, 800)),
        ((u32::MAX, 1), (16_000, 1)),
        ((u32::MAX, u32::MAX), (1600, 1600)),
        // To the nearest pixel.
        ((1601, 1500), (1600, 1499)),
        ((1601, 1601), (1600, 1600)),
        ((3203, 2001), (1729, 1080)),
    ] {
        assert_eq!(most.fit(old), new);
        assert_eq!(most.fit((old.1, old.0)), (new.1, new.0));
        assert_eq!(most.holds(old), old == new);
        assert!(most.holds(new));
    }
}

#[test]
fn the_app_shows_only_so_much() {
    let picture = |kind, width, height| Picture { kind, width, height };
    let wide = u32::try_from(MAX_IMAGE_PIXELS / 10_000).unwrap();
    assert!(picture(Kind::Jpeg, wide, 10_000).is_bearable());
    assert!(!picture(Kind::Jpeg, wide, 10_001).is_bearable());
    assert!(!picture(Kind::Jpeg, u32::MAX, u32::MAX).is_bearable());

    for kind in [Kind::Jpeg, Kind::Png, Kind::WebP] {
        for (long, short, is_small) in [
            (800, 800, true),
            (801, 288, true),
            (801, 289, false),
            (4096, 288, true),
            (4097, 1, false),
        ] {
            assert_eq!(picture(kind, long, short).is_small(), is_small);
            assert_eq!(picture(kind, short, long).is_small(), is_small);
        }
    }
    // One in a list does not move.
    assert!(!picture(Kind::Gif, 1, 1).is_small());
}
