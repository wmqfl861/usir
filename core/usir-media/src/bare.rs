// SPDX-License-Identifier: AGPL-3.0-only

//! A picture as others get it: what it takes to show it, and nothing else.
//!
//! Cameras write into a picture where and when it was taken and with what,
//! and programs what it looked like before they changed it. Instead of
//! looking for all that, this takes over only what is needed to unpack it,
//! part by part, so that what it does not know does not get through either.
//! The pixels stay as they are in the file, bit by bit.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use crate::orientation::Orientation;
use crate::picture::{Kind, Picture, Size};
use crate::profile;

/// How long the EXIF of a WebP file can be to be looked at. In a JPEG file it is
/// no longer than this.
const MAX_EXIF_BYTES: u64 = 1 << 16;

/// Of how many parts the new file is made at most. One with some thousand
/// frames has fewer.
const MAX_PARTS: usize = 1 << 17;

/// In how many scans a JPEG file comes at most. Programs make about ten; each
/// takes about as long to unpack as a picture that comes in one.
const MAX_SCANS: usize = 100;

/// How many pixels a picture has at most that is unpacked. There are phones
/// that take photos of 200 million.
const MAX_PIXELS: u64 = 220_000_000;

/// How long a side of it is at most. What the pixels of a smaller one are made
/// of takes some bytes for each that is there in a row, before the first of
/// them is read. The longest screenshots have some ten thousand.
const MAX_SIDE: u32 = 1_000_000;

/// How much memory it may take to unpack a picture. The usual ones take far
/// less: a photo in a JPEG file comes at a fraction of its size, a PNG file
/// line by line.
pub(crate) const MAX_MEMORY: u64 = 256 << 20;

/// A picture file without anything that it does not take to show it. It reads
/// like a file of its own.
pub struct Bare<F> {
    file: F,
    /// What it is made of, each with where it begins in the new file.
    parts: Vec<(u64, Part)>,
    size: u64,
    found: Found,
    /// Where the next byte to read stands in the new file.
    at: u64,
}

/// What a walk through a file finds out about the picture.
#[derive(Clone, Copy)]
struct Found {
    picture: Picture,
    orientation: Orientation,
    moves: bool,
    has_own_colors: bool,
    /// How much it takes to unpack it, besides its pixels at their new size.
    memory: u64,
}

/// A part of the new file.
enum Part {
    /// So many bytes of the old file.
    Old { begin: u64, length: u64 },
    /// Bytes that are not in it like this.
    New(Vec<u8>),
}

impl Part {
    fn length(&self) -> u64 {
        match self {
            Self::Old { length, .. } => *length,
            Self::New(bytes) => bytes.len() as u64,
        }
    }
}

impl<F: Read + Seek> Bare<F> {
    /// The picture in `file`. Fails with [`InvalidData`] or [`UnexpectedEof`]
    /// when that is no picture that this can read as a whole.
    ///
    /// [`InvalidData`]: io::ErrorKind::InvalidData
    /// [`UnexpectedEof`]: io::ErrorKind::UnexpectedEof
    pub fn of(mut file: F) -> io::Result<Self> {
        let length = file.seek(SeekFrom::End(0))?;
        file.rewind()?;
        let mut walk = Walk {
            file: BufReader::new(file),
            at: 0,
            length,
            parts: Vec::new(),
            has_too_many_parts: false,
        };
        let found = match walk.next()? {
            [0xff, 0xd8] => jpeg(&mut walk)?,
            [0x89, b'P'] if walk.next()? == *b"NG\r\n\x1a\n" => png(&mut walk)?,
            [b'G', b'I'] if matches!(&walk.next()?, b"F87a" | b"F89a") => gif(&mut walk)?,
            [b'R', b'I'] if walk.next()? == *b"FF" => webp(&mut walk)?,
            _ => return Err(unreadable("no picture that the app knows")),
        };
        if walk.has_too_many_parts {
            return Err(unreadable("too many parts"));
        }
        let mut size = 0;
        let parts = walk.parts.into_iter().map(|part| {
            let begin = size;
            size += part.length();
            (begin, part)
        });
        Ok(Self {
            parts: parts.collect(),
            size,
            file: walk.file.into_inner(),
            found,
            at: 0,
        })
    }

    /// How long the new file is, in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// What kind of file it is, and the pixels as they are in it: see
    /// [`Self::orientation`].
    pub fn picture(&self) -> Picture {
        self.found.picture
    }

    /// How it has to be turned to stand upright. The new file says so too.
    pub fn orientation(&self) -> Orientation {
        self.found.orientation
    }

    /// Whether it moves.
    pub fn moves(&self) -> bool {
        self.found.moves
    }

    /// Whether it says what the numbers of its colours mean as only a file of
    /// this kind can. What is brighter than white is one of those.
    pub fn has_own_colors(&self) -> bool {
        self.found.has_own_colors
    }

    /// Whether a phone can unpack it, soon and in its memory, whatever the
    /// file says.
    pub fn can_be_unpacked(&self) -> bool {
        let Picture { width, height, .. } = self.found.picture;
        let is_too_long = width.max(height) > MAX_SIDE;
        !is_too_long && self.found.picture.pixels() <= MAX_PIXELS && self.found.memory <= MAX_MEMORY
    }
}

impl<F: Read + Seek> Read for Bare<F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let number = self.parts.partition_point(|(begin, _)| *begin <= self.at);
        let Some((begin, part)) = number.checked_sub(1).map(|number| &self.parts[number]) else {
            return Ok(0);
        };
        let into = self.at - begin;
        let left = part.length().saturating_sub(into);
        let most = usize::try_from(left).map_or(buffer.len(), |left| left.min(buffer.len()));
        if most == 0 {
            return Ok(0);
        }
        let buffer = &mut buffer[..most];
        let count = match part {
            Part::Old { begin, .. } => {
                self.file.seek(SeekFrom::Start(begin + into))?;
                // The file had it before.
                match self.file.read(buffer)? {
                    0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                    count => count,
                }
            }
            Part::New(bytes) => {
                buffer.copy_from_slice(&bytes[into as usize..][..most]);
                most
            }
        };
        self.at += count as u64;
        Ok(count)
    }
}

impl<F: Read + Seek> Seek for Bare<F> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// That a file is no picture that this can read.
pub(crate) fn unreadable(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Goes through a file from its beginning and notes what the new one takes
/// over.
struct Walk<F> {
    file: BufReader<F>,
    /// Where the next byte stands.
    at: u64,
    /// How long the file is.
    length: u64,
    parts: Vec<Part>,
    has_too_many_parts: bool,
}

impl<F: Read + Seek> Walk<F> {
    /// The next `N` bytes.
    fn next<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes)?;
        self.at += N as u64;
        Ok(bytes)
    }

    /// The next `length` bytes.
    fn bytes(&mut self, length: u64) -> io::Result<Vec<u8>> {
        self.has(length)?;
        let mut bytes = vec![0; length as usize];
        self.file.read_exact(&mut bytes)?;
        self.at += length;
        Ok(bytes)
    }

    /// Goes over the next `length` bytes.
    fn skip(&mut self, length: u64) -> io::Result<()> {
        self.has(length)?;
        self.file.seek_relative(length as i64)?;
        self.at += length;
        Ok(())
    }

    /// Whether the file goes on for so long.
    fn has(&self, length: u64) -> io::Result<()> {
        match length <= self.length.saturating_sub(self.at) {
            true => Ok(()),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }

    /// Takes over what stands between `begin` and here.
    fn keep(&mut self, begin: u64) {
        self.keep_until(begin, self.at);
    }

    fn keep_until(&mut self, begin: u64, end: u64) {
        match self.parts.last_mut() {
            Some(Part::Old { begin: last, length }) if *last + *length == begin => *length = end - *last,
            _ if begin < end => self.add(Part::Old {
                begin,
                length: end - begin,
            }),
            _ => {}
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        match self.parts.last_mut() {
            Some(Part::New(last)) => last.extend_from_slice(bytes),
            _ => self.add(Part::New(bytes.to_vec())),
        }
    }

    fn add(&mut self, part: Part) {
        match self.parts.len() < MAX_PARTS {
            true => self.parts.push(part),
            false => self.has_too_many_parts = true,
        }
    }
}

/// A JPEG file, from behind its first marker.
fn jpeg<F: Read + Seek>(walk: &mut Walk<F>) -> io::Result<Found> {
    let mut frame: Option<Frame> = None;
    let mut scans = 0;
    let mut is_jfif = false;
    let mut transform = None;
    let mut exif = None;
    let mut profile = Pieces::default();
    loop {
        let marker = match walk.marker() {
            // One that breaks off shows what is there of it.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            marker => marker?,
        };
        let begin = walk.at - 2;
        match marker {
            // The end. What comes behind it does not belong to the picture:
            // the film of a photo that moves, or what was cut off.
            0xd9 => break,
            // These stand alone, and mean nothing here.
            0x01 | 0xd0..=0xd7 => continue,
            _ => {}
        }
        let length = u16::from_be_bytes(walk.next()?);
        let segment = walk.bytes(
            u64::from(length)
                .checked_sub(2)
                .ok_or(unreadable("a segment without a length"))?,
        )?;
        let is_whole = match marker {
            // The tables.
            0xc4 => are_codes(&segment),
            0xdb => are_steps(&segment),
            // After how many blocks a scan can be read anew.
            0xdd => segment.len() == 2,
            0xc0..=0xc2 => {
                let new = Frame::of(marker, &segment);
                // Which one counts would be up to whoever unpacks it.
                let is_only = frame.is_none();
                frame = new;
                is_only && frame.is_some()
            }
            0xda => {
                scans += 1;
                let colors = usize::from(*segment.first().unwrap_or(&0));
                let is_header = matches!(colors, 1..=4) && segment.len() == 4 + 2 * colors;
                frame.is_some() && scans <= MAX_SCANS && is_header
            }
            0xe0 => {
                is_jfif |= segment.starts_with(b"JFIF\0");
                continue;
            }
            0xe1 => {
                if let (None, Some([b'E', b'x', b'i', b'f', 0, _, rest @ ..])) = (exif, segment.get(..)) {
                    exif = Some(Orientation::of(rest));
                }
                continue;
            }
            0xe2 => {
                profile.take(&segment);
                continue;
            }
            0xee => {
                if let [b'A', b'd', b'o', b'b', b'e', _, _, _, _, _, _, how, ..] = segment[..] {
                    transform = Some(how);
                }
                continue;
            }
            // The other notes of programs, remarks, and the number of lines,
            // which the frame has said already.
            0xe3..=0xef | 0xfe | 0xdc => continue,
            _ => false,
        };
        if !is_whole {
            return Err(unreadable("a segment of a JPEG file that is none"));
        }
        walk.keep(begin);
        if marker == 0xda {
            walk.scan()?;
        }
    }
    let frame = frame
        .filter(|_| scans > 0)
        .ok_or(unreadable("a JPEG file without a picture"))?;
    walk.write(&[0xff, 0xd9]);

    // Whatever says how to read the rest comes first.
    let orientation = exif.unwrap_or_default();
    let mut head = vec![0xff, 0xd8];
    if is_jfif {
        // The same as in what the app has packed itself, so that this goes on
        // to somebody else as it is.
        head.extend_from_slice(b"\xff\xe0\0\x10JFIF\0\x01\x02\0\0\x01\0\x01\0\0");
    }
    if !orientation.is_upright() {
        head.extend_from_slice(b"\xff\xe1\0\x22Exif\0\0");
        head.extend_from_slice(&orientation.exif());
    }
    if let Some(how) = transform {
        head.extend_from_slice(b"\xff\xee\0\x0eAdobe\0\x64\0\0\0\0");
        head.push(how);
    }
    let profile = profile
        .whole()
        .and_then(|profile| profile::bare(&profile, frame.space()));
    for (number, pieces) in profile.iter().flat_map(|profile| {
        let count = profile.len().div_ceil(Pieces::LONGEST) as u8;
        profile
            .chunks(Pieces::LONGEST)
            .zip(1..)
            .map(move |(piece, number)| ([number, count], piece))
    }) {
        head.extend_from_slice(b"\xff\xe2");
        head.extend_from_slice(&((pieces.len() + 16) as u16).to_be_bytes());
        head.extend_from_slice(Pieces::NAME);
        head.extend_from_slice(&number);
        head.extend_from_slice(pieces);
    }
    walk.parts.insert(0, Part::New(head));
    Ok(Found {
        picture: frame.picture()?,
        orientation,
        moves: false,
        has_own_colors: false,
        memory: frame.memory(),
    })
}

impl<F: Read + Seek> Walk<F> {
    /// The next marker of a JPEG file. Whoever reads one skips what does not
    /// belong between the segments.
    fn marker(&mut self) -> io::Result<u8> {
        loop {
            while self.next()? != [0xff] {}
            let code = loop {
                match self.next()? {
                    [0xff] => {}
                    [code] => break code,
                }
            };
            if code != 0 {
                return Ok(code);
            }
        }
    }

    /// Takes over the pixels behind the header of a scan, all up to the next
    /// marker that is not one of theirs.
    fn scan(&mut self) -> io::Result<()> {
        let mut begin = self.at;
        loop {
            let ahead = self.file.fill_buf()?;
            let count = ahead.len();
            let next = ahead.iter().position(|byte| *byte == 0xff);
            let over = next.map_or(count, |next| next + 1);
            self.file.consume(over);
            self.at += over as u64;
            if next.is_none() {
                if count == 0 {
                    self.keep(begin);
                    return Ok(());
                }
                continue;
            }
            match self.file.fill_buf()?.first() {
                // They belong to the pixels: the byte itself, and where one can
                // read them anew.
                Some(0 | 0xd0..=0xd7) => {
                    self.file.consume(1);
                    self.at += 1;
                }
                // There can be any number of these in front of the next one.
                Some(0xff) => {
                    self.keep_until(begin, self.at - 1);
                    begin = self.at;
                }
                _ => {
                    self.keep_until(begin, self.at - 1);
                    self.file.seek_relative(-1)?;
                    self.at -= 1;
                    return Ok(());
                }
            }
        }
    }
}

/// Whether a segment has the tables of codes of a JPEG file, and nothing
/// besides.
fn are_codes(mut segment: &[u8]) -> bool {
    while let Some((head, rest)) = segment.split_first_chunk::<17>() {
        let count = head[1..].iter().map(|count| usize::from(*count)).sum::<usize>();
        match rest.get(count..) {
            Some(rest) if count <= 256 && head[0] & 0xec == 0 => segment = rest,
            _ => return false,
        }
    }
    segment.is_empty()
}

/// Whether a segment has the tables of steps of a JPEG file, and nothing
/// besides.
fn are_steps(mut segment: &[u8]) -> bool {
    while let [kind, rest @ ..] = segment {
        match rest.get(64 << (kind >> 4 & 1)..) {
            Some(rest) if kind & 0xec == 0 => segment = rest,
            _ => return false,
        }
    }
    true
}

/// The header of the picture in a JPEG file.
struct Frame {
    is_in_steps: bool,
    size: Size,
    /// How many samples of each colour a block has across and down.
    colors: Vec<(u8, u8)>,
}

impl Frame {
    /// `None` for what nobody unpacks: anything but eight bits for each of one,
    /// three or four colours.
    fn of(marker: u8, segment: &[u8]) -> Option<Self> {
        let [8, a, b, c, d, count @ (1 | 3 | 4), colors @ ..] = segment else {
            return None;
        };
        if colors.len() != 3 * usize::from(*count) {
            return None;
        }
        let colors = colors.chunks(3).map(|color| match (color[1] >> 4, color[1] & 15) {
            (across @ 1..=4, down @ 1..=4) if color[2] <= 3 => Some((across, down)),
            _ => None,
        });
        Some(Self {
            is_in_steps: marker == 0xc2,
            size: Size(u16::from_be_bytes([*c, *d]).into(), u16::from_be_bytes([*a, *b]).into()),
            colors: colors.collect::<Option<_>>()?,
        })
    }

    fn picture(&self) -> io::Result<Picture> {
        Picture::with(Kind::Jpeg, self.size).ok_or(unreadable("a JPEG file without pixels"))
    }

    /// The colours that its numbers are about, as a profile names them.
    fn space(&self) -> &'static [u8; 4] {
        match self.colors.len() {
            1 => b"GRAY",
            3 => b"RGB ",
            _ => b"CMYK",
        }
    }

    /// One that comes in steps has to be kept as a whole until the last of
    /// them: two bytes for each sample.
    fn memory(&self) -> u64 {
        if !self.is_in_steps {
            return 0;
        }
        let most = |side: fn(&(u8, u8)) -> u8| self.colors.iter().map(side).max().map_or(1, u64::from);
        let samples = self
            .colors
            .iter()
            .map(|(across, down)| u64::from(across * down))
            .sum::<u64>();
        2 * self.size.pixels() * samples / (most(|color| color.0) * most(|color| color.1))
    }
}

/// The description of the colours of a JPEG file, which can stand in several
/// segments.
#[derive(Default)]
struct Pieces {
    /// How many there are.
    count: Option<u8>,
    pieces: BTreeMap<u8, Vec<u8>>,
    is_broken: bool,
}

impl Pieces {
    const NAME: &[u8; 12] = b"ICC_PROFILE\0";
    /// How much of it a segment can have.
    const LONGEST: usize = 65535 - 16;

    fn take(&mut self, segment: &[u8]) {
        let Some([number, count, piece @ ..]) = segment.strip_prefix(Self::NAME) else {
            return;
        };
        self.is_broken |= *self.count.get_or_insert(*count) != *count
            || !(1..=*count).contains(number)
            || self.pieces.insert(*number, piece.to_vec()).is_some();
    }

    fn whole(self) -> Option<Vec<u8>> {
        let is_whole = !self.is_broken && self.count.map(usize::from) == Some(self.pieces.len());
        is_whole.then(|| self.pieces.into_values().flatten().collect())
    }
}

/// A PNG file, from behind its first eight bytes. Nobody turns the picture in
/// one, not the app either, whatever its EXIF says.
fn png<F: Read + Seek>(walk: &mut Walk<F>) -> io::Result<Found> {
    walk.write(b"\x89PNG\r\n\x1a\n");
    let begin = walk.at;
    let [
        0,
        0,
        0,
        13,
        b'I',
        b'H',
        b'D',
        b'R',
        a,
        b,
        c,
        d,
        e,
        f,
        g,
        h,
        _,
        colors,
        _,
        _,
        lines,
    ] = walk.next()?
    else {
        return Err(unreadable("a PNG file that does not begin with its header"));
    };
    // Grey ones, with and without what is clear.
    let space = if matches!(colors, 0 | 4) { b"GRAY" } else { b"RGB " };
    walk.skip(4)?;
    walk.keep(begin);
    let screen = Size(u32::from_be_bytes([a, b, c, d]), u32::from_be_bytes([e, f, g, h]));
    let mut size = screen;
    let (mut has_pixels, mut moves, mut has_profile, mut code) = (false, false, false, None);
    loop {
        let begin = walk.at;
        let [a, b, c, d, kind @ ..] = walk.next::<8>()?;
        let length = u64::from(u32::from_be_bytes([a, b, c, d]));
        let is_needed = match &kind {
            b"IEND" => {
                walk.skip(4)?;
                break;
            }
            b"PLTE" => length <= 3 * 256,
            b"IDAT" => {
                has_pixels = true;
                true
            }
            // What is clear.
            b"tRNS" => length <= 256,
            // What the numbers of the colours mean.
            b"gAMA" => length == 4,
            b"cHRM" => length == 32,
            b"sRGB" => length == 1,
            b"iCCP" if length <= profile::MAX_BYTES && !has_profile => {
                let packed = walk.bytes(length)?;
                walk.skip(4)?;
                if let Some(profile) = unzipped(&packed).and_then(|profile| profile::bare(&profile, space)) {
                    walk.write(&zipped(&profile)?);
                    has_profile = true;
                }
                continue;
            }
            b"cICP" if length == 4 => {
                let [colors, curve, ..] = walk.next::<4>()?;
                code = Some([colors, curve]);
                walk.skip(4)?;
                walk.keep(begin);
                continue;
            }
            b"mDCV" => length == 24,
            b"cLLI" => length == 8,
            // The frames of one that moves.
            b"acTL" => length == 8,
            b"fcTL" if length == 26 => {
                let [_, _, _, _, a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = walk.next::<20>()?;
                let [width, height, x, y] =
                    [[a, b, c, d], [e, f, g, h], [i, j, k, l], [m, n, o, p]].map(u32::from_be_bytes);
                size = size.with((x, y), Size(width, height));
                walk.skip(6 + 4)?;
                walk.keep(begin);
                continue;
            }
            b"fdAT" => {
                moves = true;
                true
            }
            // Nobody can show a picture with something in it that they have to
            // know, and do not.
            [b'A'..=b'Z', ..] => return Err(unreadable("a PNG file with something unknown")),
            _ => false,
        };
        walk.skip(length + 4)?;
        if is_needed {
            walk.keep(begin);
        }
    }
    if !has_pixels {
        return Err(unreadable("a PNG file without a picture"));
    }
    walk.write(b"\0\0\0\0IEND\xae\x42\x60\x82");
    Ok(Found {
        picture: Picture::with(Kind::Png, size).ok_or(unreadable("a PNG file without pixels"))?,
        orientation: Orientation::default(),
        moves,
        has_own_colors: match code {
            // The curves of ITU-R BT.2100, which go beyond white.
            Some([_, 16 | 18]) => true,
            // Those of sRGB, as everywhere.
            None | Some([1, 13]) => false,
            Some(_) => !has_profile,
        },
        // When its lines come in turns, they are only complete at the end.
        memory: match lines {
            0 => 0,
            _ => screen.pixels().saturating_mul(4),
        },
    })
}

/// The profile in a chunk of a PNG file, behind a name of up to 79 letters.
fn unzipped(chunk: &[u8]) -> Option<Vec<u8>> {
    let end = chunk.iter().take(80).position(|&letter| letter == 0)?;
    if end == 0 {
        return None;
    }
    let [0, 0, packed @ ..] = chunk.get(end..)? else {
        return None;
    };
    let mut profile = Vec::new();
    // Some bytes can become a great many.
    let mut unpacked = ZlibDecoder::new(packed).take(profile::MAX_BYTES);
    unpacked.read_to_end(&mut profile).ok()?;
    Some(profile)
}

/// The chunk of a PNG file for `profile`, as those have it that the app makes
/// smaller: its name says nothing.
fn zipped(profile: &[u8]) -> io::Result<Vec<u8>> {
    let mut chunk = ZlibEncoder::new(b"iCCP_\0\0".to_vec(), Compression::default());
    chunk.write_all(profile)?;
    let chunk = chunk.finish()?;
    let mut sum = flate2::Crc::new();
    sum.update(&chunk);
    let length = (chunk.len() - 4) as u32;
    Ok([&length.to_be_bytes()[..], &chunk, &sum.sum().to_be_bytes()].concat())
}

/// A GIF file, from behind its first six bytes.
fn gif<F: Read + Seek>(walk: &mut Walk<F>) -> io::Result<Found> {
    let number = |a, b| u32::from(u16::from_le_bytes([a, b]));
    let [a, b, c, d, flags, _, _] = walk.next()?;
    let mut size = Size(number(a, b), number(c, d));
    walk.skip(colors(flags))?;
    walk.keep(0);
    let mut frames = 0;
    loop {
        let begin = walk.at;
        // Some have no end.
        let kind = match walk.next() {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => break,
            kind => kind?,
        };
        match kind {
            // A frame.
            [b','] => {
                let [a, b, c, d, e, f, g, h, flags] = walk.next()?;
                size = size.with((number(a, b), number(c, d)), Size(number(e, f), number(g, h)));
                walk.skip(colors(flags) + 1)?;
                walk.blocks()?;
                walk.keep(begin);
                frames += 1;
            }
            [b'!'] => match walk.next()? {
                // How long a frame stays, and what of it is clear.
                [0xf9] => {
                    let [4, _, _, _, _, 0] = walk.next()? else {
                        return Err(unreadable("a GIF file with something unknown"));
                    };
                    walk.keep(begin);
                }
                [0xff] => {
                    let [length] = walk.next()?;
                    let name = walk.bytes(length.into())?;
                    let is_about_frames = matches!(&name[..], b"NETSCAPE2.0" | b"ANIMEXTS1.0");
                    while let [length @ 1..=255] = walk.next()? {
                        let block = walk.bytes(length.into())?;
                        // How often it repeats.
                        if let ([1, a, b], true) = (&block[..], is_about_frames) {
                            walk.write(b"!\xff\x0bNETSCAPE2.0\x03\x01");
                            walk.write(&[*a, *b, 0]);
                        }
                    }
                }
                // Remarks, and text to be written over it, which nobody does.
                _ => walk.blocks()?,
            },
            // The end, or what comes behind it.
            _ => break,
        }
    }
    if frames == 0 {
        return Err(unreadable("a GIF file without a picture"));
    }
    walk.write(b";");
    Ok(Found {
        picture: Picture::with(Kind::Gif, size).ok_or(unreadable("a GIF file without pixels"))?,
        orientation: Orientation::default(),
        moves: frames > 1,
        has_own_colors: false,
        // A frame can be as large as all of it, with four bytes a pixel.
        memory: 4 * size.pixels(),
    })
}

/// How long the table of colours is that these flags of a GIF tell of.
fn colors(flags: u8) -> u64 {
    crate::picture::colors(flags) as u64
}

impl<F: Read + Seek> Walk<F> {
    /// Goes over the blocks of a GIF file up to an empty one.
    fn blocks(&mut self) -> io::Result<()> {
        loop {
            match self.next()? {
                [0] => return Ok(()),
                [length] => self.skip(length.into())?,
            }
        }
    }
}

/// A WebP file, from behind its first four bytes.
fn webp<F: Read + Seek>(walk: &mut Walk<F>) -> io::Result<Found> {
    const HAS_PROFILE: u8 = 0x20;
    const HAS_EXIF: u8 = 0x08;
    const HAS_XMP: u8 = 0x04;
    let [a, b, c, d, b'W', b'E', b'B', b'P'] = walk.next()? else {
        return Err(unreadable("no picture that the app knows"));
    };
    let end = 8 + u64::from(u32::from_le_bytes([a, b, c, d]));
    // What the first chunk says of one that is more than its pixels.
    let mut canvas = None;
    let mut size = Size(0, 0);
    let mut orientation = Orientation::default();
    let (mut has_pixels, mut moves, mut has_profile) = (false, false, false);
    while walk.at < end {
        let begin = walk.at;
        let chunk = walk.chunk(end)?;
        match &chunk.kind {
            b"VP8X" if begin == 12 && chunk.length == 10 => {
                let says: [u8; 10] = walk.next()?;
                let [_, _, _, _, a, b, c, d, e, f] = says;
                let side = |a, b, c| u32::from_le_bytes([a, b, c, 0]) + 1;
                size = size.with((0, 0), Size(side(a, b, c), side(d, e, f)));
                canvas = Some(says);
                continue;
            }
            b"VP8X" => return Err(unreadable("a WebP file with two headers")),
            b"VP8 " | b"VP8L" => {
                has_pixels = true;
                size = size.with((0, 0), walk.pixels(&chunk)?);
            }
            b"ALPH" => walk.skip(chunk.length)?,
            b"ANIM" if chunk.length == 6 => walk.skip(chunk.length)?,
            b"ICCP" if chunk.length <= profile::MAX_BYTES && !has_profile => {
                let profile = walk.bytes(chunk.length)?;
                walk.skip(chunk.padding)?;
                if let Some(profile) = profile::bare(&profile, b"RGB ") {
                    // Its length is even: it needs no byte to fill it up.
                    walk.write(&[b"ICCP", &(profile.len() as u32).to_le_bytes()[..], &profile].concat());
                    has_profile = true;
                }
                continue;
            }
            b"ANMF" => {
                has_pixels = true;
                moves = true;
                size = walk.frame(&chunk, size)?;
                continue;
            }
            b"EXIF" if chunk.length <= MAX_EXIF_BYTES => {
                orientation = Orientation::of(&walk.bytes(chunk.length)?);
                walk.skip(chunk.padding)?;
                continue;
            }
            _ => {
                walk.skip(chunk.length + chunk.padding)?;
                continue;
            }
        }
        walk.skip(chunk.padding)?;
        walk.keep(begin);
    }
    if !has_pixels {
        return Err(unreadable("a WebP file without a picture"));
    }
    let mut head = Vec::new();
    if let Some(mut says) = canvas {
        says[0] &= !(HAS_PROFILE | HAS_EXIF | HAS_XMP);
        if has_profile {
            says[0] |= HAS_PROFILE;
        }
        if !orientation.is_upright() {
            says[0] |= HAS_EXIF;
            walk.write(b"EXIF\x1a\0\0\0");
            walk.write(&orientation.exif());
        }
        head.extend_from_slice(b"VP8X\x0a\0\0\0");
        head.extend_from_slice(&says);
    } else {
        // Nobody looks for it then.
        orientation = Orientation::default();
    }
    let length = walk.parts.iter().map(Part::length).sum::<u64>() + head.len() as u64 + 4;
    let length = u32::try_from(length).map_err(|_| unreadable("a WebP file that is too long"))?;
    head.splice(..0, [b"RIFF", &length.to_le_bytes()[..], b"WEBP"].concat());
    walk.parts.insert(0, Part::New(head));
    Ok(Found {
        picture: Picture::with(Kind::WebP, size).ok_or(unreadable("a WebP file without pixels"))?,
        orientation,
        moves,
        has_own_colors: false,
        // Some are unpacked with four bytes for each pixel first.
        memory: size.pixels().saturating_mul(8),
    })
}

/// The header of a chunk of a WebP file.
struct Chunk {
    kind: [u8; 4],
    length: u64,
    /// Each begins at an even place.
    padding: u64,
}

impl<F: Read + Seek> Walk<F> {
    /// The header of the next chunk, which goes no further than `end`.
    fn chunk(&mut self, end: u64) -> io::Result<Chunk> {
        let [a, b, c, d, e, f, g, h] = self.next()?;
        let length = u64::from(u32::from_le_bytes([e, f, g, h]));
        let padding = length % 2;
        if self.at + length + padding > end {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(Chunk {
            kind: [a, b, c, d],
            length,
            padding,
        })
    }

    /// Goes over the pixels in `chunk`. Gives the size at their beginning.
    fn pixels(&mut self, chunk: &Chunk) -> io::Result<Size> {
        let begin: [u8; 10] = match chunk.length {
            0..10 => return Err(unreadable("a WebP file with a chunk that is too short")),
            _ => self.next()?,
        };
        self.skip(chunk.length - 10)?;
        crate::picture::webp_size(&chunk.kind, &begin).ok_or(unreadable("a WebP file without pixels"))
    }

    /// Takes over a frame without what does not belong there. Gives `size`
    /// with what the frame takes.
    fn frame(&mut self, chunk: &Chunk, size: Size) -> io::Result<Size> {
        let end = self.at + chunk.length;
        if chunk.length < 16 {
            return Err(unreadable("a WebP file with a frame that is too short"));
        }
        let head: [u8; 16] = self.next()?;
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], 0]);
        let size = size.with((2 * number(0), 2 * number(3)), Size(number(6) + 1, number(9) + 1));
        let first = self.parts.len();
        // It gets its place in front of what is in it.
        self.add(Part::New(Vec::new()));
        let mut length = 16;
        while self.at < end {
            let begin = self.at;
            let inner = self.chunk(end)?;
            self.skip(inner.length + inner.padding)?;
            if matches!(&inner.kind, b"ALPH" | b"VP8 " | b"VP8L") {
                self.keep(begin);
                length += self.at - begin;
            }
        }
        let mut new = b"ANMF".to_vec();
        new.extend_from_slice(&(length as u32).to_le_bytes());
        new.extend_from_slice(&head);
        if let Some(head) = self.parts.get_mut(first) {
            *head = Part::New(new);
        }
        Ok(size)
    }
}
