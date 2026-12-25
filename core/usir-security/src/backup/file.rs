// SPDX-License-Identifier: AGPL-3.0-only

//! The file around a backup: 71 bytes of header, then the body in encrypted
//! chunks.

use std::{fmt, io};

use chacha20poly1305::aead::AeadInOut as _;
use chacha20poly1305::{ChaCha20Poly1305, KeyInit as _, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use usir_types::{ErrorKind, Rng, UsirError};
use zeroize::Zeroizing;

use super::{BackupError, codes};
use crate::password::{KdfParams, OutOfMemory, Password, SALT_BYTES, Weakness};

/// Every version of the format starts so.
const PREFIX: &[u8] = b"usir-backup-v";

/// This version.
const MAGIC: &[u8; 15] = b"usir-backup-v1\n";

/// Bytes of a header.
pub const HEADER_BYTES: usize = 71;

/// The header without the check value, which the check value covers.
const START_BYTES: usize = 39;

const CHECK_BYTES: usize = HEADER_BYTES - START_BYTES;

/// Bytes of plaintext in every chunk but the last, which has 1 to as many.
pub const CHUNK_BYTES: usize = 65_536;

const TAG_BYTES: usize = 16;
const SEALED_BYTES: usize = CHUNK_BYTES + TAG_BYTES;

/// How many bytes of a file so many bytes of its content take.
pub fn sealed_len(bytes: u64) -> u64 {
    bytes.saturating_add(bytes.div_ceil(CHUNK_BYTES as u64) * TAG_BYTES as u64)
}

const BODY_LABEL: &[u8] = b"usir-backup-v1:body";
const CHECK_LABEL: &[u8] = b"usir-backup-v1:check";

/// The header of a backup file. It tells nothing about the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    start: [u8; START_BYTES],
    check: [u8; CHECK_BYTES],
    params: KdfParams,
}

impl Header {
    /// Reads the header. `file` is the file from its beginning: at least
    /// [`HEADER_BYTES`] of it, or all of a shorter one.
    pub fn parse(file: &[u8]) -> Result<Self, BackupError> {
        if !file.starts_with(PREFIX) {
            return Err(BackupError::NotABackup);
        }
        if !file.starts_with(MAGIC) {
            return Err(BackupError::NewerFormat);
        }
        let header = file.get(..HEADER_BYTES).ok_or(BackupError::Damaged)?;
        let (start, check) = header.split_at(START_BYTES);
        let number = |at: usize| u32::from_be_bytes(array(&start[at..at + 4]));
        Ok(Self {
            start: array(start),
            check: array(check),
            params: KdfParams::new(number(15), number(19)).ok_or(BackupError::BadParams)?,
        })
    }

    /// What Argon2id takes for this file.
    pub fn params(&self) -> KdfParams {
        self.params
    }

    /// Checks the password. The reader it gives takes the rest of the file.
    /// Argon2id takes about a second, so this is not for an async thread.
    pub fn unlock(&self, password: &Password) -> Result<FileReader, BackupError> {
        let keys = Keys::derive(password, &self.start, self.params)?;
        if !same(keys.check.as_ref(), &self.check) {
            return Err(BackupError::WrongPassword);
        }
        Ok(FileReader::new(keys.cipher))
    }
}

fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes.try_into().expect("the length asked for")
}

/// Compares in a time that does not depend on where the bytes differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |differ, (x, y)| differ | (x ^ y)) == 0
}

struct Keys {
    cipher: ChaCha20Poly1305,
    check: Zeroizing<[u8; CHECK_BYTES]>,
}

impl Keys {
    fn derive(password: &Password, start: &[u8; START_BYTES], params: KdfParams) -> Result<Self, OutOfMemory> {
        let salt: [u8; SALT_BYTES] = array(&start[START_BYTES - SALT_BYTES..]);
        let stretched = password.stretch(&salt, params)?;
        let hkdf = Hkdf::<Sha256>::new(None, stretched.as_ref());
        let expand = |info: &[&[u8]]| {
            let mut out = Zeroizing::new([0u8; 32]);
            hkdf.expand_multi_info(info, out.as_mut())
                .expect("32 bytes is a valid HKDF-SHA256 length");
            out
        };
        let body = expand(&[BODY_LABEL]);
        Ok(Self {
            cipher: ChaCha20Poly1305::new_from_slice(body.as_ref()).expect("a key of 32 bytes"),
            check: expand(&[CHECK_LABEL, start]),
        })
    }
}

/// The nonce of a chunk: its number in 11 bytes, then 1 for the last chunk.
fn nonce(index: u64, last: bool) -> Nonce {
    let mut nonce = [0u8; 12];
    nonce[3..11].copy_from_slice(&index.to_be_bytes());
    nonce[11] = last.into();
    nonce.into()
}

/// Opens the chunk with this number. `None` when it is not what was written
/// there; no chunk is empty.
fn open(cipher: &ChaCha20Poly1305, index: u64, last: bool, sealed: Vec<u8>) -> Option<Zeroizing<Vec<u8>>> {
    let mut chunk = Zeroizing::new(sealed);
    let opened = cipher.decrypt_in_place(&nonce(index, last), b"", &mut *chunk);
    (opened.is_ok() && !chunk.is_empty()).then_some(chunk)
}

/// Opens the chunks of a file, in order. Give it the file from byte
/// [`HEADER_BYTES`] on with [`FileReader::push`], in pieces of any size, and
/// take what can be opened with [`FileReader::next_chunk`].
pub struct FileReader {
    cipher: ChaCha20Poly1305,
    /// What was pushed; everything before `at` has been opened.
    sealed: Vec<u8>,
    at: usize,
    index: u64,
    ended: bool,
    /// Once there is nothing more to open: whether the file was whole.
    last: Option<Result<(), BackupError>>,
}

impl FileReader {
    fn new(cipher: ChaCha20Poly1305) -> Self {
        Self {
            cipher,
            sealed: Vec::new(),
            at: 0,
            index: 0,
            ended: false,
            last: None,
        }
    }

    /// Another reader of the same file, from the start of its chunks. Who
    /// reads a file more than once needs its password only the first time.
    #[must_use]
    pub fn again(&self) -> Self {
        Self::new(self.cipher.clone())
    }

    /// The body of the same file, for whoever wants only some of it. `file` is
    /// all of the file and has `len` bytes.
    pub fn body<F: ReadAt>(&self, file: F, len: u64) -> Body<F> {
        Body {
            file,
            cipher: self.cipher.clone(),
            sealed: len.saturating_sub(HEADER_BYTES as u64),
        }
    }

    /// More of the file.
    pub fn push(&mut self, bytes: &[u8]) {
        debug_assert!(!self.ended, "nothing comes after the end of the file");
        self.sealed.drain(..self.at);
        self.at = 0;
        self.sealed.extend_from_slice(bytes);
    }

    /// The file has no more bytes. Only now can the last chunk be told.
    pub fn end(&mut self) {
        self.ended = true;
    }

    /// Whether the last chunk has been opened. It says that the file is
    /// whole.
    pub fn is_complete(&self) -> bool {
        self.last == Some(Ok(()))
    }

    /// The plaintext of the next chunk, never empty. `None` when more of the
    /// file is needed, or after the last chunk.
    pub fn next_chunk(&mut self) -> Result<Option<Zeroizing<Vec<u8>>>, BackupError> {
        if let Some(outcome) = self.last {
            return outcome.map(|()| None);
        }
        let waiting = &self.sealed[self.at..];
        let last = waiting.len() <= SEALED_BYTES;
        if last && !self.ended {
            return Ok(None);
        }
        let size = waiting.len().min(SEALED_BYTES);
        let Some(chunk) = open(&self.cipher, self.index, last, waiting[..size].to_vec()) else {
            self.last = Some(Err(BackupError::Damaged));
            return Err(BackupError::Damaged);
        };
        self.at += size;
        self.index += 1;
        if last {
            self.last = Some(Ok(()));
        }
        Ok(Some(chunk))
    }
}

impl fmt::Debug for FileReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileReader(chunk {})", self.index)
    }
}

/// A file of which any part can be read.
pub trait ReadAt: Send + Sync {
    /// Fills `buffer` with what the file has from byte `at` on. Fails with
    /// `UnexpectedEof` when that is not enough.
    fn read_exact_at(&self, buffer: &mut [u8], at: u64) -> io::Result<()>;
}

/// The body of a file, of which any part can be read.
///
/// A read fails with an error of the file, or as [`is_damage`] says.
pub struct Body<F> {
    file: F,
    cipher: ChaCha20Poly1305,
    /// How many bytes the file has after its header.
    sealed: u64,
}

/// The chunk that somebody read last from a [`Body`]: what they read next is
/// often in the same one.
#[derive(Default)]
pub struct LastChunk {
    index: u64,
    /// Empty before the first one.
    content: Zeroizing<Vec<u8>>,
}

impl<F: ReadAt> Body<F> {
    /// How many bytes it has. Of a file that was cut short at any place there
    /// may be a chunk among them that nobody can open: the last one.
    pub fn size(&self) -> u64 {
        let (sealed, chunk) = (SEALED_BYTES as u64, CHUNK_BYTES as u64);
        self.sealed / sealed * chunk + (self.sealed % sealed).saturating_sub(TAG_BYTES as u64)
    }

    /// The bytes from `at` on: `len` of them, fewer where they end, and none
    /// beyond.
    pub fn read(&self, at: u64, len: usize, last: &mut LastChunk) -> io::Result<Vec<u8>> {
        let end = self.size().min(at.saturating_add(len as u64));
        // No more than the file has.
        let mut content = Vec::with_capacity(usize::try_from(end.saturating_sub(at)).unwrap_or_default());
        let mut at = at;
        while at < end {
            let (index, skip) = (at / CHUNK_BYTES as u64, (at % CHUNK_BYTES as u64) as usize);
            if last.content.is_empty() || last.index != index {
                *last = LastChunk {
                    index,
                    content: self.chunk(index)?,
                };
            }
            let there = &last.content[skip..];
            let used = usize::try_from(end - at).map_or(there.len(), |left| left.min(there.len()));
            content.extend_from_slice(&there[..used]);
            at += used as u64;
        }
        Ok(content)
    }

    /// The chunk with this number, which the file has.
    fn chunk(&self, index: u64) -> io::Result<Zeroizing<Vec<u8>>> {
        let start = index * SEALED_BYTES as u64;
        let size = (self.sealed - start).min(SEALED_BYTES as u64);
        let mut sealed = vec![0; size as usize];
        self.file.read_exact_at(&mut sealed, HEADER_BYTES as u64 + start)?;
        let last = start + size == self.sealed;
        open(&self.cipher, index, last, sealed).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
}

/// Whether a read of a [`Body`] failed because the file is not what was written
/// there, or not whole. Otherwise the disk did not give it.
pub fn is_damage(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof)
}

impl<F> fmt::Debug for Body<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Body({} bytes sealed)", self.sealed)
    }
}

impl fmt::Debug for LastChunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LastChunk({})", self.index)
    }
}

/// Why a new file cannot be started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewFileError {
    /// The password will not do as a new one.
    WeakPassword(Weakness),
    /// The phone does not have the memory for Argon2id.
    OutOfMemory,
}

impl From<OutOfMemory> for NewFileError {
    fn from(_: OutOfMemory) -> Self {
        Self::OutOfMemory
    }
}

impl fmt::Display for NewFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WeakPassword(Weakness::TooShort) => "the password is too short",
            Self::WeakPassword(Weakness::TooSimple) => "the password is too simple",
            Self::OutOfMemory => "not enough memory to derive the key from the password",
        })
    }
}

impl std::error::Error for NewFileError {}

impl From<NewFileError> for UsirError {
    fn from(error: NewFileError) -> Self {
        let (kind, code) = match error {
            NewFileError::WeakPassword(_) => (ErrorKind::InvalidInput, codes::PASSWORD_WEAK),
            NewFileError::OutOfMemory => (ErrorKind::Unavailable, codes::NO_MEMORY),
        };
        Self::new(kind, code, format!("no backup file: {error}"))
    }
}

/// Writes a backup file around a body. Every method appends to `out` what
/// comes next in the file.
pub struct FileWriter {
    cipher: ChaCha20Poly1305,
    /// The chunk being filled. It is sealed when more follows it or the body
    /// ends, because the last chunk is marked.
    chunk: Zeroizing<Vec<u8>>,
    index: u64,
}

impl FileWriter {
    /// Starts a file with a new salt from `rng`, which must be a secure
    /// random source: the key, and with it every nonce, depends on the salt
    /// being new. Argon2id takes about a second, so this is not for an async
    /// thread.
    pub fn new(password: &Password, params: KdfParams, rng: &dyn Rng, out: &mut Vec<u8>) -> Result<Self, NewFileError> {
        if let Some(weakness) = password.weakness() {
            return Err(NewFileError::WeakPassword(weakness));
        }
        let mut start = [0u8; START_BYTES];
        start[..15].copy_from_slice(MAGIC);
        start[15..19].copy_from_slice(&params.memory_kib().to_be_bytes());
        start[19..23].copy_from_slice(&params.passes().to_be_bytes());
        rng.fill_bytes(&mut start[23..]);
        let keys = Keys::derive(password, &start, params)?;
        out.extend_from_slice(&start);
        out.extend_from_slice(keys.check.as_ref());
        Ok(Self {
            cipher: keys.cipher,
            chunk: Zeroizing::new(Vec::with_capacity(SEALED_BYTES)),
            index: 0,
        })
    }

    /// More of the body.
    pub fn write(&mut self, mut plaintext: &[u8], out: &mut Vec<u8>) {
        while !plaintext.is_empty() {
            if self.chunk.len() == CHUNK_BYTES {
                self.seal(false, out);
            }
            let (now, later) = plaintext.split_at(plaintext.len().min(CHUNK_BYTES - self.chunk.len()));
            self.chunk.extend_from_slice(now);
            plaintext = later;
        }
    }

    /// The body is complete. It has at least one byte.
    pub fn finish(mut self, out: &mut Vec<u8>) {
        assert!(!self.chunk.is_empty(), "a body is never empty");
        self.seal(true, out);
    }

    fn seal(&mut self, last: bool, out: &mut Vec<u8>) {
        self.cipher
            .encrypt_in_place(&nonce(self.index, last), b"", &mut *self.chunk)
            .expect("a chunk is within the limits of the cipher");
        out.extend_from_slice(&self.chunk);
        self.chunk.clear();
        self.index += 1;
    }
}

impl fmt::Debug for FileWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileWriter(chunk {})", self.index)
    }
}

#[cfg(test)]
mod tests;
