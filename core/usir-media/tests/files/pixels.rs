// SPDX-License-Identifier: AGPL-3.0-only

//! The pixels of pictures: unpacked, made smaller, and packed again.

use std::io::{self, Cursor, Read};

use usir_media::bare::Bare;
use usir_media::orientation::Orientation;
use usir_media::picture::{Kind, Most, Picture};
use usir_media::pixels::{Packed, Pixels};
use usir_media::profile;

use crate::images::is_bare;
use crate::pictures::segments;
use crate::profile::written;

/// As large as it is.
const WHOLE: Most = most(60_000, 60_000);

const fn most(long: u32, short: u32) -> Most {
    let side = 60_000;
    Most { long, short, side }
}

fn unpack(file: &[u8], most: Most) -> io::Result<Pixels> {
    Pixels::of(&mut Bare::of(Cursor::new(file))?, most)
}

/// The pixels, with how many bytes each has.
fn samples(file: &[u8], most: Most) -> (Vec<u8>, usize) {
    let pixels = unpack(file, most).unwrap();
    let (samples, channels) = pixels.samples();
    let (width, height) = pixels.size();
    assert_eq!(samples.len(), width as usize * height as usize * channels);
    (samples.to_vec(), channels)
}

/// A PNG file of `width` pixels a line.
pub fn png(width: u32, channels: usize, samples: &[u8]) -> Vec<u8> {
    let color = match channels {
        1 => png::ColorType::Grayscale,
        2 => png::ColorType::GrayscaleAlpha,
        3 => png::ColorType::Rgb,
        _ => png::ColorType::Rgba,
    };
    let height = (samples.len() / channels) as u32 / width;
    png_with(width, height, samples, |info| {
        info.bit_depth = png::BitDepth::Eight;
        info.color_type = color;
    })
}

pub fn png_with(width: u32, height: u32, samples: &[u8], change: impl FnOnce(&mut png::Info<'_>)) -> Vec<u8> {
    let mut info = png::Info::with_size(width, height);
    change(&mut info);
    let mut file = Vec::new();
    let mut encoder = png::Encoder::with_info(&mut file, info).unwrap();
    encoder.set_compression(png::Compression::NoCompression);
    encoder.write_header().unwrap().write_image_data(samples).unwrap();
    file
}

/// What the samples in `pictures/` show, a pixel each.
fn sample() -> Vec<[u8; 3]> {
    let pixel = |x: u32, y: u32| [x * 7, y * 12, (x + y) * 5].map(|value| value as u8);
    (0..21).flat_map(|y| (0..33).map(move |x| pixel(x, y))).collect()
}

/// How far the two are from each other, for each byte of them.
fn distance(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum = a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>();
    sum / a.len() as f64
}

/// `samples` of 33 by 21 pixels, turned as this number of EXIF says.
fn turned(samples: Vec<u8>, channels: usize, number: u8) -> Vec<u8> {
    orientation(number).turn(samples, (33, 21), channels).0
}

pub fn orientation(number: u8) -> Orientation {
    let mut exif = Orientation::default().exif();
    exif[19] = number;
    Orientation::of(&exif)
}

#[test]
fn every_kind_of_picture_is_unpacked() {
    let colors = sample().concat();
    let grey = sample()
        .iter()
        .map(|[red, green, blue]| {
            let light = 299 * u32::from(*red) + 587 * u32::from(*green) + 114 * u32::from(*blue);
            (light / 1000) as u8
        })
        .collect::<Vec<_>>();
    // The right half gets clearer; what is clear has no colour.
    let clear = sample()
        .iter()
        .enumerate()
        .flat_map(|(number, [red, green, blue])| match number % 33 {
            x @ 0..16 => [*red, *green, *blue, if x < 16 { 255 } else { 0 }],
            32 => [0; 4],
            x => [*red, *green, *blue, 8 * x as u8],
        })
        .collect::<Vec<_>>();
    for (name, file, expected, channels, number, most) in [
        (
            "interlaced.png",
            &include_bytes!("pictures/interlaced.png")[..],
            &colors,
            3,
            1,
            0.0,
        ),
        ("camera.png", include_bytes!("pictures/camera.png"), &clear, 4, 1, 0.0),
        (
            "camera-lossless.webp",
            include_bytes!("pictures/camera-lossless.webp"),
            &colors,
            3,
            6,
            0.0,
        ),
        ("inks.jpg", include_bytes!("pictures/inks.jpg"), &colors, 3, 1, 1.0),
        ("camera.jpg", include_bytes!("pictures/camera.jpg"), &colors, 3, 6, 4.0),
        (
            "camera-steps.jpg",
            include_bytes!("pictures/camera-steps.jpg"),
            &colors,
            3,
            3,
            4.0,
        ),
        (
            "camera-grey.jpg",
            include_bytes!("pictures/camera-grey.jpg"),
            &grey,
            1,
            8,
            2.0,
        ),
        ("camera.webp", include_bytes!("pictures/camera.webp"), &clear, 4, 5, 6.0),
        // The first frame of those that move.
        (
            "camera-moves.png",
            include_bytes!("pictures/camera-moves.png"),
            &colors,
            3,
            1,
            0.0,
        ),
        (
            "camera-moves.webp",
            include_bytes!("pictures/camera-moves.webp"),
            &clear,
            4,
            1,
            6.0,
        ),
        // It has only eight colours.
        (
            "camera-moves.gif",
            include_bytes!("pictures/camera-moves.gif"),
            &colors,
            3,
            1,
            30.0,
        ),
    ] {
        let found = samples(file, WHOLE);
        assert_eq!(found.1, channels, "{name}");
        let distance = distance(&found.0, &turned(expected.clone(), channels, number));
        assert!(distance <= most, "{name}: {distance}");
        let size = orientation(number).upright((33, 21));
        assert_eq!(unpack(file, WHOLE).unwrap().size(), size, "{name}");

        // Also when somebody has read the file before.
        let mut file = Bare::of(Cursor::new(file)).unwrap();
        file.read_to_end(&mut Vec::new()).unwrap();
        let again = Pixels::of(&mut file, WHOLE).unwrap();
        assert_eq!(again.samples(), (&found.0[..], channels), "{name}");
    }
}

/// Black ink makes the other three darker.
#[test]
fn inks_show_as_they_look_on_paper() {
    for (inks, expected) in [
        ([0, 0, 0, 0], [255; 3]),
        ([0, 0, 0, 255], [0; 3]),
        ([0, 0, 0, 100], [155; 3]),
        ([255, 0, 0, 0], [0, 255, 255]),
        ([50, 100, 150, 200], [44, 33, 22]),
    ] {
        let mut file = Vec::new();
        let color = jpeg_encoder::ColorType::Cmyk;
        let encoder = jpeg_encoder::Encoder::new(&mut file, 100);
        encoder.encode(&inks.repeat(64), 8, 8, color).unwrap();
        assert_eq!(samples(&file, WHOLE), (expected.repeat(64), 3));
    }
}

#[test]
fn a_picture_is_turned_until_it_stands() {
    let old = b"a.b.c.d.e.f.";
    for (number, size, expected) in [
        (1, (3, 2), "abcdef"),
        (2, (3, 2), "cbafed"),
        (3, (3, 2), "fedcba"),
        (4, (3, 2), "defabc"),
        (5, (2, 3), "adbecf"),
        (6, (2, 3), "daebfc"),
        (7, (2, 3), "fcebda"),
        (8, (2, 3), "cfbead"),
    ] {
        let (new, found) = orientation(number).turn(old.to_vec(), (3, 2), 2);
        let letters = String::from_utf8(new).unwrap().replace('.', "");
        assert_eq!((found, &letters[..]), (size, expected), "{number}");
        let upright = orientation(number).upright((3, 2));
        assert_eq!(upright, (size.0 as u32, size.1 as u32));
        assert_eq!(orientation(number).is_upright(), number == 1);
        assert_eq!(orientation(number).is_on_its_side(), number > 4);
    }
}

#[test]
fn exif_says_how_a_phone_was_held() {
    let read = |exif: &[u8]| Orientation::of(exif).exif()[19];
    let entry = |tag: u16, kind: u16, count: u32, value: [u8; 4]| {
        [
            &tag.to_be_bytes()[..],
            &kind.to_be_bytes(),
            &count.to_be_bytes(),
            &value,
        ]
        .concat()
    };
    let exif = |entries: &[Vec<u8>]| {
        let count = (entries.len() as u16).to_be_bytes();
        [&b"MM\0\x2a\0\0\0\x08"[..], &count, &entries.concat(), &[0; 4]].concat()
    };
    let turned = entry(0x0112, 3, 1, [0, 6, 0, 0]);
    let only = std::slice::from_ref(&turned);
    assert_eq!(read(&exif(only)), 6);
    // Among others, and in any place.
    let other = entry(0x010f, 2, 4, *b"abc\0");
    assert_eq!(read(&exif(&[other.clone(), turned.clone(), other.clone()])), 6);
    let far = [&b"MM\0\x2a\0\0\0\x0ahidden"[..8], b"..", &[0, 1], &turned].concat();
    assert_eq!(read(&far), 6);
    // The other way round.
    let little = b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0";
    assert_eq!(read(little), 8);
    assert_eq!(
        (1..=8).map(|number| orientation(number).exif()[19]).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5, 6, 7, 8]
    );

    for nothing in [
        vec![],
        exif(&[]),
        exif(&[other]),
        exif(&[entry(0x0112, 3, 1, [0, 0, 0, 0])]),
        exif(&[entry(0x0112, 3, 1, [0, 9, 0, 0])]),
        exif(&[entry(0x0112, 3, 1, [1, 6, 0, 0])]),
        exif(&[entry(0x0112, 3, 2, [0, 6, 0, 6])]),
        exif(&[entry(0x0112, 4, 1, [0, 6, 0, 0])]),
        // The first one counts.
        exif(&[entry(0x0112, 3, 1, [0, 1, 0, 0]), turned.clone()]),
        [b"MM\0\x2b", &exif(only)[4..]].concat(),
        [b"MI\0\x2a", &exif(only)[4..]].concat(),
        [b"Exif\0\0", &exif(only)[..]].concat(),
        exif(only)[..19].to_vec(),
        // A list that is nowhere, and one with more than there is.
        b"MM\0\x2a\xff\xff\xff\xff\0\x01".to_vec(),
        b"MM\0\x2a\0\0\0\x08\xff\xff\x01\x0f".to_vec(),
    ] {
        assert_eq!(read(&nothing), 1, "{nothing:x?}");
    }
}

/// Worked out in exact fractions with another program, and rounded at the end.
#[test]
fn a_smaller_picture_is_made_of_all_of_the_old_one() {
    let (grey, colors, clear, clear_grey): (&[u8], &[u8], &[u8], &[u8]) = (
        &[
            68, 253, 255, 0, 0, 255, 0, 0, 110, 113, 253, 112, 11, 51, 170, 97, 0, 124, 212, 44, 83, 0, 240, 255,
        ],
        &[
            0, 0, 255, 0, 255, 255, 0, 255, 169, 255, 0, 26, 255, 0, 255, 255, 112, 21, 171, 255, 255, 255, 98, 48, 0,
            232, 0, 0, 255, 255, 29, 190, 57, 0, 250, 0, 49, 0, 0, 105, 232, 99, 157, 0, 177, 0, 255, 125, 104, 157,
            16, 255, 255, 17, 255, 109, 0, 255, 255, 92,
        ],
        &[
            0, 155, 255, 124, 255, 255, 0, 0, 0, 0, 0, 129, 0, 49, 18, 0, 0, 255, 255, 255, 68, 255, 85, 255, 255, 0,
            105, 0, 255, 0, 255, 255, 91, 0, 172, 220, 255, 255, 118, 255, 238, 255, 255, 255, 116, 0, 234, 188, 0,
            255, 255, 255, 255, 105, 197, 78, 255, 0, 63, 80, 0, 0, 0, 54,
        ],
        &[
            74, 255, 0, 255, 56, 209, 47, 132, 169, 31, 255, 95, 177, 255, 32, 24, 106, 0, 8, 0, 205, 255, 255, 0, 255,
            255, 0, 144, 255, 96, 0, 135, 0, 200, 164, 158, 64, 255, 51, 244, 247, 251, 0, 35, 255, 146, 158, 102,
        ],
    );
    let small_clear = [
        0, 231, 246, 134, 0, 77, 0, 70, 178, 0, 161, 72, 76, 168, 176, 255, 194, 255, 148, 197, 210, 33, 255, 201, 61,
        186, 222, 213, 255, 164, 163, 127, 108, 49, 137, 98,
    ];
    for (width, channels, old, long, size, new) in [
        (
            8,
            1,
            grey,
            5,
            (5, 2),
            &[135, 219, 24, 126, 38, 68, 180, 61, 70, 218][..],
        ),
        (
            5,
            3,
            colors,
            3,
            (3, 2),
            &[
                100, 149, 179, 105, 178, 107, 125, 113, 151, 51, 214, 56, 146, 152, 14, 172, 162, 103,
            ],
        ),
        (4, 4, clear, 3, (3, 3), &small_clear),
        (
            6,
            2,
            clear_grey,
            4,
            (4, 3),
            &[
                66, 235, 21, 160, 110, 93, 255, 71, 193, 194, 91, 35, 80, 127, 131, 141, 84, 247, 167, 209, 123, 105,
                162, 139,
            ],
        ),
    ] {
        let file = png(width, channels, old);
        let small = most(long, 1);
        assert_eq!(unpack(&file, small).unwrap().size(), size);
        assert_eq!(samples(&file, small), (new.to_vec(), channels));
        // The same out of the unpacked one, which is as it was.
        let whole = unpack(&file, WHOLE).unwrap();
        assert_eq!(whole.smaller(small).samples(), (new, channels));
        if channels % 2 == 1 {
            assert_eq!(whole.samples(), (old, channels));
        }
    }
}

/// However many pixels are put together, and wherever they lie.
#[test]
fn one_color_stays_what_it_is() {
    for value in [1, 128, 254, 255] {
        for old in 1..40 {
            let line = vec![value; old as usize];
            let (row, column) = (png(old, 1, &line), png(1, 1, &line));
            for new in 1..=old {
                let small = most(new, 0);
                assert_eq!(unpack(&row, small).unwrap().size(), (new, 1));
                assert_eq!(unpack(&column, small).unwrap().size(), (1, new));
                let expected = (vec![value; new as usize], 1);
                assert_eq!(samples(&row, small), expected, "{old} to {new}");
                assert_eq!(samples(&column, small), expected, "{old} to {new}");
            }
        }
    }
    // Each of so many counts hardly anything.
    let row = png(20_000, 1, &[255; 20_000]);
    assert_eq!(samples(&row, most(3, 0)), (vec![255; 3], 1));
}

#[test]
fn what_is_clear_leaves_no_trace() {
    // Red on the left, and on the right a green that nobody can see.
    let old = [[200, 0, 0, 255], [0, 255, 0, 0]]
        .map(|pixel| pixel.repeat(8))
        .concat()
        .repeat(8);
    let (new, channels) = samples(&png(16, 4, &old), most(6, 0));
    assert_eq!((new.len(), channels), (6 * 3 * 4, 4));
    for (number, pixel) in new.chunks(4).enumerate() {
        match (number % 6, pixel) {
            (0..3, [200, 0, 0, 200..=255]) | (3..6, [200, 0, 0, 1..40] | [0, 0, 0, 0]) => {}
            _ => panic!("{number}: {pixel:?}"),
        }
    }

    // Where nothing is clear nobody has to say so.
    let opaque = [[1, 2, 3, 255], [4, 5, 6, 255]].concat();
    assert_eq!(samples(&png(2, 4, &opaque), WHOLE), (vec![1, 2, 3, 4, 5, 6], 3));
    assert_eq!(samples(&png(2, 2, &[7, 255, 8, 255]), WHOLE), (vec![7, 8], 1));
    let hardly = [[1, 2, 3, 255], [4, 5, 6, 254]].concat();
    assert_eq!(samples(&png(2, 4, &hardly), WHOLE), (hardly, 4));
}

#[test]
fn a_png_can_say_its_colors_in_many_ways() {
    let palette = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
    let with = |bits, color, change: &dyn Fn(&mut png::Info<'_>), samples: &[u8]| {
        let file = png_with(4, 1, samples, |info| {
            (info.bit_depth, info.color_type) = (bits, color);
            change(info);
        });
        self::samples(&file, WHOLE)
    };
    use png::{BitDepth, ColorType};
    let colors = |info: &mut png::Info<'_>| info.palette = Some(palette.to_vec().into());
    assert_eq!(with(BitDepth::Two, ColorType::Indexed, &colors, &[0b11_00_01_10]), {
        (vec![100, 110, 120, 10, 20, 30, 40, 50, 60, 70, 80, 90], 3)
    });
    let one_is_clear = |info: &mut png::Info<'_>| {
        colors(info);
        info.trns = Some(vec![255, 0, 128].into());
    };
    assert_eq!(
        with(BitDepth::Eight, ColorType::Indexed, &one_is_clear, &[3, 0, 1, 2]),
        {
            (
                vec![100, 110, 120, 255, 10, 20, 30, 255, 0, 0, 0, 0, 70, 80, 90, 128],
                4,
            )
        }
    );
    let nothing = |_: &mut png::Info<'_>| {};
    assert_eq!(
        with(BitDepth::One, ColorType::Grayscale, &nothing, &[0b1010_0000]),
        (vec![255, 0, 255, 0], 1)
    );
    // Of the finer shades the first byte is left.
    let fine = [[1, 0, 2, 0, 3, 0], [4, 9, 5, 9, 6, 9]].concat().repeat(2);
    assert_eq!(
        with(BitDepth::Sixteen, ColorType::Rgb, &nothing, &fine).0,
        [1, 2, 3, 4, 5, 6].repeat(2)
    );
}

#[test]
fn a_gif_shows_its_first_frame_in_its_place() {
    let colors = [0, 0, 0, 10, 20, 30, 40, 50, 60, 70, 80, 90];
    let file = |frames: &[(u16, u16, u16, &[u8])]| {
        let mut file = Vec::new();
        let mut encoder = gif::Encoder::new(&mut file, 4, 3, &colors).unwrap();
        for (left, top, width, pixels) in frames {
            let mut frame = gif::Frame::from_indexed_pixels(*width, pixels.len() as u16 / width, *pixels, Some(0));
            (frame.left, frame.top) = (*left, *top);
            encoder.write_frame(&frame).unwrap();
        }
        drop(encoder);
        file
    };
    let one = [40, 50, 60, 255];
    let (two, none) = ([70, 80, 90, 255], [0; 4]);
    let expected = [none, none, none, none, none, one, two, none, none, two, none, none].concat();
    let part = (1, 1, 2, &[2, 3, 3, 0][..]);
    assert_eq!(samples(&file(&[part]), WHOLE), (expected.clone(), 4));
    assert_eq!(samples(&file(&[part, (0, 0, 4, &[1; 12])]), WHOLE), (expected, 4));
    // One that goes beyond is cut off, even when nothing of it is left.
    let expected = [&[none; 11][..], &[one]].concat().concat();
    assert_eq!(samples(&file(&[(3, 2, 2, &[2, 3, 3, 3])]), WHOLE), (expected, 4));
    let nothing = vec![0; 4 * 4 * 3];
    assert_eq!(samples(&file(&[(4, 0, 2, &[2, 3, 3, 3])]), WHOLE), (nothing.clone(), 4));
    assert_eq!(samples(&file(&[(9, 9, 2, &[2, 3, 3, 3])]), WHOLE), (nothing, 4));
    let expected = [[10, 20, 30, 255].repeat(4), vec![0; 4 * 8]].concat();
    assert_eq!(samples(&file(&[(0, 0, 4, &[1; 4])]), WHOLE), (expected, 4));
    let whole = file(&[(0, 0, 4, &[1; 12])]);
    assert_eq!(samples(&whole, WHOLE), ([10, 20, 30].repeat(12), 3));
}

#[test]
fn a_broken_picture_is_not_unpacked() {
    let refused = |file: &[u8]| assert!(unpack(file, WHOLE).is_err());
    // Its pixels are not what they were.
    let file = png(33, 3, &sample().concat());
    let pixels = file.windows(4).position(|kind| kind == b"IDAT").unwrap() + 4;
    let mut wrong = file.clone();
    wrong[pixels + 10..pixels + 20].fill(0);
    refused(&wrong);
    // They end before the last line.
    let mut taller = file;
    taller[23] = 22;
    refused(&taller);
    // The film itself has no size, only its frame does.
    let mut film = include_bytes!("pictures/plain.gif").to_vec();
    film[6..10].fill(0);
    assert_eq!(Bare::of(Cursor::new(&film)).unwrap().picture().width, 33);
    refused(&film);
}

/// Whatever a file says: the phone neither runs out of memory nor counts for
/// minutes.
#[test]
fn a_picture_that_is_too_large_is_not_unpacked() {
    /// Changes the size in `file`, which stands behind `mark`.
    fn sized(file: &[u8], mark: &[u8], size: &[u8]) -> Vec<u8> {
        let at = file.windows(mark.len()).position(|part| part == mark).unwrap() + mark.len();
        [&file[..at], size, &file[at + size.len()..]].concat()
    }
    let jpeg = |file: &[u8], mark: &[u8], width: u16, height: u16| {
        let size = [height.to_be_bytes(), width.to_be_bytes()].concat();
        sized(file, mark, &size)
    };
    let grey = |width, height| {
        let file = include_bytes!("pictures/camera-grey.jpg");
        jpeg(file, b"\xff\xc0\0\x0b\x08", width, height)
    };
    let in_steps = |width, height| {
        let file = include_bytes!("pictures/camera-steps.jpg");
        jpeg(file, b"\xff\xc2\0\x11\x08", width, height)
    };
    let png = |file: &[u8], width: u32, height: u32| {
        let size = [width.to_be_bytes(), height.to_be_bytes()].concat();
        sized(file, b"IHDR", &size)
    };
    let by_line = |width, height| png(include_bytes!("pictures/camera.png"), width, height);
    let interlaced = |width, height| png(include_bytes!("pictures/interlaced.png"), width, height);
    let gif = |width: u16, height: u16| {
        let size = [width.to_le_bytes(), height.to_le_bytes()].concat();
        sized(include_bytes!("pictures/plain.gif"), b"GIF87a", &size)
    };
    let webp = |width: u32, height: u32| {
        let size = (width - 1) | (height - 1) << 14;
        sized(include_bytes!("pictures/lossless.webp"), b"\x2f", &size.to_le_bytes())
    };
    let can_be = |file: &[u8]| Bare::of(Cursor::new(file)).unwrap().can_be_unpacked();
    for (name, holds, is_beyond) in [
        // As many pixels as any may have: these come at a fraction of their
        // size, or line by line.
        ("grey", grey(22_000, 10_000), grey(22_000, 10_001)),
        ("by line", by_line(22_000, 10_000), by_line(22_000, 10_001)),
        // Few pixels, of which one side has nearly all.
        ("high", by_line(1, 1_000_000), by_line(1, 1_000_001)),
        ("wide", by_line(1_000_000, 1), by_line(1_000_001, 1)),
        // Two bytes for each number of the colours, of which there are half
        // as many as in one that comes whole, until the last step.
        ("in steps", in_steps(9459, 9459), in_steps(9460, 9460)),
        // Four bytes a pixel, until the last line of the last round.
        ("interlaced", interlaced(8192, 8192), interlaced(8193, 8192)),
        // A frame can be as large as the whole.
        ("gif", gif(8192, 8192), gif(8193, 8192)),
        // Twice as many, for what the decoder needs besides.
        ("webp", webp(8192, 4096), webp(8193, 4096)),
        (
            "the largest of all",
            by_line(1, 1),
            by_line(i32::MAX as u32, i32::MAX as u32),
        ),
    ] {
        assert!(can_be(&holds), "{name}");
        assert!(!can_be(&is_beyond), "{name}");
        let error = unpack(&is_beyond, most(10, 10)).err().unwrap().to_string();
        assert_eq!(error, "a picture that is too large to be unpacked", "{name}");
    }
}

/// What a file of [`Packed`] says of itself.
fn looks(packed: &Packed) -> (Kind, u32, u32) {
    let Picture { kind, width, height } = packed.picture;
    assert_eq!(Picture::of(&packed.bytes), Some(packed.picture));
    (kind, width, height)
}

#[test]
fn a_picture_is_packed_again() {
    let photo = unpack(include_bytes!("pictures/camera.jpg"), WHOLE).unwrap();
    let drawn = unpack(include_bytes!("pictures/interlaced.png"), WHOLE).unwrap();
    let packed = photo.pack(90).unwrap();
    assert_eq!(looks(&packed), (Kind::Jpeg, 21, 33));
    assert!(is_bare(&packed.bytes));
    let again = unpack(&packed.bytes, WHOLE).unwrap();
    assert!(distance(again.samples().0, photo.samples().0) < 3.0);
    // The fewer of it is kept, the smaller it gets.
    let sizes = [90, 60, 30].map(|quality| photo.pack(quality).unwrap().bytes.len());
    assert!(sizes[0] > sizes[1] && sizes[1] > sizes[2], "{sizes:?}");

    // How many samples of each colour a block has: the letters of a drawing
    // keep their colours.
    let blocks = |pixels: &Pixels| {
        let segments = segments(&pixels.pack(80).unwrap().bytes);
        let frame = segments.into_iter().find(|segment| segment[1] == 0xc0).unwrap();
        frame[10..].chunks(3).map(|color| color[1]).collect::<Vec<_>>()
    };
    for photo in [&photo, &photo.smaller(most(20, 0))] {
        assert_eq!(blocks(photo), [0x22, 0x11, 0x11]);
    }
    for drawn in [&drawn, &drawn.smaller(most(20, 0))] {
        assert_eq!(blocks(drawn), [0x11; 3]);
    }
    let lossless = unpack(include_bytes!("pictures/camera-lossless.webp"), WHOLE).unwrap();
    assert_eq!(blocks(&lossless), [0x11; 3]);
    let lossy = include_bytes!("pictures/lossy.webp");
    assert_eq!(blocks(&unpack(lossy, WHOLE).unwrap()), [0x22, 0x11, 0x11]);
    let film = unpack(include_bytes!("pictures/plain.gif"), WHOLE).unwrap();
    assert_eq!(blocks(&film), [0x11; 3]);
    let grey = unpack(include_bytes!("pictures/camera-grey.jpg"), WHOLE).unwrap();
    assert_eq!(blocks(&grey).len(), 1);
    assert_eq!(looks(&grey.pack(80).unwrap()), (Kind::Jpeg, 21, 33));

    // A JPEG file cannot say what is clear, so nothing of these is lost.
    for (channels, old) in [(4, [9, 8, 7, 100].repeat(6)), (2, [9, 100].repeat(6))] {
        let clear = unpack(&png(3, channels, &old), WHOLE).unwrap();
        let packed = clear.pack(80).unwrap();
        assert_eq!(looks(&packed), (Kind::Png, 3, 2));
        assert!(is_bare(&packed.bytes));
        assert_eq!(samples(&packed.bytes, WHOLE), (old, channels));
    }
}

#[test]
fn a_picture_keeps_what_its_colors_mean() {
    // What a packed picture says about it.
    let says = |file: &[u8], channels: usize| {
        let pixels = unpack(file, WHOLE).unwrap();
        assert_eq!(pixels.samples().1, channels);
        let of = |packed: Packed| {
            assert!(is_bare(&packed.bytes));
            match packed.picture.kind {
                Kind::Jpeg => jpeg_decoder_of(&packed.bytes).icc_profile(),
                _ => png::Decoder::new(Cursor::new(&packed.bytes))
                    .read_info()
                    .unwrap()
                    .info()
                    .icc_profile
                    .clone()
                    .map(|it| it.to_vec()),
            }
        };
        let (large, small) = (
            of(pixels.pack(80).unwrap()),
            of(pixels.smaller(most(2, 0)).pack(80).unwrap()),
        );
        assert_eq!(large, small);
        large
    };
    let file = |channels: usize, profile: &[u8]| {
        let color = [
            png::ColorType::Grayscale,
            png::ColorType::GrayscaleAlpha,
            png::ColorType::Rgb,
            png::ColorType::Rgba,
        ];
        png_with(3, 2, &vec![9; 6 * channels], |info| {
            (info.bit_depth, info.color_type) = (png::BitDepth::Eight, color[channels - 1]);
            info.icc_profile = Some(profile.to_vec().into());
        })
    };
    // As programs write them, and what goes along of them.
    let both = |space: &[u8; 4], steps| {
        let old = written(4, space, steps);
        let new = profile::bare(&old, space).unwrap();
        (old, new)
    };
    let (grey, colors) = (both(b"GRAY", 5), both(b"RGB ", 5));
    for channels in 1..=4 {
        let (right, wrong) = if channels < 3 {
            (&grey, &colors)
        } else {
            (&colors, &grey)
        };
        assert_eq!(says(&file(channels, &right.0), channels).as_ref(), Some(&right.1));
        assert_eq!(says(&file(channels, &wrong.0), channels), None);
    }
    let shortest = both(b"RGB ", 0).1.len();
    for (length, is_kept) in [(64 << 10, true), ((64 << 10) + 4, false)] {
        let (old, new) = both(b"RGB ", (length - shortest) / 2);
        assert_eq!(new.len(), length);
        assert_eq!(says(&file(3, &old), 3), is_kept.then_some(new));
    }
    let camera = says(include_bytes!("pictures/camera.jpg"), 3).unwrap();
    assert!(camera.starts_with(&(camera.len() as u32).to_be_bytes()));
    // The first of January 2000, not when somebody made it.
    assert_eq!(camera[24..30], [7, 208, 0, 1, 0, 1]);
    assert_eq!(
        says(include_bytes!("pictures/camera-lossless.webp"), 3),
        Some(camera.clone())
    );
    assert_eq!(says(include_bytes!("pictures/camera.webp"), 4), Some(camera));
    // Those for printers are about other numbers than these are.
    let mut inks = segments(include_bytes!("pictures/inks.jpg"));
    let printer = [&b"ICC_PROFILE\0\x01\x01"[..], &written(2, b"CMYK", 5)].concat();
    let length = (printer.len() as u16 + 2).to_be_bytes();
    inks.insert(1, [&b"\xff\xe2"[..], &length, &printer].concat());
    assert_eq!(says(&inks.concat(), 3), None);
}

fn jpeg_decoder_of(file: &[u8]) -> jpeg_decoder::Decoder<&[u8]> {
    let mut decoder = jpeg_decoder::Decoder::new(file);
    decoder.read_info().unwrap();
    decoder
}
