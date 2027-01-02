// SPDX-License-Identifier: AGPL-3.0-only

//! Reads the pages of an archive's file without SQLite.
//!
//! SQLCipher gives a connection up at the first damaged page, and SQLite comes
//! to a page only through others. Here each page stands for itself: it is what
//! was written there, or it is lost. Both formats are written down and stay as
//! they are: <https://www.zetetic.net/sqlcipher/design/> for the pages, with
//! the settings of `connection.rs`, and
//! <https://www.sqlite.org/fileformat2.html#the_write_ahead_log> for the log.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

use aes::Aes256;
use cbc::cipher::array::Array;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha512;
use zeroize::Zeroizing;

use crate::connection::{ArchiveKey, PLAIN_HEADER_BYTES, is_bad_storage};

/// How large a page is in SQLCipher 4.
pub(super) const PAGE: usize = 4096;

/// What SQLCipher keeps at the end of a page for itself: where the encryption
/// starts, and what proves the page.
const START: usize = 16;
const PROOF: usize = 64;

/// What is left of a page for SQLite.
pub(super) const USABLE: usize = PAGE - START - PROOF;

/// The beginning of the log, and what it has before each page.
const LOG_HEADER: usize = 32;
const FRAME_HEADER: usize = 24;

/// The file of an archive with its log, as SQLite would read them.
pub(super) struct Pages {
    file: File,
    log: Option<File>,
    /// Where the log has a later version of a page than the file.
    later: HashMap<u32, u64>,
    count: u32,
    cipher: Cipher,
}

impl Pages {
    /// Opens the file at `path`, whose log is at `log`, if there is one.
    pub(super) fn open(path: &Path, log: &Path, key: &ArchiveKey) -> io::Result<Self> {
        let file = File::open(path)?;
        let log = match File::open(log) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            log => Some(log?),
        };
        let Log { later, count } = log.as_ref().map(read_log).transpose()?.unwrap_or_default();
        let count = match count {
            Some(count) => count,
            None => u32::try_from(file.metadata()?.len().div_ceil(PAGE as u64)).unwrap_or(u32::MAX),
        };
        Ok(Self {
            file,
            log,
            later,
            count,
            cipher: Cipher::new(key),
        })
    }

    /// How many there are. The first one has the number 1.
    pub(super) fn count(&self) -> u32 {
        self.count
    }

    /// How large the archive is.
    pub(super) fn bytes(&self) -> u64 {
        u64::from(self.count) * PAGE as u64
    }

    /// How many more there were. `None` when nobody knows: only the first page
    /// says so to a file that has lost its end. The number there is not proven,
    /// but it counts only together with another one that is.
    pub(super) fn missing(&self) -> io::Result<Option<u64>> {
        let first = self.read(1)?;
        let first = first.filter(|page| page[24..28] == page[92..96]);
        Ok(first.map(|page| word(&page, 28).saturating_sub(self.count).into()))
    }

    /// The page `number`, decrypted. `None` when it is lost.
    pub(super) fn read(&self, number: u32) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let mut page = Zeroizing::new(vec![0; PAGE]);
        let is_there = match (self.later.get(&number), &self.log) {
            (Some(&at), Some(log)) => read_at(log, at, &mut page)?,
            _ => read_at(&self.file, u64::from(number.saturating_sub(1)) * PAGE as u64, &mut page)?,
        };
        Ok((is_there && self.cipher.open(number, &mut page)).then_some(page))
    }
}

/// Fills `bytes` from what stands at `at`. `false` when it is not there, or
/// the storage does not give it back any more.
fn read_at(file: &File, at: u64, bytes: &mut [u8]) -> io::Result<bool> {
    match file.read_exact_at(bytes, at) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof || is_bad_storage(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

// -- the log ----------------------------------------------------------------------

/// What the log says.
#[derive(Default)]
struct Log {
    /// Where the latest version of a page stands in it.
    later: HashMap<u32, u64>,
    /// How many pages the archive has since its last commit.
    count: Option<u32>,
}

/// Reads the commits in the log up to its end or to the first thing in it
/// that is wrong, as SQLite does. What comes after that is lost.
fn read_log(file: &File) -> io::Result<Log> {
    let mut log = Log::default();
    let mut header = [0; LOG_HEADER];
    if !read_at(file, 0, &mut header)? {
        return Ok(log);
    }
    let is_big_endian = match word(&header, 0) {
        0x377f_0682 => false,
        0x377f_0683 => true,
        _ => return Ok(log),
    };
    let mut sums = add([0, 0], &header[..24], is_big_endian);
    let is_ours = word(&header, 4) == 3_007_000 && word(&header, 8) == PAGE as u32;
    if !is_ours || sums != [word(&header, 24), word(&header, 28)] {
        return Ok(log);
    }
    let mut begun = Vec::new();
    let mut frame = vec![0; FRAME_HEADER + PAGE];
    let mut at = LOG_HEADER as u64;
    while read_at(file, at, &mut frame)? {
        let (number, count) = (word(&frame, 0), word(&frame, 4));
        sums = add(sums, &frame[..8], is_big_endian);
        sums = add(sums, &frame[FRAME_HEADER..], is_big_endian);
        let is_right = frame[8..16] == header[16..24] && sums == [word(&frame, 16), word(&frame, 20)];
        if !is_right || number == 0 {
            break;
        }
        begun.push((number, at + FRAME_HEADER as u64));
        // Only the last page of a commit says how many there are.
        if count > 0 {
            log.later.extend(begun.drain(..));
            log.count = Some(count);
        }
        at += frame.len() as u64;
    }
    Ok(log)
}

pub(super) fn word(bytes: &[u8], at: usize) -> u32 {
    let mut word = [0; 4];
    word.copy_from_slice(&bytes[at..at + 4]);
    u32::from_be_bytes(word)
}

/// The sums of the log over `bytes`, after `sums`.
fn add(mut sums: [u32; 2], bytes: &[u8], is_big_endian: bool) -> [u32; 2] {
    let read = if is_big_endian {
        u32::from_be_bytes
    } else {
        u32::from_le_bytes
    };
    for pair in bytes.as_chunks::<4>().0.as_chunks::<2>().0 {
        sums[0] = sums[0].wrapping_add(read(pair[0])).wrapping_add(sums[1]);
        sums[1] = sums[1].wrapping_add(read(pair[1])).wrapping_add(sums[0]);
    }
    sums
}

// -- the encryption ---------------------------------------------------------------

/// How SQLCipher 4 encrypts pages: AES-256 in CBC mode, and proves them:
/// HMAC-SHA-512 over what it encrypted and the number of the page.
struct Cipher {
    key: Zeroizing<[u8; 32]>,
    proves: Hmac<Sha512>,
}

impl Cipher {
    fn new(key: &ArchiveKey) -> Self {
        let (secret, salt) = key.parts();
        // PBKDF2 with two rounds, and another salt than for a passphrase.
        let hmac = |key: &[u8]| Hmac::<Sha512>::new_from_slice(key).expect("HMAC takes a key of any length");
        let mut first = hmac(&secret[..]);
        first.update(&salt.map(|byte| byte ^ 0x3a));
        first.update(&1_u32.to_be_bytes());
        let first = Zeroizing::new(<[u8; 64]>::from(first.finalize().into_bytes()));
        let mut second = hmac(&secret[..]);
        second.update(&first[..]);
        let second = Zeroizing::new(<[u8; 64]>::from(second.finalize().into_bytes()));
        let mut proof_key = Zeroizing::new([0; 32]);
        for (byte, (one, other)) in proof_key.iter_mut().zip(first.iter().zip(second.iter())) {
            *byte = one ^ other;
        }
        Self {
            key: secret,
            proves: hmac(&proof_key[..]),
        }
    }

    /// Decrypts the page `number` in its place. `false` when it is not what
    /// was written there.
    fn open(&self, number: u32, page: &mut [u8]) -> bool {
        let plain = if number == 1 { PLAIN_HEADER_BYTES } else { 0 };
        let (sealed, proof) = page.split_at_mut(PAGE - PROOF);
        let mut proves = self.proves.clone();
        proves.update(&sealed[plain..]);
        proves.update(&number.to_le_bytes());
        if proves.verify_slice(proof).is_err() {
            return false;
        }
        let (content, start) = sealed.split_at_mut(USABLE);
        let start: [u8; START] = (&*start).try_into().expect("so long it is");
        let mut decrypts = cbc::Decryptor::<Aes256>::new(&(*self.key).into(), &start.into());
        let (blocks, rest) = Array::slice_as_chunks_mut(&mut content[plain..]);
        debug_assert!(rest.is_empty());
        decrypts.decrypt_blocks(blocks);
        true
    }
}
