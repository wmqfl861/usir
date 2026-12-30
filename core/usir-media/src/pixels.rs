// SPDX-License-Identifier: AGPL-3.0-only

//! The pixels of a picture: unpacks one, upright and no larger than wanted,
//! and packs it again.

use std::collections::VecDeque;
use std::io::{self, BufReader, Read, Seek};
use std::mem;
use std::num::NonZeroU64;

use jpeg_decoder::PixelFormat;
use jpeg_encoder::{ChromaSubsamplingMethod, SamplingFactor};
use png::{BitDepth, Transformations};

use crate::bare::{Bare, MAX_MEMORY, unreadable};
use crate::picture::{Kind, Most, Picture, Size};
use crate::profile;

/// How long the description of the colours is at most to go along. Those of
/// cameras and screens have some hundred bytes.
const MAX_PROFILE_BYTES: usize = 64 << 10;

/// A picture without the file around it, upright.
#[derive(Clone)]
pub struct Pixels {
    width: usize,
    height: usize,
    /// See [`Self::samples`].
    channels: usize,
    samples: Vec<u8>,
    /// What the numbers of the colours mean, when it is not the usual.
    profile: Option<Vec<u8>>,
    /// Whether it was drawn, not photographed: its edges are sharp.
    is_drawn: bool,
}

/// A picture in a new file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    /// The file.
    pub bytes: Vec<u8>,
    /// What it is.
    pub picture: Picture,
}

impl Pixels {
    /// Unpacks `file`, no larger than `most`. Of one that moves this is the
    /// first frame. Fails with [`InvalidData`](io::ErrorKind::InvalidData) or
    /// another error when it is damaged, or takes too much memory.
    pub fn of<F: Read + Seek>(file: &mut Bare<F>, most: Most) -> io::Result<Self> {
        if !file.can_be_unpacked() {
            return Err(unreadable("a picture that is too large to be unpacked"));
        }
        file.rewind()?;
        let orientation = file.orientation();
        let (mut pixels, scaler) = match file.picture().kind {
            Kind::Jpeg => jpeg(BufReader::new(file), most),
            Kind::Png => png(BufReader::new(file), most),
            Kind::Gif => gif(BufReader::new(file), most),
            Kind::WebP => webp(BufReader::new(file), most),
        }?;
        (pixels.samples, pixels.channels) = scaler.finish()?;
        let space = if pixels.channels < 3 { b"GRAY" } else { b"RGB " };
        let profile = pixels.profile.and_then(|profile| profile::bare(&profile, space));
        pixels.profile = profile.filter(|profile| profile.len() <= MAX_PROFILE_BYTES);
        let size = (pixels.width, pixels.height);
        (pixels.samples, (pixels.width, pixels.height)) = orientation.turn(pixels.samples, size, pixels.channels);
        Ok(pixels)
    }

    /// The same picture, no larger than `most`.
    pub fn smaller(&self, most: Most) -> Self {
        let size = most.fit((self.width as u32, self.height as u32));
        let mut scaler = Scaler::new((self.width, self.height), size, self.channels);
        for line in self.samples.chunks_exact(self.width * self.channels) {
            scaler.line(line);
        }
        let (samples, channels) = scaler.done();
        Self {
            width: size.0 as usize,
            height: size.1 as usize,
            channels,
            samples,
            profile: self.profile.clone(),
            is_drawn: self.is_drawn,
        }
    }

    /// How wide and how high it is.
    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    /// The bytes of all pixels, line by line, and how many a pixel has: one
    /// for grey or three for red, green and blue, and one more for how opaque
    /// it is, when not all of them are.
    pub fn samples(&self) -> (&[u8], usize) {
        (&self.samples, self.channels)
    }

    /// Whether something of it is clear.
    pub fn is_clear(&self) -> bool {
        self.channels.is_multiple_of(2)
    }

    /// Packs it: as a PNG file when something of it is clear, which a JPEG
    /// file cannot say, and as a JPEG file of this `quality` out of a hundred
    /// otherwise.
    pub fn pack(&self, quality: u8) -> io::Result<Packed> {
        let (bytes, kind) = match self.is_clear() {
            true => (self.png()?, Kind::Png),
            false => (self.jpeg(quality)?, Kind::Jpeg),
        };
        let (width, height) = self.size();
        let picture = Picture::with(kind, Size(width, height)).ok_or(unreadable("a picture without pixels"))?;
        Ok(Packed { bytes, picture })
    }

    fn jpeg(&self, quality: u8) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, quality);
        // Eyes see colours less sharply than brightness, but letters in colour
        // fray when their colours are kept at half of the size.
        encoder.set_sampling_factor(match self.is_drawn {
            true => SamplingFactor::F_1_1,
            false => SamplingFactor::F_2_2,
        });
        encoder.set_chroma_subsampling_method(ChromaSubsamplingMethod::Average);
        encoder.set_optimized_huffman_tables(true);
        if let Some(profile) = &self.profile {
            encoder.add_icc_profile(profile).map_err(io::Error::other)?;
        }
        let color = match self.channels {
            1 => jpeg_encoder::ColorType::Luma,
            _ => jpeg_encoder::ColorType::Rgb,
        };
        let side = |side| u16::try_from(side).map_err(io::Error::other);
        let (width, height) = (side(self.width)?, side(self.height)?);
        encoder
            .encode(&self.samples, width, height, color)
            .map_err(io::Error::other)?;
        Ok(bytes)
    }

    fn png(&self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let (width, height) = self.size();
        let mut info = png::Info::with_size(width, height);
        info.color_type = match self.channels {
            2 => png::ColorType::GrayscaleAlpha,
            _ => png::ColorType::Rgba,
        };
        info.bit_depth = BitDepth::Eight;
        info.icc_profile = self.profile.as_deref().map(Into::into);
        let encoder = png::Encoder::with_info(&mut bytes, info)?;
        encoder.write_header()?.write_image_data(&self.samples)?;
        Ok(bytes)
    }
}

/// What a decoder says about a picture, and its lines at their new size.
type Unpacked = io::Result<(Pixels, Scaler)>;

/// A picture of `new` pixels with nothing in it yet, whose lines come from one
/// of `old` pixels.
fn empty(old: (u32, u32), new: (u32, u32), channels: usize) -> (Pixels, Scaler) {
    let pixels = Pixels {
        width: new.0 as usize,
        height: new.1 as usize,
        channels,
        samples: Vec::new(),
        profile: None,
        is_drawn: false,
    };
    (pixels, Scaler::new((old.0 as usize, old.1 as usize), new, channels))
}

fn jpeg(file: impl Read, most: Most) -> Unpacked {
    let mut decoder = jpeg_decoder::Decoder::new(file);
    decoder.set_max_decoding_buffer_size(MAX_MEMORY as usize);
    decoder.read_info().map_err(io::Error::other)?;
    let info = decoder.info().ok_or(unreadable("a JPEG file without a header"))?;
    // It can leave out what is too fine to be seen at the new size.
    let new = most.fit((info.width.into(), info.height.into()));
    let old = decoder.scale(new.0 as u16, new.1 as u16).map_err(io::Error::other)?;
    let samples = decoder.decode().map_err(io::Error::other)?;
    let (channels, samples) = match info.pixel_format {
        PixelFormat::L8 => (1, samples),
        PixelFormat::RGB24 => (3, samples),
        PixelFormat::CMYK32 => (3, without_inks(&samples)),
        PixelFormat::L16 => return Err(unreadable("a JPEG file with too many shades")),
    };
    let (mut pixels, mut scaler) = empty((old.0.into(), old.1.into()), new, channels);
    for line in samples.chunks_exact(usize::from(old.0) * channels) {
        scaler.line(line);
    }
    pixels.profile = decoder.icc_profile();
    Ok((pixels, scaler))
}

/// The colours of what is printed with these four inks.
fn without_inks(samples: &[u8]) -> Vec<u8> {
    let pixels = samples.as_chunks::<4>().0.iter();
    pixels
        .flat_map(|[inks @ .., black]| inks.map(|ink| (u16::from(255 - ink) * u16::from(255 - black) / 255) as u8))
        .collect()
}

fn png(file: impl io::BufRead + Seek, most: Most) -> Unpacked {
    let mut decoder = png::Decoder::new(file);
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let (color, depth) = reader.output_color_type();
    let channels = match (color, depth) {
        (png::ColorType::Grayscale, BitDepth::Eight) => 1,
        (png::ColorType::GrayscaleAlpha, BitDepth::Eight) => 2,
        (png::ColorType::Rgb, BitDepth::Eight) => 3,
        (png::ColorType::Rgba, BitDepth::Eight) => 4,
        _ => return Err(unreadable("a PNG file with colours that nobody knows")),
    };
    let info = reader.info();
    let is_interlaced = info.interlaced;
    let profile = info.icc_profile.as_ref().map(|profile| profile.to_vec());
    let (mut pixels, mut scaler) = empty((info.width, info.height), most.fit((info.width, info.height)), channels);
    if is_interlaced {
        let size = reader.output_buffer_size().ok_or(io::ErrorKind::OutOfMemory)?;
        let mut samples = vec![0; size];
        let line = reader.next_frame(&mut samples)?.line_size;
        for line in samples.chunks_exact(line) {
            scaler.line(line);
        }
    } else {
        while let Some(line) = reader.next_row()? {
            scaler.line(line.data());
        }
    }
    pixels.profile = profile;
    pixels.is_drawn = true;
    Ok((pixels, scaler))
}

fn gif(file: impl Read, most: Most) -> Unpacked {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    options.set_memory_limit(gif::MemoryLimit::Bytes(
        NonZeroU64::new(MAX_MEMORY).unwrap_or(NonZeroU64::MIN),
    ));
    let mut decoder = options.read_info(file).map_err(io::Error::other)?;
    let (width, height) = (decoder.width(), decoder.height());
    if width == 0 || height == 0 {
        return Err(unreadable("a GIF file with nothing but its frames"));
    }
    let (mut pixels, mut scaler) = empty(
        (width.into(), height.into()),
        most.fit((width.into(), height.into())),
        4,
    );
    let frame = decoder.read_next_frame().map_err(io::Error::other)?;
    let frame = frame.ok_or(unreadable("a GIF file without a picture"))?;
    // It can be smaller than the picture, or reach beyond it.
    let left = 4 * usize::from(frame.left.min(width));
    let mut lines = frame.buffer.chunks_exact(4 * usize::from(frame.width.max(1)));
    let mut line = vec![0; 4 * usize::from(width)];
    for number in 0..height {
        line.fill(0);
        if number >= frame.top
            && let Some(part) = lines.next()
        {
            for (new, old) in line[left..].iter_mut().zip(part) {
                *new = *old;
            }
        }
        scaler.line(&line);
    }
    pixels.is_drawn = true;
    Ok((pixels, scaler))
}

fn webp(file: impl io::BufRead + Seek, most: Most) -> Unpacked {
    let mut decoder = image_webp::WebPDecoder::new(file).map_err(io::Error::other)?;
    decoder.set_memory_limit(MAX_MEMORY as usize);
    let size = decoder.dimensions();
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let mut samples = vec![0; size.0 as usize * size.1 as usize * channels];
    decoder.read_image(&mut samples).map_err(io::Error::other)?;
    let (mut pixels, mut scaler) = empty(size, most.fit(size), channels);
    for line in samples.chunks_exact(size.0 as usize * channels) {
        scaler.line(line);
    }
    pixels.profile = decoder.icc_profile().map_err(io::Error::other)?;
    pixels.is_drawn = !decoder.is_lossy();
    Ok((pixels, scaler))
}

/// Makes a picture smaller while its lines come, and keeps only those that the
/// next line is made of.
struct Scaler {
    channels: usize,
    /// What the new pixels are made of, across and down.
    across: Vec<Share>,
    down: Vec<Share>,
    /// Lines that are as wide as the new ones, and the number of the first.
    lines: VecDeque<Vec<i32>>,
    first: usize,
    samples: Vec<u8>,
    is_opaque: bool,
}

/// Which old pixels a new one is made of, and how much each of them counts.
struct Share {
    first: usize,
    /// Of [`Share::WHOLE`] together. Some are below zero.
    weights: Vec<i32>,
}

impl Share {
    const BITS: u32 = 14;
    const WHOLE: i32 = 1 << Self::BITS;

    /// What `new` pixels in a row are made of that were `old` ones, which are
    /// at least as many.
    fn all(old: usize, new: usize) -> Vec<Self> {
        let ratio = old as f64 / new as f64;
        // How far it is to the last pixel that counts.
        let reach = 2.0 * ratio;
        let share = |number: usize| {
            let center = (number as f64 + 0.5) * ratio;
            let first = (center - reach).max(0.0) as usize;
            let behind = ((center + reach).ceil() as usize).clamp(first + 1, old);
            let weights = (first..behind).map(|old| curve((old as f64 + 0.5 - center) / ratio));
            let weights = weights.collect::<Vec<_>>();
            let sum = weights.iter().sum::<f64>();
            let whole = f64::from(Self::WHOLE);
            let mut weights = weights
                .iter()
                .map(|weight| (weight / sum * whole).round() as i32)
                .collect::<Vec<_>>();
            // What the rounding left goes to the one in the middle.
            let middle = (center as usize).clamp(first, behind - 1) - first;
            weights[middle] += Self::WHOLE - weights.iter().sum::<i32>();
            // A picture that keeps its size is made of nothing but these.
            let nothing = weights.iter().take_while(|weight| **weight == 0).count();
            let last = weights.iter().rposition(|weight| *weight != 0).unwrap_or(middle);
            Self {
                first: first + nothing,
                weights: weights[nothing..=last].to_vec(),
            }
        };
        (0..new).map(share).collect()
    }

    /// The first old pixel that it does not need.
    fn behind(&self) -> usize {
        self.first + self.weights.len()
    }

    /// One value out of a sum of as many as these count.
    fn one(sum: i32) -> i32 {
        sum >> Self::BITS
    }
}

/// How much a pixel counts at this distance: the cubic curve of Catmull and
/// Rom, which keeps edges sharp. It only adds and multiplies, so every phone
/// gets the same numbers.
fn curve(distance: f64) -> f64 {
    let x = distance.abs();
    match x {
        ..1.0 => (1.5 * x - 2.5) * x * x + 1.0,
        ..2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
        _ => 0.0,
    }
}

impl Scaler {
    fn new(old: (usize, usize), new: (u32, u32), channels: usize) -> Self {
        Self {
            channels,
            across: Share::all(old.0, new.0 as usize),
            down: Share::all(old.1, new.1 as usize),
            lines: VecDeque::new(),
            first: 0,
            samples: Vec::with_capacity(new.0 as usize * new.1 as usize * channels),
            is_opaque: true,
        }
    }

    /// Takes the next line.
    fn line(&mut self, line: &[u8]) {
        let channels = self.channels;
        self.lines.push_back(match channels {
            1 => across::<1>(&self.across, line),
            2 => across::<2>(&self.across, line),
            3 => across::<3>(&self.across, line),
            _ => across::<4>(&self.across, line),
        });
        let width = self.across.len() * channels;
        // Each new line whose last one has come.
        while let Some(share) = self.down.get(self.samples.len() / width)
            && share.behind() <= self.first + self.lines.len()
        {
            for _ in self.first..share.first {
                self.lines.pop_front();
                self.first += 1;
            }
            let mut sums = vec![0; width];
            for (weight, line) in share.weights.iter().zip(&self.lines) {
                add(&mut sums, *weight, line);
            }
            let values = sums.into_iter().map(Share::one).collect::<Vec<_>>();
            if !channels.is_multiple_of(2) {
                self.samples.extend(values.into_iter().map(|value| shade(value, 255)));
                continue;
            }
            for pixel in values.chunks_exact(channels) {
                let (opacity, colors) = pixel.split_last().expect("a pixel has channels");
                self.samples
                    .extend(colors.iter().map(|value| shade(255 * value, *opacity)));
                let opacity = shade(*opacity, 255);
                self.is_opaque &= opacity == 255;
                self.samples.push(opacity);
            }
        }
    }

    /// The pixels, and how many channels they have: the one for what is clear
    /// is left out when nothing is.
    fn done(self) -> (Vec<u8>, usize) {
        if !self.channels.is_multiple_of(2) || !self.is_opaque {
            return (self.samples, self.channels);
        }
        let colors = self.channels - 1;
        let pixels = self.samples.chunks_exact(self.channels);
        (pixels.flat_map(|pixel| &pixel[..colors]).copied().collect(), colors)
    }

    /// As [`Self::done`], unless lines are missing.
    fn finish(self) -> io::Result<(Vec<u8>, usize)> {
        match self.samples.len() == self.across.len() * self.down.len() * self.channels {
            true => Ok(self.done()),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

/// Makes a line as wide as the new ones are. The numbers in it get 255 times
/// as large: that leaves room for what lies between two of them, and a colour
/// that is half clear counts only half.
fn across<const CHANNELS: usize>(shares: &[Share], line: &[u8]) -> Vec<i32> {
    let pixels = line.as_chunks::<CHANNELS>().0.iter().map(|pixel| {
        let mut values = pixel.map(i32::from);
        let counts = match CHANNELS.is_multiple_of(2) {
            true => mem::replace(&mut values[CHANNELS - 1], 255),
            false => 255,
        };
        values.map(|value| counts * value)
    });
    let pixels = pixels.collect::<Vec<_>>();
    let new = shares.iter().flat_map(|share| {
        let mut sums = [0; CHANNELS];
        for (weight, pixel) in share.weights.iter().zip(&pixels[share.first..]) {
            add(&mut sums, *weight, pixel);
        }
        sums.map(Share::one)
    });
    new.collect()
}

fn add(sums: &mut [i32], weight: i32, values: &[i32]) {
    for (sum, value) in sums.iter_mut().zip(values) {
        *sum += weight * value;
    }
}

/// `value` out of `whole`, as a byte; nothing of nothing.
fn shade(value: i32, whole: i32) -> u8 {
    match whole {
        ..=0 => 0,
        _ => ((value + whole / 2) / whole).clamp(0, 255) as u8,
    }
}
