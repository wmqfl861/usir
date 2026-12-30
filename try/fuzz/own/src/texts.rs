#![no_main]
//! Links and codes from anywhere, and JSON that has to be read exactly as it was signed.
use libfuzzer_sys::fuzz_target;
use usir_security::links::{Site, decode_segment, encode_segment};
use usir_types::canonical_json::{Value, parse};

fuzz_target!(|data: &[u8]| {
    let Some((how, data)) = data.split_first() else { return };
    let Ok(text) = std::str::from_utf8(data) else { return };
    match how % 4 {
        0 => {
            let _ = Site::OFFICIAL.parse(text);
            let _ = Site::OFFICIAL.parse(&format!("https://{}/{text}", Site::OFFICIAL.website_domain));
            let _ = Site::OFFICIAL.parse(&format!("{}://{text}", Site::OFFICIAL.link_scheme));
        }
        1 => {
            if let Some(plain) = decode_segment(text) {
                assert_eq!(decode_segment(&encode_segment(&plain)).as_deref(), Some(&*plain));
            }
            let _ = usir_security::b64::decode(text);
            let _ = usir_security::account_id::parse(text);
            let _ = usir_types::media::MediaUri::parse(text).map(|uri| (uri.server_name().len(), uri.media_id().len()));
            let _ = usir_security::links::is_user_id(text);
        }
        2 => {
            let _ = usir_security::mnemonic::parse(text);
        }
        _ => {
            let Ok(value) = parse(text) else { return };
            let canonical = value.to_canonical().expect("what was parsed is within the limits");
            assert_eq!(parse(&canonical).as_ref(), Ok(&value));
            let other: serde_json::Value = serde_json::from_str(text).expect("the other parser takes it, too");
            // "-0" is a number with a fraction to the other one; that value is refused.
            if !text.contains("-0") {
                assert_eq!(Value::from_json(&other).as_ref(), Some(&value));
            }
        }
    }
});
