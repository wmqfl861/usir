#![no_main]
//! What the other side writes into its offer and its candidates, and the messages that open a channel.
use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use rtc_shared::marshal::Unmarshal;

fuzz_target!(|data: &[u8]| {
    let Some((how, data)) = data.split_first() else { return };
    match how % 3 {
        0 => {
            if let Ok(d) = rtc_sdp::SessionDescription::unmarshal(&mut Cursor::new(data)) {
                let _ = d.marshal();
            }
        }
        1 => {
            if let Ok(text) = std::str::from_utf8(data) {
                if let Ok(c) = rtc_ice::candidate::unmarshal_candidate(text) {
                    let _ = c.marshal();
                    let _ = c.addr();
                }
            }
        }
        _ => {
            let mut b = bytes::Bytes::copy_from_slice(data);
            let _ = rtc_datachannel::message::Message::unmarshal(&mut b);
        }
    }
});
