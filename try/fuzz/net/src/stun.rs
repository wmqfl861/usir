#![no_main]
//! STUN and TURN messages: anybody who knows the port can send them.
use libfuzzer_sys::fuzz_target;
use rtc_stun::message::{Getter, Message};
use rtc_stun::{error_code, fingerprint, integrity, textattrs, uattrs, xoraddr};

fuzz_target!(|data: &[u8]| {
    let mut m = Message::new();
    if m.unmarshal_binary(data).is_err() {
        return;
    }
    let _ = format!("{m}");
    let _ = rtc_stun::addr::MappedAddress::default().get_from(&m);
    let _ = xoraddr::XorMappedAddress::default().get_from(&m);
    let mut code = error_code::ErrorCodeAttribute::default();
    if code.get_from(&m).is_ok() {
        let _ = format!("{code}");
    }
    let _ = uattrs::UnknownAttributes(vec![]).get_from(&m);
    for attr in [6u16, 0x14, 0x15, 0x8022] {
        let _ = textattrs::TextAttribute::get_from_as(&m, rtc_stun::attributes::AttrType(attr));
    }
    let _ = fingerprint::FingerprintAttr.check(&m);
    thread_local!(static CRYPTO: std::sync::Arc<dyn rtc_crypto::RTCCryptoProvider> = rtc_crypto::default_provider().unwrap());
    CRYPTO.with(|c| {
        let _ = integrity::MessageIntegrity::check(&mut m, b"password", c.crypto());
    });
    let _ = rtc_ice::attributes::priority::PriorityAttr::default().get_from(&m);
    let _ = rtc_ice::attributes::control::AttrControl::default().get_from(&m);
    use rtc_turn::proto::*;
    let _ = lifetime::Lifetime::default().get_from(&m);
    let _ = peeraddr::PeerAddress::default().get_from(&m);
    let _ = relayaddr::RelayedAddress::default().get_from(&m);
    let _ = channum::ChannelNumber::default().get_from(&m);
    let _ = data::Data::default().get_from(&m);
    let _ = evenport::EvenPort::default().get_from(&m);
    let _ = reqtrans::RequestedTransport::default().get_from(&m);
});
