#![no_main]
//! Two sides shake hands, and the fuzzer stands between them: it changes, drops, repeats and adds packets.
use std::io::Cursor;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use libfuzzer_sys::fuzz_target;
use rtc_dtls::config::{ClientAuthType, ConfigBuilder, ExtendedMasterSecretType, HandshakeConfig};
use rtc_dtls::crypto::Certificate;
use rtc_dtls::endpoint::Endpoint;
use rtc_dtls::handshake::Handshake;
use rtc_dtls::record_layer::RecordLayer;
use rtc_shared::TransportProtocol;

fn config(is_client: bool) -> Arc<HandshakeConfig> {
    let provider = rtc_crypto::default_provider().unwrap();
    let certificate = Certificate::generate_self_signed(vec!["localhost".to_owned()], provider.crypto()).unwrap();
    let builder = ConfigBuilder::default()
        .with_crypto_provider(provider)
        .with_certificates(vec![certificate])
        .with_client_auth(ClientAuthType::RequireAnyClientCert)
        .with_insecure_skip_verify(true)
        .with_extended_master_secret(ExtendedMasterSecretType::Require);
    Arc::new(builder.build(is_client, None).unwrap())
}

thread_local!(static CONFIGS: (Arc<HandshakeConfig>, Arc<HandshakeConfig>) = (config(true), config(false)));

fuzz_target!(|data: &[u8]| {
    let Some((how, mut rest)) = data.split_first() else { return };
    match how % 8 {
        0 => return drop(RecordLayer::unmarshal(&mut Cursor::new(rest))),
        1 => return drop(Handshake::unmarshal(&mut Cursor::new(rest))),
        _ => {}
    }
    let (a, b): (SocketAddr, SocketAddr) = ("127.0.0.1:4444".parse().unwrap(), "127.0.0.1:5555".parse().unwrap());
    let mut now = Instant::now();
    let (of_client, of_server) = CONFIGS.with(|c| (c.0.clone(), c.1.clone()));
    let mut client = Endpoint::new(a, TransportProtocol::UDP, None);
    let mut server = Endpoint::new(b, TransportProtocol::UDP, Some(of_server));
    client.connect(now, b, of_client, None).unwrap();
    for _ in 0..12 {
        for to_server in [true, false] {
            let (from, to, address) = if to_server { (&mut client, &mut server, a) } else { (&mut server, &mut client, b) };
            let mut packets = vec![];
            while let Some(t) = from.poll_transmit() {
                packets.push(t.message.to_vec());
            }
            for mut packet in packets {
                let mut times = 1;
                if let [how, at, with, tail @ ..] = rest {
                    let place = usize::from(*at) * 4 + usize::from(how >> 6);
                    match how % 8 {
                        1 | 2 | 6 => {
                            let count = 1 + usize::from(how % 8 == 2) * 3;
                            for i in 0..count {
                                if let Some(byte) = packet.get_mut((place + i) % 1500) {
                                    *byte = with.wrapping_add(i as u8);
                                }
                            }
                        }
                        3 => packet.truncate(place),
                        4 => times = 0,
                        5 => times = 2,
                        7 => {
                            let n = usize::from(*with).min(tail.len());
                            let at = place.min(packet.len());
                            packet.splice(at..at, tail[..n].iter().copied());
                        }
                        _ => {}
                    }
                    rest = tail;
                }
                for _ in 0..times {
                    let _ = to.read(now, address, None, (&packet[..]).into());
                }
            }
            let address = if to_server { a } else { b };
            let _ = to.write(now, address, b"hello");
        }
        now += Duration::from_millis(1100);
        let _ = client.handle_timeout(b, now);
        let _ = server.handle_timeout(a, now);
    }
});
