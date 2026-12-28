// SPDX-License-Identifier: AGPL-3.0-only

//! The tar file inside a backup: ordinary files only, each with the one
//! header that its name and its size give, so that every tar program reads
//! it and nothing in it can mean something else.

use super::BackupError;

/// Headers, and the padding of a content, come in blocks of this size.
pub const BLOCK_BYTES: usize = 512;

const NAME_BYTES: usize = 100;

/// The most that the 11 octal digits of a size can say: 8 GiB less one.
const MAX_SIZE: u64 = (1 << 33) - 1;

/// Whether `name` can be the name of an item: at most 100 bytes, parts
/// joined by `/`, each of `a-z`, `0-9`, `.`, `_` and `-` and starting with a
/// letter or a digit. So it is never a path that leads elsewhere.
pub fn name_ok(name: &str) -> bool {
    let alphanumeric = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let part_ok = |part: &str| {
        part.as_bytes().first().is_some_and(alphanumeric)
            && part
                .bytes()
                .all(|b| alphanumeric(&b) || matches!(b, b'.' | b'_' | b'-'))
    };
    name.len() <= NAME_BYTES && name.split('/').all(part_ok)
}

/// The header of an item.
///
/// # Panics
///
/// If `name` cannot be the name of an item, or `size` is 8 GiB or more.
pub fn header(name: &str, size: u64) -> [u8; BLOCK_BYTES] {
    assert!(name_ok(name) && size <= MAX_SIZE, "not an item of a backup");
    let mut block = [0u8; BLOCK_BYTES];
    let mut put = |at: usize, value: &[u8]| block[at..at + value.len()].copy_from_slice(value);
    put(0, name.as_bytes());
    put(100, b"0000600\0"); // permissions
    put(108, b"0000000\0"); // user
    put(116, b"0000000\0"); // group
    put(124, format!("{size:011o}\0").as_bytes());
    put(136, b"00000000000\0"); // time
    put(148, b"        "); // the checksum counts as spaces
    put(156, b"0"); // an ordinary file
    put(257, b"ustar\x0000");
    let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    block
}

/// How many zero bytes follow a content of `size` bytes.
pub fn padding(size: u64) -> usize {
    // The remainder is less than a block.
    (size.next_multiple_of(BLOCK_BYTES as u64) - size) as usize
}

/// The end of the file: two blocks of zeros.
pub const END: [u8; 2 * BLOCK_BYTES] = [0; 2 * BLOCK_BYTES];

/// Name and size of a header, if it is the one that they give.
fn parse(block: &[u8; BLOCK_BYTES]) -> Option<(String, u64)> {
    let name = block[..NAME_BYTES].split(|&b| b == 0).next()?;
    let name = std::str::from_utf8(name).ok().filter(|name| name_ok(name))?;
    let digits = std::str::from_utf8(&block[124..135]).ok()?;
    let size = u64::from_str_radix(digits, 8).ok().filter(|&size| size <= MAX_SIZE)?;
    (*block == header(name, size)).then(|| (name.to_owned(), size))
}

/// What a step of [`Reader`] came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing to tell.
    Passed,
    /// An item begins, and `size` bytes of content follow.
    Item {
        /// Its name.
        name: String,
        /// The size of its content.
        size: u64,
    },
    /// All the bytes of this step are content of the item.
    Content,
}

enum State {
    Header,
    Content(u64),
    Padding(usize),
    SecondEndBlock,
    End,
}

/// Reads a tar file step by step, without keeping any of it.
pub struct Reader {
    block: [u8; BLOCK_BYTES],
    filled: usize,
    state: State,
    /// The padding after the content that is being read.
    padding: usize,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    /// A reader at the beginning of a file.
    pub fn new() -> Self {
        Self {
            block: [0; BLOCK_BYTES],
            filled: 0,
            state: State::Header,
            padding: 0,
        }
    }

    /// Reads from the beginning of `bytes`, which must not be empty: how
    /// many of them it used, at least one, and what they were.
    pub fn step(&mut self, bytes: &[u8]) -> Result<(usize, Step), BackupError> {
        match self.state {
            State::Header => {
                let used = self.fill(bytes);
                if self.filled < BLOCK_BYTES {
                    return Ok((used, Step::Passed));
                }
                self.filled = 0;
                if self.block == [0; BLOCK_BYTES] {
                    self.state = State::SecondEndBlock;
                    return Ok((used, Step::Passed));
                }
                let (name, size) = parse(&self.block).ok_or(BackupError::Malformed)?;
                self.padding = padding(size);
                self.state = self.after_content(size);
                Ok((used, Step::Item { name, size }))
            }
            State::Content(left) => {
                let used = bytes.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                self.state = self.after_content(left - used as u64);
                Ok((used, Step::Content))
            }
            State::Padding(left) => {
                let used = bytes.len().min(left);
                if bytes[..used].iter().any(|&b| b != 0) {
                    return Err(BackupError::Malformed);
                }
                self.state = if used == left {
                    State::Header
                } else {
                    State::Padding(left - used)
                };
                Ok((used, Step::Passed))
            }
            State::SecondEndBlock => {
                let used = self.fill(bytes);
                if self.block[..self.filled].iter().any(|&b| b != 0) {
                    return Err(BackupError::Malformed);
                }
                if self.filled == BLOCK_BYTES {
                    self.state = State::End;
                }
                Ok((used, Step::Passed))
            }
            State::End => Err(BackupError::Malformed),
        }
    }

    /// Passes over what is left of the content, for whoever goes on with what
    /// follows it instead: how many bytes that is.
    pub fn pass(&mut self) -> u64 {
        let State::Content(left) = self.state else {
            return 0;
        };
        self.state = self.after_content(0);
        left
    }

    /// The file has no more bytes: whether this is where it ends.
    pub fn end(&self) -> Result<(), BackupError> {
        match self.state {
            State::End => Ok(()),
            _ => Err(BackupError::Malformed),
        }
    }

    fn after_content(&self, left: u64) -> State {
        match (left, self.padding) {
            (0, 0) => State::Header,
            (0, padding) => State::Padding(padding),
            _ => State::Content(left),
        }
    }

    fn fill(&mut self, bytes: &[u8]) -> usize {
        let used = bytes.len().min(BLOCK_BYTES - self.filled);
        self.block[self.filled..self.filled + used].copy_from_slice(&bytes[..used]);
        self.filled += used;
        used
    }
}
