// SPDX-License-Identifier: AGPL-3.0-only

//! What the bytes of a picture say about it, without unpacking it.
//!
//! A small file can have so many pixels that the phone runs out of memory
//! when it unpacks them, whatever its message says about it. So this comes
//! first.

use crate::content::MAX_IMAGE_PIXELS;

/// How long a side of a small version is at most, in pixels.
pub const SMALL_SIDE: u32 = 800;

/// What kind of file a picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// JPEG.
    Jpeg,
    /// PNG, also one that moves.
    Png,
    /// GIF.
    Gif,
    /// WebP.
    WebP,
}

/// A picture, by its first bytes. One that moves has the size that all of its
/// frames together take: some reach beyond what the file says that it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    /// What kind of file it is.
    pub kind: Kind,
    /// How wide it is, in pixels.
    pub width: u32,
    /// How high it is.
    pub height: u32,
}

impl Picture {
    /// The picture in `file`; `None` when it is of no kind that the app shows,
    /// or when it does not say how large it is.
    pub fn of(file: &[u8]) -> Option<Self> {
        let (kind, size) = match file {
            [0xff, 0xd8, rest @ ..] => (Kind::Jpeg, jpeg(rest)?),
            [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', rest @ ..] => (Kind::Png, png(rest)?),
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', rest @ ..] => (Kind::Gif, gif(rest)?),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', rest @ ..] => (Kind::WebP, webp(rest)?),
            _ => return None,
        };
        let Size(width, height) = size;
        (width > 0 && height > 0).then_some(Self { kind, width, height })
    }

    /// Whether the app has the memory to unpack it.
    pub fn is_bearable(&self) -> bool {
        u64::from(self.width) * u64::from(self.height) <= MAX_IMAGE_PIXELS
    }

    /// Whether it can stand in a list as it is: as one of the kinds that a
    /// small version is of, and no larger than that.
    pub fn is_small(&self) -> bool {
        self.kind != Kind::Gif && self.width.max(self.height) <= SMALL_SIDE
    }
}

/// A width and a height.
#[derive(Clone, Copy)]
struct Size(u32, u32);

impl Size {
    /// What this and something of the size `other` take that begins at `at`.
    fn with(self, at: (u32, u32), other: Self) -> Self {
        let (right, bottom) = (at.0.saturating_add(other.0), at.1.saturating_add(other.1));
        Self(self.0.max(right), self.1.max(bottom))
    }
}

/// Takes the next `N` bytes.
fn take<const N: usize>(file: &mut &[u8]) -> Option<[u8; N]> {
    let (next, rest) = file.split_first_chunk()?;
    *file = rest;
    Some(*next)
}

/// Takes the next `length` bytes.
fn part<'a>(file: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (next, rest) = file.split_at_checked(length)?;
    *file = rest;
    Some(next)
}

/// The size in the header of the only frame, which comes before the first
/// scan. Between the segments whoever reads one skips what does not belong
/// there.
fn jpeg(mut file: &[u8]) -> Option<Size> {
    let mut size = None;
    loop {
        let marker = loop {
            let begins = file.iter().position(|byte| *byte == 0xff)?;
            file = &file[begins..];
            let code = file.iter().position(|byte| *byte != 0xff)?;
            let marker = file[code];
            file = &file[code + 1..];
            if marker != 0 {
                break marker;
            }
        };
        match marker {
            // The first scan.
            0xda => return size,
            // The end.
            0xd9 => return None,
            // These stand alone.
            0x01 | 0xd0..=0xd8 => continue,
            _ => {}
        }
        let length = u16::from_be_bytes(take(&mut file)?);
        let mut segment = part(&mut file, usize::from(length).checked_sub(2)?)?;
        // Tables have numbers among them too.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            let [_, a, b, c, d] = take(&mut segment)?;
            let (height, width) = (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]));
            // Which one counts would be up to whoever unpacks it.
            if size.replace(Size(width.into(), height.into())).is_some() {
                return None;
            }
        }
    }
}

/// The size in the first chunk, and those of the frames of one that moves.
fn png(mut file: &[u8]) -> Option<Size> {
    let mut size = None;
    while let Some([a, b, c, d, kind @ ..]) = take::<8>(&mut file) {
        let length = u32::from_be_bytes([a, b, c, d]);
        let Some(mut chunk) = part(&mut file, usize::try_from(length).ok()?) else {
            break;
        };
        let mut number = || take(&mut chunk).map(u32::from_be_bytes);
        match (&kind, size) {
            (b"IHDR", None) => size = Some(Size(number()?, number()?)),
            (b"fcTL", Some(all)) => {
                let _sequence = number()?;
                let frame = Size(number()?, number()?);
                size = Some(all.with((number()?, number()?), frame));
            }
            (b"IEND", _) => break,
            _ => {}
        }
        // The checksum.
        let _ = take::<4>(&mut file);
    }
    size
}

/// The size of the screen, and what of the frames reaches beyond it.
fn gif(mut file: &[u8]) -> Option<Size> {
    let file = &mut file;
    let mut size = Size(gif_number(file)?, gif_number(file)?);
    let [flags, _, _] = take(file)?;
    part(file, colors(flags))?;
    while let Some([kind]) = take(file) {
        let is_whole = match kind {
            b',' => {
                let at = (gif_number(file)?, gif_number(file)?);
                size = size.with(at, Size(gif_number(file)?, gif_number(file)?));
                gif_frame(file).is_some()
            }
            b'!' => take::<1>(file).and_then(|_| blocks(file)).is_some(),
            // The end, or what comes after it.
            _ => false,
        };
        // One that breaks off shows what is there of it.
        if !is_whole {
            break;
        }
    }
    Some(size)
}

fn gif_number(file: &mut &[u8]) -> Option<u32> {
    take(file).map(|bytes| u16::from_le_bytes(bytes).into())
}

/// Skips what comes after the size of a frame.
fn gif_frame(file: &mut &[u8]) -> Option<()> {
    let [flags] = take(file)?;
    part(file, colors(flags))?;
    let _size_of_codes = take::<1>(file)?;
    blocks(file)
}

/// How long the table of colours is that these flags of a GIF tell of.
fn colors(flags: u8) -> usize {
    match flags & 0x80 {
        0 => 0,
        _ => 3 << ((flags & 7) + 1),
    }
}

/// Skips the blocks up to an empty one.
fn blocks(file: &mut &[u8]) -> Option<()> {
    loop {
        match take(file)? {
            [0] => return Some(()),
            [length] => part(file, length.into())?,
        };
    }
}

/// The size of the canvas, or of the picture when there is only that, and what
/// of the frames reaches beyond it.
fn webp(mut file: &[u8]) -> Option<Size> {
    let number = |chunk: &mut &[u8]| take(chunk).map(|[a, b, c]| u32::from_le_bytes([a, b, c, 0]));
    let mut size = None;
    while let Some(kind) = take::<4>(&mut file) {
        let length = usize::try_from(u32::from_le_bytes(take(&mut file)?)).ok()?;
        // The last one may break off.
        let chunk = &mut part(&mut file, length).unwrap_or_else(|| std::mem::take(&mut file));
        // Each begins at an even place.
        let _ = part(&mut file, length % 2);
        let (at, part) = match &kind {
            b"VP8X" => {
                let _flags = take::<4>(chunk)?;
                ((0, 0), Size(number(chunk)? + 1, number(chunk)? + 1))
            }
            b"ANMF" => {
                let at = (number(chunk)? * 2, number(chunk)? * 2);
                (at, Size(number(chunk)? + 1, number(chunk)? + 1))
            }
            b"VP8 " => {
                let [_, _, _, 0x9d, 0x01, 0x2a, a, b, c, d] = take(chunk)? else {
                    return None;
                };
                let side = |bytes| u32::from(u16::from_le_bytes(bytes) & 0x3fff);
                ((0, 0), Size(side([a, b]), side([c, d])))
            }
            b"VP8L" => {
                let [0x2f, a, b, c, d] = take(chunk)? else {
                    return None;
                };
                let bits = u32::from_le_bytes([a, b, c, d]);
                ((0, 0), Size((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
            }
            _ => continue,
        };
        size = Some(size.unwrap_or(Size(0, 0)).with(at, part));
    }
    size
}
