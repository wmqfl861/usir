// SPDX-License-Identifier: AGPL-3.0-only

//! Images that the user sends: what goes out of the picture that they chose.

use std::io::{Cursor, ErrorKind, Read};

use usir_media::bare::Bare;
use usir_media::image::{Image, ImageFile};
use usir_media::picture::{Kind, Most, Picture};
use usir_media::pixels::{Packed, Pixels};

use crate::pictures::segments;
use crate::pixels::{orientation, png, png_with};

const MOVES: &[u8] = include_bytes!("pictures/moves.webp");

/// How many bytes an image has at most.
const MOST: usize = 50 << 20;

/// A photo that somebody took with their phone upright: the camera lies on its
/// side. It is grey, which is unpacked in a third of the time. It gets lighter
/// from left to right, less so from the top to the bottom, and the rest is
/// what makes a photo large.
pub fn photo(width: u16, height: u16, quality: u8) -> Vec<u8> {
    let of =
        |x: u32, y: u32| 160 * x / u32::from(width) + 60 * y / u32::from(height) + ((x * 7919) ^ (y * 104_729)) % 23;
    let lines = (0..u32::from(height)).map(|y| (0..u32::from(width)).map(move |x| of(x, y) as u8));
    let samples = lines.flatten().collect::<Vec<_>>();
    let mut file = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut file, quality);
    encoder.set_optimized_huffman_tables(true);
    encoder
        .add_exif_metadata(&[&orientation(6).exif()[..], b"SECRET"].concat())
        .unwrap();
    let color = jpeg_encoder::ColorType::Luma;
    encoder.encode(&samples, width, height, color).unwrap();
    file
}

/// How light the corners of a [`photo`] are when it stands upright.
const CORNERS: [u8; 4] = [71, 11, 231, 171];

fn corners(file: &[u8]) -> [u8; 4] {
    let whole = Most {
        long: 60_000,
        short: 60_000,
        side: 60_000,
    };
    let pixels = Pixels::of(&mut Bare::of(Cursor::new(file)).unwrap(), whole).unwrap();
    let (samples, channels) = pixels.samples();
    assert_eq!(channels, 1);
    let (width, height) = pixels.size();
    let (width, height) = (width as usize, height as usize);
    // Of a square each, as they are not even.
    let light = |left: usize, top: usize| {
        let lines = samples.chunks(width).skip(top).take(16);
        let sum = lines
            .flat_map(|line| &line[left..left + 16])
            .map(|light| u32::from(*light));
        (sum.sum::<u32>() / 256) as u8
    };
    [(0, 0), (width - 16, 0), (0, height - 16), (width - 16, height - 16)].map(|(x, y)| light(x, y))
}

pub fn is_the_photo(file: &[u8]) {
    let corners = corners(file);
    let is_so = corners.iter().zip(CORNERS).all(|(is, was)| is.abs_diff(was) < 12);
    assert!(is_so, "{corners:?}");
}

/// What goes out of `file`, and the bytes of it, read as whoever sends them
/// does.
fn image(file: &[u8], original: bool) -> (Image<Cursor<&[u8]>>, Vec<u8>) {
    let mut image = Image::of(Cursor::new(file), original).unwrap();
    let mut bytes = Vec::new();
    image.file.read_to_end(&mut bytes).unwrap();
    assert_eq!(image.file.size(), bytes.len() as u64);
    (image, bytes)
}

pub fn bare(file: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    Bare::of(Cursor::new(file)).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

/// Whether there is nothing in it to be taken out, nor to be turned: whoever
/// sends it on sends the very same file.
pub fn is_bare(file: &[u8]) -> bool {
    bare(file) == file && Bare::of(Cursor::new(file)).unwrap().orientation().is_upright()
}

fn is_smaller<F>(image: &Image<F>) -> bool {
    matches!(image.file, ImageFile::Smaller(_))
}

pub fn picture(kind: Kind, width: u32, height: u32) -> Picture {
    Picture { kind, width, height }
}

/// What the small version is, which has to say the same of itself.
fn small(small: Option<&Packed>) -> Option<Picture> {
    let small = small?;
    assert_eq!(Picture::of(&small.bytes), Some(small.picture));
    Some(small.picture)
}

#[test]
fn a_photo_goes_out_smaller() {
    let photo = photo(2000, 1500, 95);
    let (image, bytes) = image(&photo, false);
    assert!(is_smaller(&image) && image.is_shown());
    assert!(bytes.len() < photo.len() / 3, "{} of {}", bytes.len(), photo.len());
    let large = picture(Kind::Jpeg, 1200, 1600);
    assert_eq!((image.picture, Picture::of(&bytes)), (large, Some(large)));
    is_the_photo(&bytes);
    // Nothing is left that would have to be taken out, or turned.
    assert!(is_bare(&bytes));
    assert_eq!(small(image.small.as_ref()), Some(picture(Kind::Jpeg, 600, 800)));
    let small = image.small.unwrap().bytes;
    is_the_photo(&small);
    assert!(is_bare(&small));
}

#[test]
fn an_original_keeps_its_pixels_and_nothing_else() {
    let photo = photo(1800, 1200, 90);
    let (image, bytes) = image(&photo, true);
    assert!(!is_smaller(&image) && image.is_shown());
    assert_eq!(bytes, bare(&photo));
    assert!(!bytes.windows(6).any(|part| part == b"SECRET"));
    // The file still lies on its side and says so; the message says how large
    // it is when it stands.
    assert_eq!(Picture::of(&bytes), Some(picture(Kind::Jpeg, 1800, 1200)));
    assert_eq!(image.picture, picture(Kind::Jpeg, 1200, 1800));
    is_the_photo(&bytes);
    assert_eq!(small(image.small.as_ref()), Some(picture(Kind::Jpeg, 533, 800)));
    is_the_photo(&image.small.unwrap().bytes);
}

/// Whoever does not ask for the original still gets it when a smaller one
/// would hardly be smaller.
#[test]
fn what_is_not_worth_it_stays() {
    // Many a picture that was drawn has hardly any bytes as a PNG file.
    let mut flat = Vec::new();
    let mut encoder = png::Encoder::new(&mut flat, 1900, 1300);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![200; 1900 * 1300]).unwrap();
    drop(writer);
    let (flat_image, bytes) = image(&flat, false);
    assert!(!is_smaller(&flat_image));
    assert_eq!(
        (flat_image.picture, bytes),
        (picture(Kind::Png, 1900, 1300), bare(&flat))
    );
    assert_eq!(
        small(flat_image.small.as_ref()),
        Some(picture(Kind::Jpeg, 800, 548)),
        "the lines of all its pixels still have to come over a slow network"
    );

    // Those of the same size only lose some of their quality.
    for (quality, is_worth_it) in [(80, false), (81, false), (82, true)] {
        let photo = photo(400, 300, quality);
        let (image, bytes) = image(&photo, false);
        assert_eq!(
            is_smaller(&image),
            is_worth_it,
            "{quality}: {} of {}",
            bytes.len(),
            photo.len()
        );
        assert_eq!(image.picture, picture(Kind::Jpeg, 300, 400));
        assert_eq!(small(image.small.as_ref()), None, "it is one itself");
    }
}

/// The first number of what a JPEG file divides by to get smaller. The more is
/// kept of a picture, the lower it is.
fn step(jpeg: &[u8]) -> u8 {
    let segments = segments(jpeg);
    let steps = segments.iter().find(|segment| segment[1] == 0xdb).unwrap();
    steps[5]
}

/// The large one is for whoever looks closely.
#[test]
fn a_small_version_keeps_less() {
    let steps_of = |quality| {
        let mut file = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut file, quality);
        encoder.encode(&[0], 1, 1, jpeg_encoder::ColorType::Luma).unwrap();
        step(&file)
    };
    let photo = photo(1000, 750, 95);
    let (image, bytes) = image(&photo, false);
    let small = image.small.unwrap();
    assert_eq!((step(&bytes), step(&small.bytes)), (steps_of(80), steps_of(75)));
    assert!(steps_of(80) < steps_of(75));
}

/// Bytes that cannot be told in fewer.
pub fn noise(count: usize) -> Vec<u8> {
    let mut seed = 1_u32;
    let next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as u8
    };
    std::iter::repeat_with(next).take(count).collect()
}

/// `file`, which is a WebP file with several frames, on a larger canvas.
pub fn on_a_canvas(file: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut file = file.to_vec();
    file[24..27].copy_from_slice(&(width - 1).to_le_bytes()[..3]);
    file[27..30].copy_from_slice(&(height - 1).to_le_bytes()[..3]);
    file
}

#[test]
fn what_moves_goes_on_moving() {
    let large = on_a_canvas(MOVES, 1000, 500);
    for (file, kind, size, still) in [
        // The small version is still. A list shows no film.
        (
            &include_bytes!("pictures/camera-moves.gif")[..],
            Kind::Gif,
            (33, 21),
            Some((Kind::Jpeg, 33, 21)),
        ),
        (&large, Kind::WebP, (1000, 500), Some((Kind::Png, 800, 400))),
        // These programs of the phones show the first frame of by themselves.
        (include_bytes!("pictures/camera-moves.png"), Kind::Png, (33, 21), None),
        (include_bytes!("pictures/camera-moves.webp"), Kind::WebP, (33, 21), None),
    ] {
        for original in [false, true] {
            let (image, bytes) = image(file, original);
            assert!(!is_smaller(&image) && image.is_shown());
            assert_eq!((image.picture, bytes), (picture(kind, size.0, size.1), bare(file)));
            let still = still.map(|(kind, width, height)| picture(kind, width, height));
            assert_eq!(small(image.small.as_ref()), still, "{kind:?}");
        }
    }

    // Its first frame alone would have less than half of the bytes.
    let greys = (0..=255).flat_map(|light| [light; 3]).collect::<Vec<u8>>();
    let mut film = Vec::new();
    let mut encoder = gif::Encoder::new(&mut film, 200, 200, &greys).unwrap();
    for frame in noise(2 * 200 * 200).chunks(200 * 200) {
        let frame = gif::Frame::from_indexed_pixels(200, 200, frame, None);
        encoder.write_frame(&frame).unwrap();
    }
    drop(encoder);
    let (image, bytes) = image(&film, false);
    assert!(!is_smaller(&image));
    assert_eq!(bytes, bare(&film));
}

/// A smaller one would show other colours than the screen that this is of.
#[test]
fn colors_that_only_the_file_can_say_stay() {
    let file = png(1700, 3, &[10, 20, 30].repeat(1700 * 1100));
    let header = 8 + 25;
    let colors = b"\0\0\0\x04cICP\x09\x10\0\x01\0\0\0\0";
    let bright = [&file[..header], colors, &file[header..]].concat();
    let (image, bytes) = image(&bright, false);
    assert!(!is_smaller(&image));
    assert_eq!(bytes, bare(&bright));
    assert_eq!(small(image.small.as_ref()), Some(picture(Kind::Jpeg, 800, 518)));
}

/// A small version is for those who have not got the image yet, so it has to
/// come soon.
#[test]
fn a_small_version_has_few_bytes() {
    // A long page.
    let page = picture(Kind::Jpeg, 288, 4096);
    let opaque = png(288, 3, &noise(288 * 4096 * 3));
    assert!(opaque.len() > 3 << 20);
    let (opaque, _) = image(&opaque, true);
    assert_eq!(small(opaque.small.as_ref()), Some(page));

    // One that is clear cannot be a JPEG file, and has as many bytes again.
    let clear = png(288, 4, &noise(288 * 4096 * 4));
    let (clear, _) = image(&clear, true);
    assert_eq!(clear.picture, picture(Kind::Png, 288, 4096));
    assert_eq!(small(clear.small.as_ref()), None);
}

/// Somebody else's phone may make more of it.
#[test]
fn what_cannot_be_unpacked_goes_as_it_is() {
    let mut broken = png(1700, 1, &vec![200; 1700 * 1100]);
    let pixels = broken.windows(4).position(|kind| kind == b"IDAT").unwrap() + 4;
    broken[pixels + 8..pixels + 16].fill(0xff);

    // The frame says that it has one line, and has 21: `image-webp` 0.2.5
    // panics on that.
    let mut wrong = on_a_canvas(MOVES, 1000, 500);
    wrong[61] = 0;

    for (file, of) in [
        (&broken, picture(Kind::Png, 1700, 1100)),
        (&wrong, picture(Kind::WebP, 1000, 500)),
    ] {
        for original in [false, true] {
            let (image, bytes) = image(file, original);
            assert!(!is_smaller(&image) && image.is_shown());
            assert_eq!((image.picture, bytes), (of, bare(file)));
            assert_eq!(small(image.small.as_ref()), None);
        }
    }
}

/// It takes more memory to show these than a phone has.
#[test]
fn what_is_too_large_is_a_file_like_any_other() {
    let photo = photo(400, 300, 80);
    let size = photo.windows(4).position(|part| part == [1, 44, 1, 144]).unwrap();
    for (width, height) in [(11_000_u16, 10_001_u16), (60_000, 60_000)] {
        let mut file = photo.clone();
        file[size..size + 2].copy_from_slice(&height.to_be_bytes());
        file[size + 2..size + 4].copy_from_slice(&width.to_be_bytes());
        let (image, _) = image(&file, true);
        assert_eq!(image.picture, picture(Kind::Jpeg, height.into(), width.into()));
        assert!(!image.is_shown());
        assert_eq!(small(image.small.as_ref()), None);
    }

    // A film whose last picture has this many bytes. Nobody unpacks that one.
    let film = |length: usize| {
        let film = bare(include_bytes!("pictures/camera-moves.gif"));
        let (end, film) = film.split_last().unwrap();
        let frame = b",\0\0\0\0\x21\0\x15\0\0\x08";
        // In blocks that say how long they are.
        let full = [&[255][..], &[7; 255]].concat().repeat(length / 256);
        let rest = [&[(length % 256 - 1) as u8][..], &vec![7; length % 256 - 1]].concat();
        [film, &frame[..], &full, &rest, &[0, *end]].concat()
    };
    let without = bare(&film(2)).len() - 2;
    for (length, is_shown) in [(MOST - without, true), (MOST - without + 1, false)] {
        let film = film(length);
        let (image, bytes) = image(&film, true);
        assert_eq!(bytes.len(), length + without);
        assert_eq!(image.is_shown(), is_shown);
        assert_eq!(image.small.is_some(), is_shown);
    }
}

#[test]
fn what_is_no_picture_is_refused() {
    for (file, kind) in [
        (&b"%PDF-1.7 and so on"[..], ErrorKind::InvalidData),
        (b"\x89PNG\r\n\x1a\n", ErrorKind::UnexpectedEof),
    ] {
        for original in [false, true] {
            let Err(error) = Image::of(Cursor::new(file), original) else {
                panic!("{file:?} is no picture");
            };
            assert_eq!(error.kind(), kind);
        }
    }
    // It says that it has no lines.
    let file = png_with(10, 1, &[0; 40], |info| info.color_type = png::ColorType::Rgba);
    let mut empty = file.clone();
    empty[23] = 0;
    assert!(Image::of(Cursor::new(&file), true).is_ok());
    assert!(Image::of(Cursor::new(&empty), true).is_err());
}
