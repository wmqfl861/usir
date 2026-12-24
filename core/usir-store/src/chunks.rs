// SPDX-License-Identifier: AGPL-3.0-only

//! How the content of a file lies on the phone's storage
//! (docs/adr/0038-files-of-messages.md).
//!
//! It is cut into chunks of 65,536 bytes, the last one with what is left. On
//! the storage a chunk is 24 random bytes, what XChaCha20-Poly1305 makes of
//! it with them as the nonce, and the tag of 16 bytes. The additional data is
//! `usir:file:v1` and the number of the chunk, 8 bytes with the highest first.
//! Every file has a key of its own.
//!
//! So a file can be read from anywhere in it, and a chunk that somebody
//! changed, moved or took from another file does not open. Nothing in the file
//! says how long it is: the archive knows, and so knows when some of it is
//! gone.
//!
//! The nonces are random, and not the numbers of the chunks: the last chunk of
//! a file that broke off is written again, with whatever comes then.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::os::unix::fs::{FileExt as _, OpenOptionsExt as _};
use std::path::Path;
use std::sync::Arc;

use chacha20poly1305::aead::AeadInOut as _;
use chacha20poly1305::{KeyInit as _, Tag, XChaCha20Poly1305, XNonce};
use usir_types::{Rng, SecretBytes};

/// How much of the content is encrypted together.
pub(crate) const CHUNK_BYTES: usize = 65_536;

const NONCE_BYTES: usize = 24;
const TAG_BYTES: usize = 16;
/// How much longer a chunk is on the storage.
const EXTRA_BYTES: usize = NONCE_BYTES + TAG_BYTES;
/// A whole chunk on the storage.
const SEALED_BYTES: usize = CHUNK_BYTES + EXTRA_BYTES;

const LABEL: &[u8; 12] = b"usir:file:v1";

/// The additional data of the chunk with this number, counted from 0.
fn label(number: u64) -> [u8; LABEL.len() + 8] {
    let mut label = [0; LABEL.len() + 8];
    let (name, place) = label.split_at_mut(LABEL.len());
    name.copy_from_slice(LABEL);
    place.copy_from_slice(&number.to_be_bytes());
    label
}

/// How long a file with `size` bytes of content is on the storage.
pub(crate) fn sealed_size(size: u64) -> u64 {
    size.saturating_add(size.div_ceil(CHUNK_BYTES as u64) * EXTRA_BYTES as u64)
}

/// It is not what was written there.
fn damaged() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// The key of a file.
#[derive(Clone, Debug)]
pub(crate) struct FileKey(SecretBytes);

impl FileKey {
    const LEN: usize = 32;

    pub(crate) fn generate(rng: &dyn Rng) -> Self {
        let mut bytes = vec![0; Self::LEN];
        rng.fill_bytes(&mut bytes);
        Self(SecretBytes::new(bytes))
    }

    /// The key as the archive kept it; `None` when it cannot be one.
    pub(crate) fn from_secret(secret: SecretBytes) -> Option<Self> {
        (secret.len() == Self::LEN).then_some(Self(secret))
    }

    pub(crate) fn expose(&self) -> &[u8] {
        self.0.expose()
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new_from_slice(self.expose()).expect("a key has the right length")
    }
}

/// Writes a file from its beginning to its end.
pub(crate) struct ChunkWriter {
    /// Stands at its end.
    file: File,
    cipher: XChaCha20Poly1305,
    rng: Arc<dyn Rng>,
    /// How many chunks it has.
    chunks: u64,
}

impl ChunkWriter {
    /// Begins the file at `path`, where nothing is yet.
    pub(crate) fn create(path: &Path, key: &FileKey, rng: Arc<dyn Rng>) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        Ok(Self {
            file: options.open(path)?,
            cipher: key.cipher(),
            rng,
            chunks: 0,
        })
    }

    /// Goes on with the file at `path`, after the last whole chunk that
    /// opens. Whatever the phone went through, that is no more than what was
    /// written last; what came before nobody looks at here.
    pub(crate) fn resume(path: &Path, key: &FileKey, rng: Arc<dyn Rng>) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        // It is missing when the power went before it was made.
        options.read(true).write(true).create(true).truncate(false).mode(0o600);
        let mut file = options.open(path)?;
        let cipher = key.cipher();
        let chunks = whole_chunks(&file, &cipher)?;
        file.set_len(chunks * SEALED_BYTES as u64)?;
        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file,
            cipher,
            rng,
            chunks,
        })
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn write_into(&mut self, file: File) {
        self.file = file;
    }

    /// How much of the content is there, all of it in whole chunks.
    pub(crate) fn size(&self) -> u64 {
        self.chunks * CHUNK_BYTES as u64
    }

    /// Adds `content` in chunks of its own: whole ones, but for the last one
    /// of the file. After a failure the file is of no use.
    pub(crate) fn write(&mut self, content: &[u8]) -> io::Result<()> {
        let mut sealed = Vec::with_capacity(content.len() + content.len().div_ceil(CHUNK_BYTES) * EXTRA_BYTES);
        for chunk in content.chunks(CHUNK_BYTES) {
            let mut nonce = XNonce::default();
            self.rng.fill_bytes(&mut nonce);
            sealed.extend_from_slice(&nonce);
            let start = sealed.len();
            sealed.extend_from_slice(chunk);
            let tag = self
                .cipher
                .encrypt_inout_detached(&nonce, &label(self.chunks), (&mut sealed[start..]).into())
                .expect("a chunk is within the limits of the cipher");
            sealed.extend_from_slice(&tag);
            self.chunks += 1;
        }
        self.file.write_all(&sealed)
    }

    /// Waits until the storage has the content.
    pub(crate) fn sync(&self) -> io::Result<()> {
        self.file.sync_all()
    }
}

/// Reads a file from anywhere in it.
pub(crate) struct ChunkReader {
    /// `None` when there is nothing in it.
    file: Option<File>,
    cipher: XChaCha20Poly1305,
    size: u64,
}

impl ChunkReader {
    /// Opens the file at `path`, which has `size` bytes of content. `None` for
    /// one that broke off: it has what [`ChunkWriter::resume`] would go on
    /// from.
    ///
    /// Everything here fails with `NotFound`, `UnexpectedEof` or `InvalidData`
    /// when the storage does not have what was written there.
    pub(crate) fn open(path: &Path, key: &FileKey, size: Option<u64>) -> io::Result<Self> {
        let cipher = key.cipher();
        let (file, size) = match (File::open(path), size) {
            (Ok(file), Some(size)) if file.metadata()?.len() != sealed_size(size) => return Err(damaged()),
            (Ok(file), Some(size)) => (Some(file), size),
            (Ok(file), None) => {
                let chunks = whole_chunks(&file, &cipher)?;
                (Some(file), chunks * CHUNK_BYTES as u64)
            }
            // The power went before it was made.
            (Err(e), None) if e.kind() == io::ErrorKind::NotFound => (None, 0),
            (Err(e), _) => return Err(e),
        };
        Ok(Self { file, cipher, size })
    }

    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    /// The content from `offset` on, `len` bytes or as many as there are.
    pub(crate) fn read_at(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let Some(file) = &self.file else {
            return Ok(Vec::new());
        };
        let end = self.size.min(offset.saturating_add(len as u64));
        let mut content = Vec::with_capacity(usize::try_from(end.saturating_sub(offset)).unwrap_or(0));
        let mut sealed = vec![0; SEALED_BYTES];
        let mut at = offset;
        while at < end {
            let (number, skip) = (at / CHUNK_BYTES as u64, at % CHUNK_BYTES as u64);
            let start = at - skip;
            let there = (self.size - start).min(CHUNK_BYTES as u64) as usize;
            let chunk = read_chunk(file, &self.cipher, number, &mut sealed[..there + EXTRA_BYTES])?;
            let wanted = there.min((end - start) as usize);
            content.extend_from_slice(&chunk[skip as usize..wanted]);
            at = start + wanted as u64;
        }
        Ok(content)
    }
}

/// Reads the chunk `number` into `sealed`, which is as long as that is on the
/// storage, and opens it there.
fn read_chunk<'a>(
    file: &File,
    cipher: &XChaCha20Poly1305,
    number: u64,
    sealed: &'a mut [u8],
) -> io::Result<&'a mut [u8]> {
    file.read_exact_at(sealed, number * SEALED_BYTES as u64)?;
    let (nonce, rest) = sealed.split_at_mut(NONCE_BYTES);
    let (content, tag) = rest.split_at_mut(rest.len() - TAG_BYTES);
    let nonce = XNonce::try_from(&*nonce).map_err(|_| damaged())?;
    let tag = Tag::try_from(&*tag).map_err(|_| damaged())?;
    cipher
        .decrypt_inout_detached(&nonce, &label(number), (&mut *content).into(), &tag)
        .map_err(|_| damaged())?;
    Ok(content)
}

/// How many whole chunks `file` has, up to the last one that opens.
fn whole_chunks(file: &File, cipher: &XChaCha20Poly1305) -> io::Result<u64> {
    let mut sealed = vec![0; SEALED_BYTES];
    let mut chunks = file.metadata()?.len() / SEALED_BYTES as u64;
    while chunks > 0 {
        match read_chunk(file, cipher, chunks - 1, &mut sealed) {
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => chunks -= 1,
            Err(e) => return Err(e),
        }
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU8, Ordering};

    use usir_testkit::platform::SeededRng;

    use super::*;

    const SIZES: [usize; 7] = [
        0,
        1,
        CHUNK_BYTES - 1,
        CHUNK_BYTES,
        CHUNK_BYTES + 1,
        2 * CHUNK_BYTES,
        2 * CHUNK_BYTES + 77,
    ];

    fn rng(seed: u64) -> Arc<dyn Rng> {
        Arc::new(SeededRng::new(seed))
    }

    /// Content that has no two chunks alike.
    fn content(size: usize) -> Vec<u8> {
        let mut content = vec![0; size];
        SeededRng::new(9).fill_bytes(&mut content);
        content
    }

    /// A directory with a file that has this content.
    fn written(content: &[u8], seed: u64) -> (tempfile::TempDir, PathBuf, FileKey) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        let rng = rng(seed);
        let key = FileKey::generate(&*rng);
        let mut writer = ChunkWriter::create(&path, &key, rng).unwrap();
        // Whole chunks at a time, however many.
        for part in content.chunks(2 * CHUNK_BYTES) {
            writer.write(part).unwrap();
        }
        writer.sync().unwrap();
        (dir, path, key)
    }

    fn all(path: &Path, key: &FileKey, size: usize) -> io::Result<Vec<u8>> {
        ChunkReader::open(path, key, Some(size as u64))?.read_at(0, usize::MAX)
    }

    #[test]
    fn a_file_is_read_from_anywhere() {
        for size in SIZES {
            let content = content(size);
            let (_dir, path, key) = written(&content, 1);
            let reader = ChunkReader::open(&path, &key, Some(size as u64)).unwrap();
            assert_eq!(reader.size(), size as u64);
            let ends = [
                0,
                1,
                100,
                CHUNK_BYTES - 1,
                CHUNK_BYTES,
                CHUNK_BYTES + 1,
                size,
                usize::MAX,
            ];
            for offset in ends {
                for len in ends {
                    let expected = content.get(offset..).unwrap_or_default();
                    let expected = &expected[..len.min(expected.len())];
                    assert_eq!(reader.read_at(offset as u64, len).unwrap(), expected, "{offset} {len}");
                }
            }
            assert!(reader.read_at(u64::MAX, 1).unwrap().is_empty());
        }
    }

    /// Files of an earlier version of the app must stay readable. What is
    /// expected here comes from another implementation: ChaCha20-Poly1305 of
    /// OpenSSL with a key that HChaCha20 makes.
    #[test]
    fn the_format_stays_as_it_is() {
        /// The first nonce is all ones, the second one all twos.
        struct Counting(AtomicU8);
        impl Rng for Counting {
            fn fill_bytes(&self, dest: &mut [u8]) {
                dest.fill(self.0.fetch_add(1, Ordering::Relaxed));
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        let key = FileKey::from_secret(SecretBytes::new((0..32).collect())).unwrap();
        let mut writer = ChunkWriter::create(&path, &key, Arc::new(Counting(1.into()))).unwrap();
        writer.write(&[0; CHUNK_BYTES]).unwrap();
        writer.write(b"usir").unwrap();
        let sealed = fs::read(&path).unwrap();
        let hex = |bytes: &[u8]| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        let (first, second) = sealed.split_at(24 + 65_536 + 16);
        assert_eq!(first[..24], [1; 24]);
        assert_eq!(hex(&first[24..40]), "a9e117087c16b9429c84ed23a692140a");
        assert_eq!(hex(&first[first.len() - 16..]), "688c338cb57e760912b9ea9db4f623e1");
        assert_eq!(second[..24], [2; 24]);
        assert_eq!(hex(&second[24..]), "d3925b56a280aadf1d8464fd9d5d7193829d0b49");
    }

    /// Nobody can change anything in it without being found out: not a byte,
    /// not its length, not the order of its chunks. Nor does a chunk of
    /// another file pass.
    #[test]
    fn whatever_is_changed_does_not_open() {
        let content = content(2 * CHUNK_BYTES + 3);
        let (_dir, path, key) = written(&content, 1);
        let sealed = fs::read(&path).unwrap();
        let is_refused = |sealed: &[u8], what: &str| {
            fs::write(&path, sealed).unwrap();
            let read = all(&path, &key, content.len());
            assert_eq!(read.unwrap_err().kind(), io::ErrorKind::InvalidData, "{what}");
        };
        // Every byte of the last chunk, and of a whole one the first and the
        // last ones, which are the nonce and the tag, and some between.
        let whole = (0..100).chain((100..SEALED_BYTES - 100).step_by(997));
        let whole = whole.chain(SEALED_BYTES - 100..SEALED_BYTES);
        for at in whole.chain(2 * SEALED_BYTES..sealed.len()) {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            is_refused(&changed, &format!("byte {at}"));
        }
        for len in [0, 1, SEALED_BYTES, 2 * SEALED_BYTES, sealed.len() - 1] {
            is_refused(&sealed[..len], &format!("{len} bytes"));
        }
        is_refused(&[&sealed[..], &[0]].concat(), "one byte more");
        let (first, rest) = sealed.split_at(SEALED_BYTES);
        let (second, last) = rest.split_at(SEALED_BYTES);
        is_refused(&[second, first, last].concat(), "another order");
        is_refused(&[first, first, last].concat(), "one chunk twice");
        let (_other_dir, other, _) = written(&content, 2);
        let other = fs::read(other).unwrap();
        is_refused(&[first, &other[SEALED_BYTES..]].concat(), "chunks of another file");

        // What is whole can still be read beside what is not.
        let mut changed = sealed.clone();
        changed[SEALED_BYTES] ^= 1;
        fs::write(&path, &changed).unwrap();
        let reader = ChunkReader::open(&path, &key, Some(content.len() as u64)).unwrap();
        assert_eq!(reader.read_at(0, CHUNK_BYTES).unwrap(), content[..CHUNK_BYTES]);
        assert!(reader.read_at(CHUNK_BYTES as u64 - 1, 2).is_err());
        let last = 2 * CHUNK_BYTES;
        assert_eq!(reader.read_at(last as u64, 10).unwrap(), content[last..]);
        fs::remove_file(&path).unwrap();
        let missing = all(&path, &key, content.len()).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    /// The content is nowhere in the file, and the same content is another
    /// file the next time.
    #[test]
    fn nothing_shows_what_is_in_a_file() {
        let content = b"the same words, again and again. ".repeat(3000);
        let (_dir, path, _) = written(&content, 1);
        let (_other_dir, other, _) = written(&content, 2);
        let (one, other) = (fs::read(path).unwrap(), fs::read(other).unwrap());
        assert!(!one.windows(8).any(|bytes| bytes == &content[..8]));
        assert_ne!(one[..SEALED_BYTES], other[..SEALED_BYTES]);
        assert_ne!(one[24..100], one[SEALED_BYTES + 24..SEALED_BYTES + 100]);
    }

    /// Wherever a file breaks off, what is left are the chunks before, and it
    /// goes on after them.
    #[test]
    fn a_file_goes_on_from_where_it_broke_off() {
        let content = content(2 * CHUNK_BYTES + 77);
        let (_dir, path, key) = written(&content, 1);
        let sealed = fs::read(&path).unwrap();
        let cuts = [
            0,
            1,
            SEALED_BYTES - 1,
            SEALED_BYTES,
            SEALED_BYTES + 41,
            sealed.len() - 1,
            sealed.len(),
        ];
        let mut broken: Vec<_> = cuts.map(|len| (len / SEALED_BYTES, sealed[..len].to_vec())).into();
        // The storage had the length, but not yet what belongs there.
        broken.push((1, [&sealed[..SEALED_BYTES], &[0; SEALED_BYTES]].concat()));
        broken.push((0, vec![0; 2 * SEALED_BYTES + 5]));
        for (chunks, sealed) in broken {
            fs::write(&path, &sealed).unwrap();
            let there = chunks * CHUNK_BYTES;
            let reader = ChunkReader::open(&path, &key, None).unwrap();
            assert_eq!(reader.size(), there as u64);
            assert_eq!(reader.read_at(0, usize::MAX).unwrap(), content[..there]);
            assert_eq!(fs::read(&path).unwrap(), sealed, "a look changes nothing");

            let mut writer = ChunkWriter::resume(&path, &key, rng(3)).unwrap();
            assert_eq!(writer.size(), there as u64);
            writer.write(&content[there..]).unwrap();
            drop(writer);
            assert_eq!(all(&path, &key, content.len()).unwrap(), content);
        }
        // The power went before it was made.
        fs::remove_file(&path).unwrap();
        let reader = ChunkReader::open(&path, &key, None).unwrap();
        assert_eq!((reader.size(), reader.read_at(0, 1).unwrap()), (0, Vec::new()));
        assert_eq!(ChunkWriter::resume(&path, &key, rng(3)).unwrap().size(), 0);
    }

    /// Nobody writes over a file that is there.
    #[test]
    fn a_new_file_has_a_place_of_its_own() {
        let (_dir, path, key) = written(b"there", 1);
        let taken = ChunkWriter::create(&path, &key, rng(1)).err().unwrap();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(all(&path, &key, 5).unwrap(), b"there");
        let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);
    }
}
