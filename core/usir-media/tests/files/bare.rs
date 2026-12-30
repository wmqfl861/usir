// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures named `camera` in `pictures/` have in them what cameras and
//! programs write besides the picture. Each such thing says `hidden`
//! somewhere, and nobody ever took them: the place is made up.

use std::collections::BTreeSet;
use std::io::{self, Cursor, ErrorKind, Read, Seek, SeekFrom, Write};
use std::iter;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use usir_media::bare::Bare;
use usir_media::orientation::Orientation;
use usir_media::picture::{Kind, Picture};
use usir_media::profile;

use crate::pictures::segments;
use crate::profile::written;

const JPEG: &[u8] = include_bytes!("pictures/camera.jpg");
const JPEG_IN_STEPS: &[u8] = include_bytes!("pictures/camera-steps.jpg");
const GREY_JPEG: &[u8] = include_bytes!("pictures/camera-grey.jpg");
const PNG: &[u8] = include_bytes!("pictures/camera.png");
const MOVING_PNG: &[u8] = include_bytes!("pictures/camera-moves.png");
const MOVING_GIF: &[u8] = include_bytes!("pictures/camera-moves.gif");
const WEBP: &[u8] = include_bytes!("pictures/camera.webp");
const LOSSLESS_WEBP: &[u8] = include_bytes!("pictures/camera-lossless.webp");
const MOVING_WEBP: &[u8] = include_bytes!("pictures/camera-moves.webp");

const ALL: [&[u8]; 9] = [
    JPEG,
    JPEG_IN_STEPS,
    GREY_JPEG,
    PNG,
    MOVING_PNG,
    MOVING_GIF,
    WEBP,
    LOSSLESS_WEBP,
    MOVING_WEBP,
];

/// The new file.
fn bare(file: &[u8]) -> io::Result<Vec<u8>> {
    let mut bare = Bare::of(Cursor::new(file))?;
    let mut new = Vec::new();
    bare.read_to_end(&mut new)?;
    assert_eq!(new.len() as u64, bare.size());
    Ok(new)
}

fn has(file: &[u8], part: &[u8]) -> bool {
    file.windows(part.len()).any(|window| window == part)
}

/// What a file is made of, one after the other.
fn parts(file: &[u8]) -> Vec<String> {
    let mut parts = Vec::new();
    let mut at;
    match file {
        [0xff, 0xd8, ..] => {
            at = 2;
            while file[at + 1] != 0xd9 {
                let marker = file[at + 1];
                at += 2 + usize::from(u16::from_be_bytes([file[at + 2], file[at + 3]]));
                while marker == 0xda && !(file[at] == 0xff && !matches!(file[at + 1], 0 | 0xd0..=0xd7)) {
                    at += 1;
                }
                parts.push(format!("{marker:x}"));
            }
            at += 2;
        }
        [0x89, ..] => {
            at = 8;
            while at < file.len() {
                parts.push(String::from_utf8(file[at + 4..at + 8].to_vec()).unwrap());
                at += 12 + u32::from_be_bytes(*file[at..].first_chunk().unwrap()) as usize;
            }
        }
        [b'G', ..] => {
            let blocks = |mut at: usize| {
                while file[at] != 0 {
                    at += 1 + usize::from(file[at]);
                }
                at + 1
            };
            let colors = |flags: u8| if flags & 0x80 == 0 { 0 } else { 6 << (flags & 7) };
            at = 13 + colors(file[10]);
            while file[at] != b';' {
                let (kind, begin) = match file[at..] {
                    [b'!', kind, ..] => (format!("{kind:x}"), at + 2),
                    _ => ("frame".to_owned(), at + 11 + colors(file[at + 9])),
                };
                at = blocks(begin);
                parts.push(kind);
            }
            at += 1;
        }
        _ => {
            at = 12;
            while at < file.len() {
                let length = u32::from_le_bytes(*file[at + 4..].first_chunk().unwrap()) as usize;
                let kind = String::from_utf8(file[at..at + 4].to_vec()).unwrap();
                at += match &kind[..] {
                    // What is in it follows.
                    "ANMF" => 8 + 16,
                    _ => 8 + length + length % 2,
                };
                parts.push(kind);
            }
        }
    }
    // There is nothing behind the last one.
    assert_eq!(at, file.len());
    parts
}

/// The pixels of all frames, each with where it is and how long it stays, as
/// other programs unpack them.
fn frames(file: &[u8]) -> Vec<(Vec<u8>, [u32; 4])> {
    match file {
        [0xff, ..] => {
            let pixels = jpeg_decoder::Decoder::new(file).decode().unwrap();
            vec![(pixels, [0; 4])]
        }
        [0x89, ..] => {
            let mut reader = png::Decoder::new(Cursor::new(file)).read_info().unwrap();
            let count = reader
                .info()
                .animation_control()
                .map_or(1, |control| control.num_frames);
            let frame = |_| {
                let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
                reader.next_frame(&mut pixels).unwrap();
                let control = reader.info().frame_control;
                let place = control.map(|it| [it.x_offset, it.y_offset, it.delay_num.into(), it.dispose_op as u32]);
                (pixels, place.unwrap_or_default())
            };
            (0..count).map(frame).collect()
        }
        [b'G', ..] => {
            let mut options = gif::DecodeOptions::new();
            options.set_color_output(gif::ColorOutput::RGBA);
            let mut decoder = options.read_info(file).unwrap();
            let mut frames = Vec::new();
            while let Some(frame) = decoder.read_next_frame().unwrap() {
                let place = [frame.left, frame.top, frame.delay, frame.dispose as u16].map(u32::from);
                frames.push((frame.buffer.to_vec(), place));
            }
            frames
        }
        _ => {
            let mut decoder = image_webp::WebPDecoder::new(Cursor::new(file)).unwrap();
            let mut pixels = vec![0; decoder.output_buffer_size().unwrap()];
            if !decoder.is_animated() {
                decoder.read_image(&mut pixels).unwrap();
                return vec![(pixels, [0; 4])];
            }
            let count = decoder.num_frames();
            let frame = |_| {
                let stays = decoder.read_frame(&mut pixels).unwrap();
                (pixels.clone(), [stays, 0, 0, 0])
            };
            (0..count).map(frame).collect()
        }
    }
}

#[test]
fn nothing_is_left_but_the_picture() {
    let tables = "db db c0 c4 c4 c4 c4 da";
    for (number, (old, expected)) in ALL
        .into_iter()
        .zip([
            format!("e0 e1 e2 {tables}"),
            "e0 e1 e2 db db c2 c4 c4 da c4 da c4 da c4 da c4 da c4 da da c4 da c4 da c4 da".to_owned(),
            "e0 e1 db c0 c4 c4 da".to_owned(),
            "IHDR iCCP IDAT IEND".to_owned(),
            "IHDR acTL fcTL IDAT fcTL fdAT fcTL fdAT IEND".to_owned(),
            "ff f9 frame f9 frame f9 frame".to_owned(),
            "VP8X ICCP ALPH VP8  EXIF".to_owned(),
            "VP8X ICCP VP8L EXIF".to_owned(),
            "VP8X ICCP ANIM ANMF ALPH VP8  ANMF ALPH VP8  ANMF ALPH VP8 ".to_owned(),
        ])
        .enumerate()
    {
        let new = bare(old).unwrap();
        assert!(has(old, b"hidden") && !has(&new, b"hidden"), "{number}");
        assert_eq!(parts(&new).join(" "), expected, "{number}");
        assert_eq!(frames(&new), frames(old), "{number}");
        // There is nothing more to take away.
        assert_eq!(bare(&new).unwrap(), new, "{number}");
    }
}

#[test]
fn a_picture_says_which_way_up_it_is() {
    let picture = |kind| Picture {
        kind,
        width: 33,
        height: 21,
    };
    for (old, kind, turned, moves) in [
        (JPEG, Kind::Jpeg, 6, false),
        (JPEG_IN_STEPS, Kind::Jpeg, 3, false),
        (GREY_JPEG, Kind::Jpeg, 8, false),
        // Its EXIF says 8, but nobody turns a PNG file.
        (PNG, Kind::Png, 1, false),
        (MOVING_PNG, Kind::Png, 1, true),
        (MOVING_GIF, Kind::Gif, 1, true),
        (WEBP, Kind::WebP, 5, false),
        (LOSSLESS_WEBP, Kind::WebP, 6, false),
        (MOVING_WEBP, Kind::WebP, 1, true),
    ] {
        let expected = Orientation::of(&exif(turned));
        for file in [old, &bare(old).unwrap()] {
            let bare = Bare::of(Cursor::new(file)).unwrap();
            assert_eq!(bare.picture(), picture(kind));
            assert_eq!(Picture::of(file), Some(picture(kind)));
            assert_eq!((bare.orientation(), bare.moves()), (expected, moves));
            assert!(!bare.has_own_colors());
        }
    }
}

/// An EXIF that says nothing but this.
fn exif(orientation: u8) -> [u8; 26] {
    let mut exif = *b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\0\0\0\0\0\0\0";
    exif[19] = orientation;
    exif
}

/// Whatever the old file says in these places, the new one has the same.
#[test]
fn what_the_new_file_says_itself() {
    let new = bare(JPEG).unwrap();
    let segments = segments(&new);
    assert_eq!(segments[1], b"\xff\xe0\0\x10JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    assert_eq!(segments[2], [&b"\xff\xe1\0\x22Exif\0\0"[..], &exif(6)].concat());
    assert!(new.ends_with(b"\xff\xd9"));

    let new = bare(WEBP).unwrap();
    assert!(new.ends_with(&[&b"EXIF\x1a\0\0\0"[..], &exif(5)].concat()));
    assert_eq!(new[4..8], (new.len() as u32 - 8).to_le_bytes());
    // That there is something clear, a profile and an EXIF; no XMP.
    assert_eq!(new[12..21], *b"VP8X\x0a\0\0\0\x38");
    assert_eq!(bare(LOSSLESS_WEBP).unwrap()[20], 0x28);
    assert_eq!(bare(MOVING_WEBP).unwrap()[20], 0x32);
}

#[test]
fn the_new_file_reads_like_any_other() {
    for old in ALL {
        let new = bare(old).unwrap();
        let mut file = Bare::of(Cursor::new(old)).unwrap();
        let mut read = Vec::new();
        let mut piece = [0; 7];
        while let count @ 1.. = file.read(&mut piece).unwrap() {
            read.extend_from_slice(&piece[..count]);
        }
        assert_eq!(read, new);
        // From any place on.
        for at in 0..new.len() {
            let from_end = at as i64 - new.len() as i64;
            for from in [SeekFrom::Start(at as u64), SeekFrom::End(from_end)] {
                assert_eq!(file.seek(from).unwrap(), at as u64);
                let mut some = [0; 5];
                let count = file.read(&mut some).unwrap();
                assert!(count > 0 && new[at..].starts_with(&some[..count]), "{at}");
                assert_eq!(file.stream_position().unwrap(), (at + count) as u64);
            }
        }
        file.rewind().unwrap();
        assert_eq!(file.seek(SeekFrom::Current(3)).unwrap(), 3);
        assert_eq!(
            file.seek(SeekFrom::Current(-4)).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert_eq!(file.stream_position().unwrap(), 3);
        // There is nothing behind its end.
        for behind in [0, 1, u64::MAX >> 1] {
            file.seek(SeekFrom::Start(new.len() as u64 + behind)).unwrap();
            assert_eq!(file.read(&mut piece).unwrap(), 0);
        }
        assert_eq!(file.read(&mut []).unwrap(), 0);
    }
}

/// A file that has become shorter meanwhile.
#[test]
fn a_file_that_goes_away_is_an_error() {
    struct Goes(Cursor<&'static [u8]>, usize);
    impl Read for Goes {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.1 = self.1.wrapping_sub(1);
            if self.1 < 1 << 20 { self.0.read(buffer) } else { Ok(0) }
        }
    }
    impl Seek for Goes {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.0.seek(to)
        }
    }
    // It is all read once, and then a second time.
    let mut file = Bare::of(Goes(Cursor::new(JPEG), 1)).unwrap();
    let error = file.read_to_end(&mut Vec::new()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
}

/// Nobody takes what is there of it for all of the picture.
#[test]
fn a_file_that_cannot_be_read_is_an_error() {
    /// From this place on.
    struct Breaks(Cursor<&'static [u8]>, u64);
    impl Read for Breaks {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            match self.1.saturating_sub(self.0.position()) as usize {
                0 => Err(ErrorKind::PermissionDenied.into()),
                left => {
                    let most = left.min(buffer.len());
                    self.0.read(&mut buffer[..most])
                }
            }
        }
    }
    impl Seek for Breaks {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.0.seek(to)
        }
    }
    for file in ALL {
        let whole = bare(file).unwrap();
        let mut is_known = 0;
        for at in 0..file.len() {
            match Bare::of(Breaks(Cursor::new(file), at as u64)) {
                Err(error) => assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{at}"),
                Ok(mut new) => {
                    is_known += 1;
                    let mut bytes = Vec::new();
                    match new.read_to_end(&mut bytes) {
                        Err(error) => assert_eq!(error.kind(), ErrorKind::PermissionDenied, "{at}"),
                        Ok(_) => assert!(bytes == whole, "{at}"),
                    }
                }
            }
        }
        assert!(is_known < file.len() / 2);
    }
}

/// Whatever is wrong with a file: this ends, and what comes out of it stays as
/// it is.
#[test]
fn a_broken_file_gives_nothing_or_a_picture() {
    let check = |file: &[u8]| match bare(file) {
        Ok(new) => {
            assert_eq!(bare(&new).unwrap(), new);
            assert!(Picture::of(&new).is_some());
            true
        }
        Err(error) => {
            assert!([ErrorKind::InvalidData, ErrorKind::UnexpectedEof].contains(&error.kind()));
            false
        }
    };
    let mut seen = BTreeSet::new();
    for file in ALL {
        for length in 0..file.len() {
            seen.insert(check(&file[..length]));
            assert!(!bare(&file[..length]).is_ok_and(|new| has(&new, b"hidden")));
        }
        let mut file = file.to_vec();
        for at in 0..file.len() {
            let byte = file[at];
            for other in [0, byte ^ 1, byte ^ 0x80, 0xff] {
                file[at] = other;
                seen.insert(check(&file));
            }
            file[at] = byte;
        }
    }
    assert_eq!(seen, BTreeSet::from([false, true]));
}

/// A picture in a JPEG file without anything besides.
const PLAIN_JPEG: &[u8] = include_bytes!("pictures/plain.jpg");

/// A segment of a JPEG file.
fn segment(marker: u8, bytes: &[u8]) -> Vec<u8> {
    let length = (bytes.len() + 2) as u16;
    [&[0xff, marker], &length.to_be_bytes()[..], bytes].concat()
}

/// Its beginning, its tables, its header, more tables, and the rest: what
/// `change` makes of them, one segment each.
fn changed(change: impl FnOnce(&mut Vec<Vec<u8>>)) -> io::Result<Vec<u8>> {
    let mut all = segments(PLAIN_JPEG);
    change(&mut all);
    bare(&all.concat())
}

/// Where the first segment with this marker stands.
fn place(segments: &[Vec<u8>], marker: u8) -> usize {
    segments.iter().position(|segment| segment[1] == marker).unwrap()
}

const FRAME: u8 = 0xc0;
const CODES: u8 = 0xc4;
const STEPS: u8 = 0xdb;
const SCAN: u8 = 0xda;

#[test]
fn a_jpeg_has_only_what_belongs_there() {
    let plain = bare(PLAIN_JPEG).unwrap();
    let same = |segment: Vec<u8>| {
        // It stands in front of the first scan.
        let new = changed(|all| all.insert(all.len() - 1, segment)).unwrap();
        assert_eq!(parts(&new), parts(&plain));
        assert_eq!(new, plain);
    };
    // Remarks, what programs write, and how many lines there are.
    for marker in (0xe0..=0xef).chain([0xfe, 0xdc]) {
        same(segment(marker, b"hidden"));
    }
    same(segment(0xe1, b"http://ns.adobe.com/xap/1.0/\0hidden"));
    same(segment(0xee, b"Adobe"));
    // Bytes between the segments, and markers that stand alone.
    same(b"hidden".to_vec());
    same(vec![0xff, 0x01, 0xff, 0xd0, 0xff, 0x00, 0xff, 0xff, 0xff]);

    let refused = |segment: Vec<u8>| {
        let error = changed(|all| all.insert(all.len() - 1, segment)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    };
    // A second picture, and pictures of other kinds.
    let all = segments(PLAIN_JPEG);
    refused(all[place(&all, FRAME)].clone());
    for marker in [
        0xc3, 0xc5, 0xc8, 0xc9, 0xca, 0xcc, 0xcf, 0xde, 0xdf, 0xf0, 0xfd, 0x02, 0xbf, 0xd8,
    ] {
        refused(segment(marker, &[0; 4]));
    }
    refused(vec![0xff, 0xfe, 0, 1]);
    refused(vec![0xff, 0xfe, 0, 0]);

    // What says how to read the rest: only its own kind of note does, and the
    // first one, as for everybody else.
    let first = |notes: &[Vec<u8>]| {
        let new = changed(|all| {
            all.splice(1..2, notes.iter().cloned());
        });
        segments(&new.unwrap())[1].clone()
    };
    let exif = |number| segment(0xe1, &[&b"Exif\0\0"[..], &exif(number)].concat());
    assert_eq!(segments(PLAIN_JPEG)[1][..10], *b"\xff\xe0\0\x10JFIF\0\x01");
    assert_eq!(first(&[segment(0xe0, b"JFXX\0\x10")])[1], STEPS);
    assert_eq!(first(&[exif(6), exif(3)]), exif(6));
}

#[test]
fn a_jpeg_has_tables_and_nothing_in_them() {
    let table = |kind: u8, counts: [u8; 16], codes: usize| {
        let mut table = vec![kind];
        table.extend_from_slice(&counts);
        table.resize(17 + codes, 7);
        table
    };
    let mut one = [0; 16];
    one[15] = 3;
    let mut many = [16; 16];
    let codes = table(0x13, one, 3);
    let steps = |kind: u8, bytes: usize| [vec![kind], vec![9; bytes]].concat();
    for (marker, bytes, is_whole) in [
        (CODES, codes.clone(), true),
        (CODES, [codes.clone(), codes.clone()].concat(), true),
        (CODES, vec![], true),
        (CODES, table(0x03, many, 256), true),
        (CODES, [&codes[..], &[0]].concat(), false),
        (CODES, codes[..19].to_vec(), false),
        (CODES, table(0x04, one, 3), false),
        (CODES, table(0x20, one, 3), false),
        (
            CODES,
            {
                many[15] = 17;
                table(0, many, 257)
            },
            false,
        ),
        (STEPS, steps(0x03, 64), true),
        (STEPS, steps(0x13, 128), true),
        (STEPS, [steps(0, 64), steps(0x11, 128)].concat(), true),
        (STEPS, steps(0, 65), false),
        (STEPS, steps(0x10, 64), false),
        (STEPS, steps(0, 63), false),
        (STEPS, steps(0x04, 64), false),
        (STEPS, steps(0x20, 64), false),
        // After how many blocks the pixels can be read anew.
        (0xdd, vec![0, 4], true),
        (0xdd, vec![0, 4, 0], false),
        (0xdd, vec![0], false),
    ] {
        let new = changed(|all| all.insert(2, segment(marker, &bytes)));
        assert_eq!(new.is_ok(), is_whole, "{marker:x} {bytes:x?}");
        if let Ok(new) = new {
            assert!(has(&new, &segment(marker, &bytes)));
        }
    }
}

#[test]
fn a_jpeg_has_one_picture_that_programs_can_read() {
    let with_frame = |marker: u8, bytes: &[u8]| {
        changed(|all| {
            let frame = place(all, FRAME);
            all[frame] = segment(marker, bytes);
        })
    };
    let color = |number, samples| [number, samples, 0];
    let three = [color(1, 0x22), color(2, 0x11), color(3, 0x11)].concat();
    let header = |bits: u8, colors: &[u8]| {
        let count = (colors.len() / 3) as u8;
        [&[bits, 0, 21, 0, 33, count], colors].concat()
    };
    let four = [&three[..], &color(4, 0x22)].concat();
    for (marker, bytes, is_known) in [
        (0xc0, header(8, &three), true),
        (0xc1, header(8, &three), true),
        (0xc2, header(8, &three), true),
        (0xc0, header(8, &three[..3]), true),
        (0xc0, header(8, &four), true),
        (0xc0, header(8, &three[..6]), false),
        (0xc0, header(8, &[&four[..], &three[..3]].concat()), false),
        (0xc1, header(12, &three), false),
        (0xc0, header(8, &color(1, 0x44)), true),
        (0xc0, header(8, &color(1, 0x51)), false),
        (0xc0, header(8, &color(1, 0x15)), false),
        (0xc0, header(8, &color(1, 0x01)), false),
        (0xc0, header(8, &color(1, 0x10)), false),
        (0xc0, header(8, &[1, 0x11, 3]), true),
        (0xc0, header(8, &[1, 0x11, 4]), false),
        (0xc0, [header(8, &three), vec![0]].concat(), false),
        (0xc0, vec![8, 0, 0, 0, 33, 1, 1, 0x11, 0], false),
        (0xc0, vec![8, 0, 21, 0, 0, 1, 1, 0x11, 0], false),
        (0xc0, vec![], false),
    ] {
        assert_eq!(with_frame(marker, &bytes).is_ok(), is_known, "{marker:x} {bytes:x?}");
    }
    let without = |marker: u8| {
        changed(|all| {
            all.remove(place(all, marker));
        })
    };
    assert!(without(FRAME).is_err() && without(SCAN).is_err());
    assert!(without(CODES).is_ok());

    // Its header comes first, and there is no other one, whether anybody can
    // read that or not.
    let later = changed(|all| {
        let frame = all.remove(place(all, FRAME));
        let pixels = all.last_mut().unwrap();
        let end = pixels.split_off(pixels.len() - 2);
        assert_eq!(end, [0xff, 0xd9]);
        all.extend([frame, end]);
    });
    assert!(later.is_err());
    for other in [header(8, &three), header(12, &three)] {
        for behind in [0, 1] {
            let two = changed(|all| all.insert(place(all, FRAME) + behind, segment(FRAME, &other)));
            assert!(two.is_err(), "{other:x?}");
        }
    }
}

#[test]
fn the_pixels_of_a_jpeg_stay_as_they_are() {
    let plain = bare(PLAIN_JPEG).unwrap();
    let rest = segments(PLAIN_JPEG).pop().unwrap();
    // The header of the scan has 14 bytes, and the end two.
    let (header, pixels) = rest[..rest.len() - 2].split_at(14);
    let with_scan = |header: &[u8], pixels: &[u8]| changed(|all| *all.last_mut().unwrap() = [header, pixels].concat());
    let scanned = |new: &[u8]| segments(new).pop().unwrap()[14..].to_vec();

    // Pixels can be read anew behind these, and 0xff is one of theirs when
    // nothing follows it.
    let all = b"\x01\xff\0\xff\xd0\x02\xff\xd7\xff\0\xff\0\x03";
    let new = with_scan(header, &[&all[..], b"\xff\xd9hidden"].concat()).unwrap();
    assert_eq!(scanned(&new), [&all[..], b"\xff\xd9"].concat());
    // One that breaks off gets an end.
    for (end, kept) in [
        (&b"\x01\x02"[..], &b"\x01\x02"[..]),
        (b"\x01\xff", b"\x01"),
        (b"\x01\xff\0", b"\x01\xff\0"),
        (b"", b""),
    ] {
        let new = with_scan(header, end).unwrap();
        assert_eq!(scanned(&new), [kept, b"\xff\xd9"].concat(), "{end:x?}");
    }
    // Any number of 0xff can stand in front of a marker.
    for fill in 0..4 {
        let end = [&vec![0xff; fill][..], b"\xff\xd9"].concat();
        assert_eq!(with_scan(header, &[pixels, &end].concat()).unwrap(), plain);
        let more = [&vec![0xff; fill][..], &segment(0xfe, b"hidden"), &end].concat();
        assert_eq!(with_scan(header, &[pixels, &more].concat()).unwrap(), plain);
        // Also among the pixels, before one that belongs to them.
        let among = [&b"\x01"[..], &vec![0xff; fill], b"\xff\xd1\x02\xff\xd9"].concat();
        assert_eq!(
            scanned(&with_scan(header, &among).unwrap()),
            b"\x01\xff\xd1\x02\xff\xd9"
        );
    }

    // The header says how many colours follow, two bytes for each.
    for (header, is_whole) in [
        (segment(SCAN, &[1, 1, 0, 0, 63, 0]), true),
        (segment(SCAN, &[4, 1, 0, 2, 0, 3, 0, 4, 0, 0, 63, 0]), true),
        (segment(SCAN, &[5, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 0, 63, 0]), false),
        (segment(SCAN, &[1, 1, 0, 0, 63, 0, 0]), false),
        (segment(SCAN, &[2, 1, 0, 0, 63, 0]), false),
        (segment(SCAN, &[0, 0, 63, 0]), false),
        (segment(SCAN, &[]), false),
    ] {
        assert_eq!(with_scan(&header, b"\x01\xff\xd9").is_ok(), is_whole, "{header:x?}");
    }
    // More scans, up to a hundred.
    let again = [header, b"\x01"].concat();
    for (count, is_borne) in [(100, true), (101, false)] {
        assert_eq!(with_scan(&again.repeat(count), b"\xff\xd9").is_ok(), is_borne);
    }
}

#[test]
fn a_jpeg_says_what_its_colors_mean() {
    let piece =
        |number: u8, count: u8, bytes: &[u8]| segment(0xe2, &[b"ICC_PROFILE\0", &[number, count][..], bytes].concat());
    // The segments that the new file has of them.
    let kept = |pieces: Vec<Vec<u8>>| {
        let new = changed(|all| {
            all.splice(1..1, pieces);
        });
        let all = segments(&new.unwrap());
        all.into_iter().filter(|segment| segment[1] == 0xe2).collect::<Vec<_>>()
    };
    let colors = written(4, b"RGB ", 5);
    let whole = vec![piece(1, 1, &profile::bare(&colors, b"RGB ").unwrap())];
    assert_eq!(kept(vec![piece(1, 1, &colors)]), whole);
    assert_eq!(kept(whole.clone()), whole);
    // In pieces, in any order, and with something behind it.
    let two = vec![
        piece(2, 2, &[&colors[90..], b"hidden"].concat()),
        piece(1, 2, &colors[..90]),
    ];
    assert_eq!(kept(two), whole);
    // It has several pieces only when it is long.
    let pieces = |profile: &[u8]| {
        let pieces = profile.chunks(65519).collect::<Vec<_>>();
        let count = pieces.len() as u8;
        let pieces = pieces.into_iter().zip(1..);
        pieces
            .map(|(bytes, number)| piece(number, count, bytes))
            .collect::<Vec<_>>()
    };
    let shortest = profile::bare(&written(4, b"RGB ", 0), b"RGB ").unwrap().len();
    for (length, count) in [(65516, 1), (65520, 2), (131_036, 2), (131_040, 3), (1 << 20, 17)] {
        let long = written(4, b"RGB ", (length - shortest) / 2);
        let new = profile::bare(&long, b"RGB ").unwrap();
        assert_eq!((new.len(), pieces(&new).len()), (length, count));
        assert_eq!(kept(pieces(&long)), pieces(&new));
    }

    let nothing = Vec::<Vec<u8>>::new();
    let cut = colors[..colors.len() - 1].to_vec();
    let mut unnamed = colors.clone();
    unnamed[36] = b'x';
    for broken in [
        // For other colours than those of the picture.
        vec![piece(1, 1, &written(4, b"GRAY", 5))],
        vec![piece(1, 1, &written(4, b"CMYK", 5))],
        vec![piece(1, 1, &cut)],
        vec![piece(1, 1, &unnamed)],
        vec![piece(1, 1, &[])],
        // One that is missing, too many, twice there, or with a wrong number.
        vec![piece(1, 2, &colors)],
        vec![piece(1, 1, &colors), piece(1, 1, &colors)],
        vec![piece(1, 2, &colors), piece(2, 3, &colors)],
        vec![piece(0, 1, &colors)],
        vec![piece(2, 1, &colors)],
        vec![piece(0, 0, &colors)],
    ] {
        assert_eq!(kept(broken), nothing);
    }

    // Grey ones and those for printers have others.
    for (count, space) in [(1, b"GRAY"), (4, b"CMYK")] {
        let colors = (1..=count).flat_map(|number| [number, 0x11, 0]).collect::<Vec<_>>();
        let header = segment(FRAME, &[&[8, 0, 21, 0, 33, count], &colors[..]].concat());
        let new = changed(|all| {
            let frame = place(all, FRAME);
            all[frame] = header;
            all.insert(1, piece(1, 1, &written(2, space, 5)));
        });
        let colors = profile::bare(&written(2, space, 5), space).unwrap();
        assert!(has(&new.unwrap(), &piece(1, 1, &colors)));
    }

    // Whether the numbers are those of colours, and of ink or of light.
    for how in 0..=2 {
        let says = segment(0xee, &[&b"Adobe\0\x65\x80\0\0\x01"[..], &[how], b"hidden"].concat());
        let new = changed(|all| all.insert(1, says)).unwrap();
        assert!(has(
            &new,
            &segment(0xee, &[&b"Adobe\0\x64\0\0\0\0"[..], &[how]].concat())
        ));
    }
}

/// A chunk of a PNG file. Nobody looks at its checksum here.
fn chunk(kind: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    [
        &(bytes.len() as u32).to_be_bytes()[..],
        kind,
        bytes,
        b"\x01\x02\x03\x04",
    ]
    .concat()
}

const PNG_BEGIN: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A PNG file of 33 by 21 pixels with these chunks in front of the pixels.
fn png(chunks: &[Vec<u8>]) -> Vec<u8> {
    let header = chunk(b"IHDR", b"\0\0\0\x21\0\0\0\x15\x08\x02\0\0\0");
    let (pixels, end) = (chunk(b"IDAT", b"pixels"), chunk(b"IEND", b""));
    [PNG_BEGIN, &header, &chunks.concat(), &pixels, &end].concat()
}

#[test]
fn a_png_has_only_what_belongs_there() {
    let plain = bare(&png(&[])).unwrap();
    assert_eq!(parts(&plain), ["IHDR", "IDAT", "IEND"]);
    // It has the end that every file has.
    assert!(plain.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82"));
    for (kind, length, is_kept) in [
        (b"PLTE", 768, true),
        (b"tRNS", 256, true),
        (b"gAMA", 4, true),
        (b"cHRM", 32, true),
        (b"sRGB", 1, true),
        (b"cICP", 4, true),
        (b"mDCV", 24, true),
        (b"cLLI", 8, true),
        (b"acTL", 8, true),
        (b"fcTL", 26, true),
        (b"fdAT", 9, true),
        // One that is longer than it can be has something else in it.
        (b"PLTE", 769, false),
        (b"tRNS", 257, false),
        (b"gAMA", 5, false),
        (b"cHRM", 33, false),
        (b"sRGB", 2, false),
        // Nor is one behind a name that says what nobody can read.
        (b"iCCP", 90, false),
        (b"iCCP", (4 << 20) + 1, false),
        (b"cICP", 5, false),
        (b"mDCV", 25, false),
        (b"cLLI", 9, false),
        (b"acTL", 9, false),
        (b"fcTL", 27, false),
        // What nobody needs.
        (b"tEXt", 9, false),
        (b"eXIf", 9, false),
        (b"tIME", 7, false),
        (b"pHYs", 9, false),
        (b"caBX", 9, false),
    ] {
        let extra = chunk(kind, &vec![0; length]);
        let new = bare(&png(std::slice::from_ref(&extra))).unwrap();
        assert_eq!(has(&new, &extra), is_kept, "{} {length}", String::from_utf8_lossy(kind));
        if !is_kept {
            assert_eq!(new, plain);
        }
    }

    // What everybody has to know, and nobody does.
    for kind in [b"IHDR", b"ABCD", b"CgBI"] {
        assert_eq!(
            bare(&png(&[chunk(kind, &[])])).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
    let header = &plain[8..33];
    let rest = &plain[33..];
    for broken in [
        [PNG_BEGIN, rest].concat(),
        [PNG_BEGIN, &chunk(b"tEXt", &[0; 13]), header, rest].concat(),
        [PNG_BEGIN, header, &chunk(b"IEND", b"")].concat(),
        [&PNG_BEGIN[..7], b"\r", header, rest].concat(),
        // Without a width, and without a height.
        [PNG_BEGIN, &header[..8], &[0; 4], &header[12..], rest].concat(),
        [PNG_BEGIN, &header[..12], &[0; 4], &header[16..], rest].concat(),
    ] {
        assert_eq!(bare(&broken).unwrap_err().kind(), ErrorKind::InvalidData);
    }
    let endless = [PNG_BEGIN, header, &chunk(b"IDAT", b"pixels")].concat();
    assert_eq!(bare(&endless).unwrap_err().kind(), ErrorKind::UnexpectedEof);
}

/// Bytes that nobody can pack any closer.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 1_u32;
    let next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as u8
    };
    iter::repeat_with(next).take(length).collect()
}

/// How a program packs a profile for a PNG file.
fn zipped(profile: &[u8]) -> Vec<u8> {
    let mut packed = ZlibEncoder::new(b"hidden\0\0".to_vec(), Compression::best());
    packed.write_all(profile).unwrap();
    chunk(b"iCCP", &packed.finish().unwrap())
}

#[test]
fn a_png_says_what_its_colors_mean() {
    // What programs read in the new file of a picture that has these chunks.
    let says = |picture: &[u8], chunks: &[Vec<u8>]| {
        let (begin, rest) = picture.split_at(33);
        let new = bare(&[begin, &chunks.concat(), rest].concat()).unwrap();
        assert!(!has(&new, b"hidden"));
        assert!(parts(&new).iter().filter(|&kind| kind == "iCCP").count() <= 1);
        let reader = png::Decoder::new(Cursor::new(new)).read_info().unwrap();
        reader.info().icc_profile.as_ref().map(|profile| profile.to_vec())
    };
    let grey = include_bytes!("pictures/grey.png");
    let clear = include_bytes!("pictures/clear.png");
    for (picture, right, wrong) in [(&clear[..], b"RGB ", b"GRAY"), (&grey[..], b"GRAY", b"RGB ")] {
        assert_eq!(says(picture, &[]), None);
        let old = written(4, right, 5);
        let new = profile::bare(&old, right);
        assert!(new.is_some());
        assert_eq!(says(picture, &[zipped(&old)]), new);
        assert_eq!(says(picture, &[zipped(&[&old[..], b"hidden"].concat())]), new);
        assert_eq!(says(picture, &[zipped(&written(4, wrong, 5))]), None);
        // The first that is one counts.
        let other = written(4, right, 7);
        assert_eq!(says(picture, &[zipped(b"other"), zipped(&old), zipped(&other)]), new);
        // It breaks off, has no name, or is packed in some other way.
        let whole = zipped(&old);
        let packed = &whole[8..whole.len() - 4];
        for broken in [
            &packed[..packed.len() / 2],
            &packed[..6],
            &packed[..7],
            &packed[..8],
            b"",
            &packed[6..],
            &[b"name\0\x01", &packed[8..]].concat(),
            &[&[b'x'; 80][..], &packed[6..]].concat(),
        ] {
            assert_eq!(says(picture, &[chunk(b"iCCP", broken)]), None, "{broken:x?}");
        }
        let long = [&[b'x'; 79][..], &packed[6..]].concat();
        assert_eq!(says(picture, &[chunk(b"iCCP", &long)]), new);
    }
    // Some thousand bytes can stand for a great many.
    let colors = written(4, b"RGB ", 5);
    let long = zipped(&[&colors[..], &[0; 5 << 20]].concat());
    assert!(long.len() < 10_000);
    assert!(says(clear, &[long]).is_some());
    let long = written(4, b"RGB ", 2 << 20);
    assert_eq!(says(clear, &[zipped(&long)]), None);
    // Those that take a great many themselves are not looked at.
    let long = zipped(&[colors, noise(5 << 20)].concat());
    assert!(long.len() > 4 << 20);
    assert_eq!(says(clear, &[long]), None);
}

#[test]
fn a_png_can_have_colors_of_its_own() {
    let profile = zipped(&written(4, b"RGB ", 5));
    let of = |colors, curve| chunk(b"cICP", &[colors, curve, 0, 1]);
    for (chunks, is_so) in [
        (vec![], false),
        (vec![profile.clone()], false),
        // Those of sRGB.
        (vec![of(1, 13)], false),
        // Those of the screens of phones: the profile says the same.
        (vec![of(12, 13)], true),
        (vec![of(1, 1)], true),
        (vec![profile.clone(), of(12, 13)], false),
        (vec![of(12, 13), profile.clone()], false),
        // One that says nothing.
        (vec![chunk(b"iCCP", b"profile"), of(12, 13)], true),
        // Brighter than white, which no profile can say.
        (vec![of(9, 16)], true),
        (vec![of(9, 18), profile.clone()], true),
        (vec![of(1, 16), profile], true),
    ] {
        let bare = Bare::of(Cursor::new(png(&chunks))).unwrap();
        assert_eq!(bare.has_own_colors(), is_so, "{chunks:x?}");
    }
}

#[test]
fn a_png_that_moves_is_as_large_as_all_its_frames() {
    let frame = |size: (u32, u32), at: (u32, u32)| {
        let numbers = [7, size.0, size.1, at.0, at.1, 0x0001_0064, 0];
        chunk(b"fcTL", &numbers.map(u32::to_be_bytes).concat()[..26])
    };
    let picture = |chunks: &[Vec<u8>]| {
        let picture = Bare::of(Cursor::new(png(chunks))).unwrap().picture();
        (picture.width, picture.height)
    };
    assert_eq!(picture(&[frame((33, 21), (0, 0))]), (33, 21));
    assert_eq!(picture(&[frame((30, 2), (4, 30))]), (34, 32));
    assert_eq!(
        picture(&[frame((1, 9), (u32::MAX, 0)), frame((3, 3), (0, 0))]),
        (u32::MAX, 21)
    );
    // It only moves when there is a second one.
    let moves = |chunks: &[Vec<u8>]| Bare::of(Cursor::new(png(chunks))).unwrap().moves();
    let one = [chunk(b"acTL", &[0; 8]), frame((33, 21), (0, 0))];
    assert!(!moves(&one) && moves(&[chunk(b"fdAT", &[0; 9])]));
}

/// A GIF file of 33 by 21 pixels with these parts.
fn gif(parts: &[&[u8]]) -> Vec<u8> {
    [
        b"GIF89a\x21\0\x15\0\x80\0\0\0\0\0\xff\xff\xff",
        &parts.concat()[..],
        b";",
    ]
    .concat()
}

/// A frame of 33 by 21 pixels, and one with colours of its own that reaches
/// beyond them.
const FRAME_OF_GIF: &[u8] = b",\0\0\0\0\x21\0\x15\0\0\x02\x02\x44\x01\0";
const LARGE_FRAME: &[u8] =
    b",\x10\0\x01\0\x21\0\x15\0\x81\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x02\x02\x44\x01\x01\x05\0";
const HOW_LONG: &[u8] = b"!\xf9\x04\x05\x0a\0\x01\0";
const HOW_OFTEN: &[u8] = b"!\xff\x0bNETSCAPE2.0\x03\x01\x07\x01\0";

#[test]
fn a_gif_has_only_what_belongs_there() {
    let whole = gif(&[HOW_OFTEN, HOW_LONG, FRAME_OF_GIF, HOW_LONG, LARGE_FRAME]);
    assert_eq!(bare(&whole).unwrap(), whole);
    for extra in [
        // A remark, one of two blocks, and text to be written over it.
        &b"!\xfe\x06hidden\0"[..],
        b"!\xfe\x06hidden\x06hidden\0",
        b"!\x01\x0c\0\0\0\0\0\0\0\0\0\0\0\0\x06hidden\0",
        b"!\xab\0",
        // Of some program.
        b"!\xff\x0bXMP DataXMP\x03\x01\x07\x01\x06hidden\0",
        b"!\xff\0\0",
        // Of the one that says how often it repeats, something else.
        b"!\xff\x0bNETSCAPE2.0\x05\x02\x01\x02\x03\x04\0",
        b"!\xff\x0bNETSCAPE2.0\x04\x01\x07\x01\x01\0",
    ] {
        for at in 0..3 {
            let mut parts = vec![HOW_LONG, FRAME_OF_GIF];
            parts.insert(at, extra);
            assert_eq!(
                bare(&gif(&parts)).unwrap(),
                gif(&[HOW_LONG, FRAME_OF_GIF]),
                "{extra:x?}"
            );
        }
    }
    // The same by another name, and with something in it.
    let other = b"!\xff\x0bANIMEXTS1.0\x06hidden\x03\x01\x07\x01\0";
    assert_eq!(
        bare(&gif(&[other, FRAME_OF_GIF])).unwrap(),
        gif(&[HOW_OFTEN, FRAME_OF_GIF])
    );

    // It ends with `;`, with anything else that is no part of one, or never.
    let plain = gif(&[FRAME_OF_GIF]);
    let open = &plain[..plain.len() - 1];
    for end in [&b""[..], b";hidden", b"\0hidden", b"hidden"] {
        assert_eq!(bare(&[open, end].concat()).unwrap(), plain);
    }
    let old = [b"GIF87a", &plain[6..]].concat();
    assert_eq!(bare(&old).unwrap(), old);
    for (broken, kind) in [
        (gif(&[]), ErrorKind::InvalidData),
        (gif(&[HOW_LONG]), ErrorKind::InvalidData),
        (
            gif(&[b"!\xf9\x05\x05\x0a\0\x01\0\0", FRAME_OF_GIF]),
            ErrorKind::InvalidData,
        ),
        (
            gif(&[b"!\xf9\x04\x05\x0a\0\x01\x01\x01\0", FRAME_OF_GIF]),
            ErrorKind::InvalidData,
        ),
        ([b"GIF88a", &plain[6..]].concat(), ErrorKind::InvalidData),
        (open[..open.len() - 1].to_vec(), ErrorKind::UnexpectedEof),
        (plain[..18].to_vec(), ErrorKind::UnexpectedEof),
    ] {
        assert_eq!(bare(&broken).unwrap_err().kind(), kind);
    }

    let found = |parts: &[&[u8]]| {
        let bare = Bare::of(Cursor::new(gif(parts))).unwrap();
        (bare.picture().width, bare.picture().height, bare.moves())
    };
    assert_eq!(found(&[FRAME_OF_GIF]), (33, 21, false));
    assert_eq!(found(&[LARGE_FRAME]), (49, 22, false));
    assert_eq!(found(&[FRAME_OF_GIF, FRAME_OF_GIF]), (33, 21, true));
}

/// A chunk of a WebP file.
fn riff(kind: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let padding = &[0][..bytes.len() % 2];
    [kind, &(bytes.len() as u32).to_le_bytes()[..], bytes, padding].concat()
}

/// A WebP file with these chunks.
fn webp(chunks: &[Vec<u8>]) -> Vec<u8> {
    let chunks = chunks.concat();
    [b"RIFF", &(chunks.len() as u32 + 4).to_le_bytes()[..], b"WEBP", &chunks].concat()
}

/// The header of one that is more than its pixels, 33 by 21 of them.
fn canvas(flags: u8) -> Vec<u8> {
    riff(b"VP8X", &[flags, 0, 0, 0, 32, 0, 0, 20, 0, 0])
}

/// The pixels, which say that they are 33 by 21.
fn lossy() -> Vec<u8> {
    riff(b"VP8 ", b"\x10\0\0\x9d\x01\x2a\x21\0\x15\0pixels.")
}

/// Pixels without loss: 33 by 21, and some are clear.
fn lossless() -> Vec<u8> {
    let size = 32_u32 | 20 << 14 | 1 << 28;
    riff(b"VP8L", &[b"\x2f", &size.to_le_bytes()[..], b"pixels"].concat())
}

/// A frame at 2 times `at` from the left and from the top.
fn frame(at: u8, parts: &[Vec<u8>]) -> Vec<u8> {
    let head = [at, 0, 0, at, 0, 0, 32, 0, 0, 20, 0, 0, 100, 0, 0, 2];
    riff(b"ANMF", &[&head[..], &parts.concat()].concat())
}

#[test]
fn a_webp_has_only_what_belongs_there() {
    let turned = riff(b"EXIF", &exif(6));
    let colors = profile::bare(&written(4, b"RGB ", 5), b"RGB ").unwrap();
    let (profile, opacity) = (riff(b"ICCP", &colors), riff(b"ALPH", b"opacity"));
    let film = riff(b"ANIM", &[0; 6]);
    let note = riff(b"NOTE", b"hidden");
    let xmp = riff(b"XMP ", b"hidden!");
    for whole in [
        webp(&[lossy()]),
        webp(&[lossless()]),
        webp(&[canvas(0x30), profile.clone(), opacity.clone(), lossy()]),
        webp(&[canvas(0x18), lossless(), turned.clone()]),
        webp(&[
            canvas(0x02),
            film.clone(),
            frame(0, &[lossy()]),
            frame(1, &[opacity.clone(), lossy()]),
        ]),
    ] {
        assert_eq!(bare(&whole).unwrap(), whole);
        assert_eq!(bare(&[&whole[..], b"hidden"].concat()).unwrap(), whole);
    }
    // What else there is goes, and the flags with it.
    let longer_than = |length| [colors.clone(), vec![0; length]].concat();
    let plain = webp(&[canvas(0x10), lossless()]);
    for more in [
        vec![canvas(0x10), note.clone(), lossless(), note.clone()],
        vec![canvas(0x14), lossless(), xmp.clone()],
        vec![canvas(0x3c), lossless()],
        // An EXIF that says that it stands upright, or nothing, or too much.
        vec![canvas(0x18), lossless(), riff(b"EXIF", &exif(1))],
        vec![canvas(0x18), lossless(), riff(b"EXIF", b"hidden")],
        vec![
            canvas(0x18),
            lossless(),
            riff(b"EXIF", &[&exif(6)[..], &[0; 1 << 16]].concat()),
        ],
        vec![canvas(0x38), riff(b"ICCP", &longer_than(4 << 20)), lossless()],
        // A profile that says nothing, or something of other colours.
        vec![canvas(0x30), riff(b"ICCP", b"profile"), lossless()],
        vec![canvas(0x30), riff(b"ICCP", &written(4, b"GRAY", 5)), lossless()],
        vec![canvas(0x12), riff(b"ANIM", &[0; 7]), lossless()],
    ] {
        let (new, plain) = (bare(&webp(&more)).unwrap(), plain.clone());
        // Whether it says that it moves is up to the frames.
        assert_eq!([&new[..20], &[new[20] & !2], &new[21..]].concat(), plain);
    }
    let long = riff(b"EXIF", &[&exif(6)[..], &[0; (1 << 16) - 26]].concat());
    assert_eq!(
        bare(&webp(&[canvas(0x18), lossless(), long])).unwrap(),
        webp(&[canvas(0x18), lossless(), turned.clone()])
    );
    // The first profile that is one, with nothing but the colours.
    let old = riff(b"ICCP", &[&written(4, b"RGB ", 5)[..], b"hidden!"].concat());
    let other = riff(b"ICCP", &written(4, b"RGB ", 7));
    assert_eq!(
        bare(&webp(&[canvas(0x30), riff(b"ICCP", b"other"), old, other, lossless()])).unwrap(),
        webp(&[canvas(0x30), profile.clone(), lossless()])
    );
    // The same in a frame.
    let film = |parts: &[Vec<u8>]| webp(&[canvas(0x02), film.clone(), frame(0, parts)]);
    assert_eq!(bare(&film(&[note.clone(), lossy(), note])).unwrap(), film(&[lossy()]));
    // Without that header nobody looks for an EXIF.
    let new = Bare::of(Cursor::new(webp(&[lossy(), turned]))).unwrap();
    assert_eq!(new.orientation(), Orientation::default());
    assert_eq!(
        bare(&webp(&[lossy(), riff(b"EXIF", &exif(6))])).unwrap(),
        webp(&[lossy()])
    );

    let short = |chunk: Vec<u8>| [&chunk[..], b"\0\0\0\0"].concat();
    // The last chunk goes on behind what the file says of its length: it all,
    // or only the byte that makes its length even.
    let ends_early = |by: u8| {
        let mut file = webp(&[canvas(0), lossy()]);
        file[4] -= by;
        file
    };
    for (broken, kind) in [
        (webp(&[canvas(0)]), ErrorKind::InvalidData),
        (webp(&[canvas(0), canvas(0), lossy()]), ErrorKind::InvalidData),
        (webp(&[lossy(), canvas(0)]), ErrorKind::InvalidData),
        (webp(&[riff(b"VP8X", &[0; 9]), lossy()]), ErrorKind::InvalidData),
        (webp(&[riff(b"VP8 ", &[0; 9])]), ErrorKind::InvalidData),
        (webp(&[riff(b"VP8 ", &[0; 10])]), ErrorKind::InvalidData),
        (webp(&[riff(b"VP8L", &[0; 10])]), ErrorKind::InvalidData),
        (webp(&[canvas(2), riff(b"ANMF", &[0; 15])]), ErrorKind::InvalidData),
        (
            webp(&[canvas(2), frame(0, &[short(lossy())])]),
            ErrorKind::UnexpectedEof,
        ),
        (webp(&[lossy()])[..30].to_vec(), ErrorKind::UnexpectedEof),
        (ends_early(3), ErrorKind::UnexpectedEof),
        (ends_early(1), ErrorKind::UnexpectedEof),
        ([b"RIFF\x04\0\0\0WAVE", &lossy()[..]].concat(), ErrorKind::InvalidData),
        ([b"RIFX", &webp(&[lossy()])[4..]].concat(), ErrorKind::InvalidData),
    ] {
        assert_eq!(bare(&broken).unwrap_err().kind(), kind, "{broken:x?}");
    }

    let found = |chunks: &[Vec<u8>]| {
        let bare = Bare::of(Cursor::new(webp(chunks))).unwrap();
        (bare.picture().width, bare.picture().height, bare.moves())
    };
    assert_eq!(found(&[lossy()]), (33, 21, false));
    assert_eq!(found(&[canvas(2), frame(3, &[lossless()])]), (39, 27, true));
}

/// What a phone would have to remember about a file has an end.
#[test]
fn a_picture_has_only_so_many_parts() {
    // Each frame is a part that is there and one that is not.
    let frames = |count: usize| {
        let remark = &b"!\xfe\x01x\0"[..];
        gif(&[FRAME_OF_GIF, remark].repeat(count))
    };
    // The end is one of them.
    let most = (1 << 17) - 1;
    assert!(Bare::of(Cursor::new(frames(most))).is_ok());
    let error = Bare::of(Cursor::new(frames(most + 1))).err().unwrap();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
}
