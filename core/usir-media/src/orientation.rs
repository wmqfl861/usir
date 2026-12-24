// SPDX-License-Identifier: AGPL-3.0-only

//! How a picture has to be turned to stand upright. Cameras do not turn the
//! pixels, they write down how the phone was held.

use std::mem;

/// The tag of the orientation in EXIF, and the type of its value.
const ORIENTATION: u16 = 0x0112;
const SHORT: u16 = 3;

/// How long the shortest EXIF is that says it: a header, one entry, and that
/// nothing follows.
const EXIF_LENGTH: usize = 26;

/// How a picture has to be turned to stand upright, by the numbers of EXIF:
/// 1 is a picture that stands already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orientation(u8);

impl Default for Orientation {
    fn default() -> Self {
        Self(1)
    }
}

impl Orientation {
    /// What `exif` says, which begins with the byte order. Upright when it
    /// says nothing about it, or nothing that makes sense.
    pub fn of(exif: &[u8]) -> Self {
        read(exif).unwrap_or_default()
    }

    /// EXIF that says this and nothing else.
    pub fn exif(self) -> [u8; EXIF_LENGTH] {
        let mut exif = *b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\0\0\0\0\0\0\0";
        exif[19] = self.0;
        exif
    }

    /// Whether the picture has to be turned at all.
    pub fn is_upright(self) -> bool {
        self.0 == 1
    }

    /// Whether the width and the height change places.
    pub fn is_on_its_side(self) -> bool {
        self.0 >= 5
    }

    /// The width and the height of a picture that is upright.
    pub fn upright(self, (width, height): (u32, u32)) -> (u32, u32) {
        match self.is_on_its_side() {
            true => (height, width),
            false => (width, height),
        }
    }

    /// Turns `samples`, the pixels of a picture with `channels` bytes each.
    /// Gives them with their new width and height.
    pub fn turn(self, samples: Vec<u8>, size: (usize, usize), channels: usize) -> (Vec<u8>, (usize, usize)) {
        if self.is_upright() {
            return (samples, size);
        }
        let (width, height) = size;
        // Where a pixel of the new picture stands in the old one, going by the
        // row and the column at which the old one begins (TIFF 6.0, page 36).
        let (mirrors_rows, mirrors_columns) = match self.0 {
            2 | 8 => (false, true),
            3 | 7 => (true, true),
            4 | 6 => (true, false),
            _ => (false, false),
        };
        let mut new = (width, height);
        if self.is_on_its_side() {
            mem::swap(&mut new.0, &mut new.1);
        }
        let mut turned = Vec::with_capacity(samples.len());
        for row in 0..new.1 {
            for column in 0..new.0 {
                let (mut x, mut y) = match self.is_on_its_side() {
                    true => (row, column),
                    false => (column, row),
                };
                if mirrors_columns {
                    x = width - 1 - x;
                }
                if mirrors_rows {
                    y = height - 1 - y;
                }
                let at = (y * width + x) * channels;
                turned.extend_from_slice(&samples[at..at + channels]);
            }
        }
        (turned, new)
    }
}

/// The orientation in the first list of `exif`.
fn read(exif: &[u8]) -> Option<Orientation> {
    let is_big = match exif.get(..4)? {
        b"MM\0\x2a" => true,
        b"II\x2a\0" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let bytes = exif.get(at..)?.first_chunk()?;
        Some(if is_big {
            u16::from_be_bytes(*bytes)
        } else {
            u16::from_le_bytes(*bytes)
        })
    };
    let long = |at: usize| {
        let bytes = exif.get(at..)?.first_chunk()?;
        Some(if is_big {
            u32::from_be_bytes(*bytes)
        } else {
            u32::from_le_bytes(*bytes)
        })
    };
    let list = usize::try_from(long(4)?).ok()?;
    let entries = usize::from(short(list)?);
    let entry = (0..entries)
        .map(|number| list + 2 + number * 12)
        .take_while(|entry| *entry < exif.len())
        .find(|entry| short(*entry) == Some(ORIENTATION))?;
    if short(entry + 2)? != SHORT || long(entry + 4)? != 1 {
        return None;
    }
    let number = short(entry + 8)?;
    (1..=8).contains(&number).then_some(Orientation(number as u8))
}
