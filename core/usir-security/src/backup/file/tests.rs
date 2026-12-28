// SPDX-License-Identifier: AGPL-3.0-only

//! Reading a file here and there. What makes a file, and what is refused, say
//! the shared cases of `contracts/testvectors/backup/file.json`
//! (`tests/backup.rs`).

use super::*;

impl FileReader {
    /// One that reads what [`Self::seal`] gives. There is no password.
    pub(in crate::backup) fn of_a_test() -> Self {
        Self::new(ChaCha20Poly1305::new(&[7; 32].into()))
    }

    /// The file with this body.
    pub(in crate::backup) fn seal(&self, body: &[u8]) -> Vec<u8> {
        let mut file = vec![0; HEADER_BYTES];
        let mut writer = FileWriter {
            cipher: self.cipher.clone(),
            chunk: Zeroizing::default(),
            index: 0,
        };
        writer.write(body, &mut file);
        writer.finish(&mut file);
        file
    }
}

/// A file that is all in the memory.
impl ReadAt for Vec<u8> {
    fn read_exact_at(&self, buffer: &mut [u8], at: u64) -> io::Result<()> {
        let there = self.get(at as usize..).unwrap_or_default();
        let there = there.get(..buffer.len()).ok_or(io::ErrorKind::UnexpectedEof)?;
        buffer.copy_from_slice(there);
        Ok(())
    }
}

/// So many bytes, of which no two chunks have the same.
fn content(size: usize) -> Vec<u8> {
    (0..size).map(|at| (at / 251 + at) as u8).collect()
}

fn body(reader: &FileReader, file: Vec<u8>) -> Body<Vec<u8>> {
    let len = file.len() as u64;
    reader.body(file, len)
}

#[test]
fn any_part_of_a_body_can_be_read() {
    let reader = FileReader::of_a_test();
    for size in [1, 5, CHUNK_BYTES - 1, CHUNK_BYTES, CHUNK_BYTES + 1, 3 * CHUNK_BYTES + 5] {
        let content = content(size);
        let file = reader.seal(&content);
        assert_eq!(file.len() as u64, HEADER_BYTES as u64 + sealed_len(size as u64));
        let body = body(&reader, file);
        assert_eq!(body.size(), size as u64);
        let mut last = LastChunk::default();
        let chunks = (0..=4).flat_map(|chunk| [0, 1, 7, CHUNK_BYTES - 1].map(|at| chunk * CHUNK_BYTES + at));
        for at in chunks.chain([size - 1, size, size + 1]) {
            for len in [0, 1, 2, CHUNK_BYTES, CHUNK_BYTES + 1, usize::MAX] {
                let expected = content.get(at..size.min(at.saturating_add(len))).unwrap_or_default();
                let read = body.read(at as u64, len, &mut last).unwrap();
                assert!(read == expected, "{len} from {at} of {size}");
                let anew = body.read(at as u64, len, &mut LastChunk::default()).unwrap();
                assert!(anew == expected, "{len} from {at} of {size}, first");
            }
        }
    }
}

/// Whoever changes something in a file spoils the chunk that it is in, and
/// nothing else.
#[test]
fn a_change_costs_one_chunk() {
    let reader = FileReader::of_a_test();
    let content = content(3 * CHUNK_BYTES);
    let mut file = reader.seal(&content);
    file[HEADER_BYTES + SEALED_BYTES + 5] ^= 1;
    let body = body(&reader, file);
    let mut last = LastChunk::default();
    for (at, len) in [(0, CHUNK_BYTES), (2 * CHUNK_BYTES, CHUNK_BYTES)] {
        assert!(body.read(at as u64, len, &mut last).unwrap() == content[at..at + len]);
    }
    for (at, len) in [
        (CHUNK_BYTES, 1),
        (CHUNK_BYTES - 1, 2),
        (2 * CHUNK_BYTES - 1, 1),
        (0, usize::MAX),
    ] {
        let failed = body.read(at as u64, len, &mut last).unwrap_err();
        assert!(is_damage(&failed), "{len} from {at}: {failed}");
    }
    // What it read before that is still good.
    assert!(body.read(0, CHUNK_BYTES, &mut last).unwrap() == content[..CHUNK_BYTES]);
}

/// The last chunk of a file says that it is the last. So nobody can open the
/// one that a cut makes the last.
#[test]
fn a_cut_costs_the_last_chunk_that_is_there() {
    let reader = FileReader::of_a_test();
    let content = content(2 * CHUNK_BYTES + 100);
    let file = reader.seal(&content);
    let cuts = (0..=2).flat_map(|chunk| [0, 1, TAG_BYTES, TAG_BYTES + 1, 100].map(|at| chunk * SEALED_BYTES + at));
    for sealed in cuts {
        let body = body(&reader, file[..HEADER_BYTES + sealed].to_vec());
        let whole = sealed.saturating_sub(1) / SEALED_BYTES * CHUNK_BYTES;
        let mut last = LastChunk::default();
        let read = body.read(0, whole, &mut last).unwrap();
        assert!(read == content[..whole], "{sealed}");
        match body.read(whole as u64, 1, &mut last) {
            Ok(nothing) => assert!(nothing.is_empty(), "{sealed}"),
            Err(error) => assert!(is_damage(&error), "{sealed}: {error}"),
        }
    }
    // Somebody cuts it after it was opened.
    let body = reader.body(file[..HEADER_BYTES + SEALED_BYTES + 5].to_vec(), file.len() as u64);
    let mut last = LastChunk::default();
    assert!(body.read(0, CHUNK_BYTES, &mut last).unwrap() == content[..CHUNK_BYTES]);
    let error = body.read(CHUNK_BYTES as u64, 1, &mut last).unwrap_err();
    assert!(is_damage(&error), "{error}");
}

/// An error of the disk is none of the file: it can go away.
#[test]
fn an_error_of_the_disk_is_no_damage() {
    struct Broken;
    impl ReadAt for Broken {
        fn read_exact_at(&self, _: &mut [u8], _: u64) -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }
    let body = FileReader::of_a_test().body(Broken, 1000);
    let error = body.read(0, 1, &mut LastChunk::default()).unwrap_err();
    assert!(!is_damage(&error) && error.kind() == io::ErrorKind::PermissionDenied);
}
