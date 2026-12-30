#![no_main]
//! A picture somebody sent or that the user picked.
use std::io::{Cursor, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};

use libfuzzer_sys::fuzz_target;
use usir_media::bare::Bare;
use usir_media::picture::SMALL;
use usir_media::pixels::Pixels;

fuzz_target!(
    init: std::panic::set_hook(Box::new(|info| if !info.to_string().contains("registry") { eprintln!("{info}"); })),
    |data: &[u8]| {
        let Ok(mut bare) = Bare::of(Cursor::new(data)) else { return };
        let mut out = vec![];
        if bare.read_to_end(&mut out).is_err() {
            return;
        }
        assert_eq!(out.len() as u64, bare.size());
        let mut again = Bare::of(Cursor::new(&out[..])).expect("what came out can be read again");
        let mut twice = vec![];
        again.read_to_end(&mut twice).unwrap();
        assert!(out == twice, "the second pass takes away more");
        let _ = (bare.orientation(), bare.moves(), bare.has_own_colors());
        if bare.can_be_unpacked() && bare.picture().pixels() < 4_000_000 {
            let unpacked = catch_unwind(AssertUnwindSafe(|| Pixels::of(&mut again, SMALL)));
            if let Ok(Ok(pixels)) = unpacked {
                let _ = pixels.is_clear();
                let _ = pixels.pack(80);
            }
        }
    }
);
