#![no_main]
//! What comes over the direct connection.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(body) = usir_dm::frame::decode(data) {
        let again = usir_dm::frame::encode(body);
        assert!(usir_dm::frame::decode(&again).is_ok());
    }
});
