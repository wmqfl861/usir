#![no_main]
//! A backup, after its password was right.
use libfuzzer_sys::fuzz_target;
use usir_security::backup::body::{BackupReader, Entry};

fuzz_target!(|data: &[u8]| {
    let _ = usir_security::backup::file::Header::parse(data);
    let Some((how, data)) = data.split_first() else { return };
    let mut reader = BackupReader::from_body();
    for piece in data.chunks(usize::from(*how) * 8 + 1) {
        reader.push(piece);
        loop {
            match reader.next_entry() {
                Ok(Some(Entry::End)) | Ok(None) => break,
                Ok(Some(_)) => {}
                Err(_) => return,
            }
        }
    }
    reader.end();
    while let Ok(Some(entry)) = reader.next_entry() {
        if matches!(entry, Entry::End) {
            break;
        }
    }
    let _ = reader.left_out();
});
