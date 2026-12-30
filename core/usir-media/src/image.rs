// SPDX-License-Identifier: AGPL-3.0-only

//! An image that the user sends: what goes out of the picture that they chose.

use std::io::{self, Cursor, Read, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};

use usir_types::content::{MAX_SHOWN_BYTES, MAX_SMALL_BYTES};

use crate::bare::Bare;
use crate::picture::{Most, Picture, SMALL};
use crate::pixels::{Packed, Pixels};

/// How large an image is when the user did not ask for the original: a photo
/// has 1600 by 1200 pixels, and a screenshot stays as wide as a phone is.
const SENT: Most = Most {
    long: 1600,
    short: 1080,
    side: 16_000,
};

/// How much of it is kept, out of a hundred.
const QUALITY: u8 = 80;

/// How much of a small version is kept.
const SMALL_QUALITY: u8 = 75;

/// An image as it goes out. Nothing in it tells where and when it was taken.
pub struct Image<F> {
    /// The file, which reads from its beginning.
    pub file: ImageFile<F>,
    /// What it is, and how large when it stands upright.
    pub picture: Picture,
    /// Its small version, unless the image itself is one.
    pub small: Option<Packed>,
}

/// The file of an [`Image`].
pub enum ImageFile<F> {
    /// The one that the user chose, with its pixels as they were.
    Original(Bare<F>),
    /// A smaller one.
    Smaller(Cursor<Vec<u8>>),
}

impl<F: Read + Seek> Image<F> {
    /// What goes out of the picture in `file`: with `original` its pixels as
    /// they are, and otherwise a smaller one, unless that has hardly fewer
    /// bytes. A phone needs some tenths of a second to unpack a photo and to
    /// pack it again, so this belongs on a thread of its own.
    ///
    /// # Errors
    ///
    /// `InvalidData` or `UnexpectedEof` when that is no picture that this can
    /// read, and what reading the file fails with.
    pub fn of(file: F, original: bool) -> io::Result<Self> {
        let mut bare = Bare::of(file)?;
        // A film would stand still, and other colours would come out.
        let stays = original || bare.moves() || bare.has_own_colors();
        let pixels = if stays { None } else { unpacked(&mut bare, SENT) };
        if let Some(pixels) = &pixels {
            let Packed { bytes, picture } = pixels.pack(QUALITY)?;
            if bytes.len() as u64 <= bare.size() / 10 * 9 {
                let small = match stands_in_a_list(picture, bytes.len() as u64) {
                    true => None,
                    false => small_version(&pixels.smaller(SMALL))?,
                };
                let file = ImageFile::Smaller(Cursor::new(bytes));
                return Ok(Self { file, picture, small });
            }
        }

        let picture = bare.picture();
        let (width, height) = bare.orientation().upright((picture.width, picture.height));
        let picture = Picture {
            width,
            height,
            ..picture
        };
        let mut small = None;
        if is_shown(picture, bare.size()) && !stands_in_a_list(picture, bare.size()) {
            // What cannot be unpacked here goes without one: somebody else
            // may have more memory, or make more of a damaged file.
            let pixels = match pixels {
                Some(pixels) => Some(pixels.smaller(SMALL)),
                None => unpacked(&mut bare, SMALL),
            };
            if let Some(pixels) = pixels {
                small = small_version(&pixels)?;
            }
        }
        bare.rewind()?;
        Ok(Self {
            file: ImageFile::Original(bare),
            picture,
            small,
        })
    }

    /// Whether the app shows it. One that is too large for the memory of a
    /// phone goes as any other file.
    pub fn is_shown(&self) -> bool {
        is_shown(self.picture, self.file.size())
    }
}

/// The small version of the image in `file`, of `size` bytes, that somebody has
/// sent without one. `None` when the image can stand in a list itself, and when
/// it cannot be unpacked. This belongs on a thread of its own, as
/// [`Image::of`].
///
/// # Errors
///
/// As [`Image::of`].
pub(crate) fn small_version_of<F: Read + Seek>(file: F, size: u64) -> io::Result<Option<Packed>> {
    let mut bare = Bare::of(file)?;
    let picture = bare.picture();
    if stands_in_a_list(picture, size) || !picture.is_bearable() {
        return Ok(None);
    }
    let pixels = unpacked(&mut bare, SMALL);
    pixels.map_or(Ok(None), |pixels| small_version(&pixels))
}

/// See [`Image::is_shown`].
fn is_shown(picture: Picture, size: u64) -> bool {
    picture.is_bearable() && size <= MAX_SHOWN_BYTES
}

/// Whether an image of so many bytes needs no small version.
fn stands_in_a_list(picture: Picture, size: u64) -> bool {
    picture.is_small() && size <= MAX_SMALL_BYTES
}

fn small_version(pixels: &Pixels) -> io::Result<Option<Packed>> {
    let small = pixels.pack(SMALL_QUALITY)?;
    Ok(Some(small).filter(|small| stands_in_a_list(small.picture, small.bytes.len() as u64)))
}

impl<F: Read + Seek> ImageFile<F> {
    /// How many bytes it has.
    pub fn size(&self) -> u64 {
        match self {
            Self::Original(bare) => bare.size(),
            Self::Smaller(bytes) => bytes.get_ref().len() as u64,
        }
    }
}

impl<F: Read + Seek> Read for ImageFile<F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Original(bare) => bare.read(buffer),
            Self::Smaller(bytes) => bytes.read(buffer),
        }
    }
}

/// The pixels of `file`; `None` when they cannot be unpacked.
pub(crate) fn unpacked<F: Read + Seek>(file: &mut Bare<F>, most: Most) -> Option<Pixels> {
    // The programs that unpack pictures are other people's, and a file can
    // have anything in it: a mistake of theirs must not end the app.
    catch_unwind(AssertUnwindSafe(|| Pixels::of(file, most).ok())).ok()?
}
