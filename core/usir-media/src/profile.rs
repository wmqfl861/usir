// SPDX-License-Identifier: AGPL-3.0-only

//! What the numbers of a picture's colours mean: an ICC profile (ICC.1:2022).
//!
//! Without it the photos of many phones look pale. But programs also write
//! into it when it was made, with what and for which device; a Mac writes the
//! serial number of the screen. So a picture that goes out gets a new one,
//! with only what it takes to show the colours. Every profile has to have a
//! name and a line about its rights: these say nothing.

/// How long one is at most. Those of cameras and screens have some hundred
/// bytes, those of printers a megabyte.
pub const MAX_BYTES: u64 = 4 << 20;

/// What each begins with, before the table of what else there is.
const HEADER: usize = 128;

/// The light that all colours in a profile are seen in, D50.
const LIGHT: [u8; 12] = [0, 0, 0xf6, 0xd6, 0, 1, 0, 0, 0, 0, 0xd3, 0x2d];

/// What the numbers of the colours can be explained by, and what stands there.
const NEEDED: [(&[u8; 4], What); 17] = [
    (b"wtpt", What::Color),
    (b"chad", What::Matrix),
    (b"rXYZ", What::Color),
    (b"gXYZ", What::Color),
    (b"bXYZ", What::Color),
    (b"rTRC", What::Curve),
    (b"gTRC", What::Curve),
    (b"bTRC", What::Curve),
    (b"kTRC", What::Curve),
    (b"cicp", What::Code),
    (b"A2B0", What::Table),
    (b"A2B1", What::Table),
    (b"A2B2", What::Table),
    (b"B2A0", What::Table),
    (b"B2A1", What::Table),
    (b"B2A2", What::Table),
    (b"gamt", What::Table),
];

/// Each of these is enough to know what the numbers mean.
const ENOUGH: [&[&[u8; 4]]; 5] = [
    &[b"kTRC"],
    &[b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC"],
    &[b"A2B0"],
    &[b"A2B1"],
    &[b"A2B2"],
];

/// A new profile with only what it takes to show the colours that `profile` is
/// about. `None` when it does not explain those of `space`.
pub fn bare(profile: &[u8], space: &[u8; 4]) -> Option<Vec<u8>> {
    let old = Old::of(profile)?;
    let (header, major) = header(old.header, space)?;
    let mut new = New::default();
    new.put(b"desc", words(b"desc", major, str::from_utf8(space).ok()?.trim_end()));
    new.put(b"cprt", words(b"text", major, ""));
    for (name, what) in NEEDED {
        if let Some(value) = old.find(name).and_then(|value| what.only(value)) {
            new.put(name, value);
        }
        if new.values.len() as u64 > MAX_BYTES {
            return None;
        }
    }
    let is_enough = ENOUGH.iter().any(|names| names.iter().all(|name| new.has(name)));
    is_enough.then(|| new.after(header))
}

/// What a new profile for the colours of `space` begins with, but for how long
/// it is, and its major version.
fn header(old: &[u8; HEADER], space: &[u8; 4]) -> Option<([u8; HEADER], u8)> {
    let major = old[8];
    let is_known = major <= 4
        && matches!(&old[12..16], b"scnr" | b"mntr" | b"prtr" | b"spac")
        && old[16..20] == *space
        && matches!(&old[20..24], b"XYZ " | b"Lab ")
        && old[36..40] == *b"acsp";
    let mut new = [0; HEADER];
    // Its version, for what kind of device it is and which colours it is about.
    new[8..10].copy_from_slice(&old[8..10]);
    new[12..24].copy_from_slice(&old[12..24]);
    // Some day it was made on: the first one of the year 2000.
    new[24..30].copy_from_slice(&[7, 208, 0, 1, 0, 1]);
    new[36..40].copy_from_slice(b"acsp");
    // What matters most when colours cannot be shown.
    new[67] = old[67] & 3;
    new[68..80].copy_from_slice(&LIGHT);
    is_known.then_some((new, major))
}

/// One of the texts that a profile has to have, as its version writes them:
/// before the fourth each `kind` had its own way.
fn words(kind: &[u8; 4], major: u8, words: &str) -> Vec<u8> {
    let number = |number: usize| (number as u32).to_be_bytes();
    if major < 4 {
        let words = [words.as_bytes(), b"\0"].concat();
        return match kind {
            // The same again for two other alphabets, where nothing stands.
            b"desc" => [&b"desc\0\0\0\0"[..], &number(words.len()), &words, &[0; 78]].concat(),
            _ => [b"text\0\0\0\0", &words[..]].concat(),
        };
    }
    let words = words.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>();
    // One text, in the English of the US, which begins after 28 bytes.
    [
        &b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0cenUS"[..],
        &number(words.len()),
        &number(28),
        &words,
    ]
    .concat()
}

/// A profile as a program wrote it.
struct Old<'a> {
    bytes: &'a [u8],
    header: &'a [u8; HEADER],
    /// The name of each thing, where it begins and how long it is.
    table: &'a [[u8; 12]],
}

impl<'a> Old<'a> {
    /// What stands behind it does not belong to it.
    fn of(bytes: &'a [u8]) -> Option<Self> {
        let length = u32::from_be_bytes(*bytes.first_chunk()?);
        if u64::from(length) > MAX_BYTES {
            return None;
        }
        let bytes = bytes.get(..length as usize)?;
        let (header, rest) = bytes.split_first_chunk()?;
        let (count, rest) = rest.split_first_chunk()?;
        let (table, _) = rest.as_chunks();
        Some(Self {
            bytes,
            header,
            table: table.get(..u32::from_be_bytes(*count) as usize)?,
        })
    }

    fn find(&self, name: &[u8; 4]) -> Option<&'a [u8]> {
        let entry = self.table.iter().find(|entry| entry.starts_with(name))?;
        let [_, _, _, _, a, b, c, d, e, f, g, h] = *entry;
        let [begin, length] = [[a, b, c, d], [e, f, g, h]].map(|number| u32::from_be_bytes(number) as usize);
        self.bytes.get(begin..begin.checked_add(length)?)
    }
}

/// What stands in a profile under a name. Each value begins with its kind and
/// four bytes that mean nothing.
#[derive(Clone, Copy)]
enum What {
    /// A colour as three numbers.
    Color,
    /// Nine numbers that change a colour for another light.
    Matrix,
    /// How bright each number is.
    Curve,
    /// The colours have a number of their own (ITU-T H.273).
    Code,
    /// Which colour is meant by which numbers.
    Table,
}

impl What {
    /// `value` without what does not belong to it; `None` when it is something
    /// else.
    fn only(self, value: &[u8]) -> Option<Vec<u8>> {
        let (kind, _) = value.split_first_chunk::<4>()?;
        let says = value.get(8..)?;
        let length = match (self, kind) {
            (Self::Color, b"XYZ ") => 12,
            (Self::Matrix, b"sf32") => 36,
            (Self::Code, b"cicp") => 4,
            (Self::Curve, b"curv") => {
                let count = u32::from_be_bytes(*says.first_chunk()?) as usize;
                count.checked_mul(2)?.checked_add(4)?
            }
            // One of five functions, by how many numbers each needs.
            (Self::Curve, b"para") => {
                let function = usize::from(u16::from_be_bytes(*says.first_chunk()?));
                4 + 4 * [1, 3, 4, 5, 7].get(function)?
            }
            (Self::Table, b"mft1" | b"mft2") => table(kind, says)?,
            // Says in many places where the next part of it is.
            (Self::Table, b"mAB " | b"mBA ") => says.len(),
            _ => return None,
        };
        Some([kind, &[0; 4], says.get(..length)?].concat())
    }
}

/// How long a table is of one of the two kinds that have nothing but numbers of
/// one or of two bytes.
fn table(kind: &[u8; 4], says: &[u8]) -> Option<usize> {
    let [colors, results, steps] = says.first_chunk::<3>()?.map(usize::from);
    let grid = steps.checked_pow(colors as u32)?.checked_mul(results)?;
    if kind == b"mft1" {
        return grid.checked_add(40 + 256 * (colors + results));
    }
    let [a, b, c, d] = *says.get(40..44)?.first_chunk()?;
    let [before, after] = [[a, b], [c, d]].map(|number| usize::from(u16::from_be_bytes(number)));
    let count = grid.checked_add(before * colors + after * results)?;
    count.checked_mul(2)?.checked_add(44)
}

/// A new profile that is being made.
#[derive(Default)]
struct New {
    /// The name of each thing, where it begins in `values` and how long it is.
    table: Vec<([u8; 4], usize, usize)>,
    values: Vec<u8>,
}

impl New {
    fn has(&self, name: &[u8; 4]) -> bool {
        self.table.iter().any(|(it, ..)| it == name)
    }

    fn put(&mut self, name: &[u8; 4], value: Vec<u8>) {
        let length = value.len();
        // What the colours have in common, usually their curve, is there once.
        let same = self.table.iter().find_map(|&(_, begin, length)| {
            let there = self.values.get(begin..begin + length)?;
            (there == value).then_some(begin)
        });
        let begin = same.unwrap_or(self.values.len());
        if same.is_none() {
            self.values.extend(value);
            // Each begins at a multiple of four.
            self.values.resize(self.values.len().next_multiple_of(4), 0);
        }
        self.table.push((*name, begin, length));
    }

    /// The whole of it, behind `header`.
    fn after(self, header: [u8; HEADER]) -> Vec<u8> {
        let first = HEADER + 4 + 12 * self.table.len();
        let mut new = header.to_vec();
        new.extend((self.table.len() as u32).to_be_bytes());
        for (name, begin, length) in self.table {
            new.extend(name);
            new.extend(
                [first + begin, length]
                    .map(|number| (number as u32).to_be_bytes())
                    .concat(),
            );
        }
        new.extend(self.values);
        let length = (new.len() as u32).to_be_bytes();
        new[..4].copy_from_slice(&length);
        new
    }
}
