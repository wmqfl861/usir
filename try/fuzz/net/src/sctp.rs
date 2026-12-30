#![no_main]
//! A peer that has shaken hands sends whatever it likes: the chunks come from the fuzzer.
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bytes::Bytes;
use libfuzzer_sys::fuzz_target;
use rtc_sctp::*;
use rtc_shared::TransportProtocol;

fn drain(conn: &mut Association, now: Instant) -> Vec<Bytes> {
    let mut out = vec![];
    while let Some(t) = conn.poll_transmit(now) {
        if let Payload::RawEncode(contents) = t.message {
            out.extend(contents);
        }
    }
    out
}

/// Numbers count from where the two sides began, so that small ones mean something.
fn place(body: &mut [u8], of_client: u32, of_server: u32) {
    let mut at = 0;
    while at + 4 <= body.len() {
        let kind = body[at];
        let len = usize::from(u16::from_be_bytes([body[at + 2], body[at + 3]])).max(4);
        let fields: &[(usize, u32)] = match kind {
            0 | 64 | 192 | 194 => &[(4, of_client)],
            3 => &[(4, of_server.wrapping_sub(1))],
            7 => &[(4, of_server.wrapping_sub(1))],
            130 => &[(8, of_client), (12, of_server), (16, of_client)],
            _ => &[],
        };
        for (from, base) in fields {
            if let Some(field) = body.get_mut(at + from..at + from + 4) {
                let n = u32::from_be_bytes(field.try_into().unwrap()).wrapping_add(*base);
                field.copy_from_slice(&n.to_be_bytes());
            }
        }
        at += len.div_ceil(4) * 4;
    }
}

fuzz_target!(|data: &[u8]| {
    let (a, b): (SocketAddr, SocketAddr) = ("127.0.0.1:4444".parse().unwrap(), "127.0.0.1:5555".parse().unwrap());
    let mut now = Instant::now();
    let mut client_ep = Endpoint::new(a, TransportProtocol::UDP, EndpointConfig::default().into(), None);
    let mut server_ep = Endpoint::new(
        b,
        TransportProtocol::UDP,
        EndpointConfig::default().into(),
        Some(ServerConfig::new(TransportConfig::default()).into()),
    );
    let (_, mut client) = client_ep.connect(now, ClientConfig::new(TransportConfig::default()), b).unwrap();
    let mut server: Option<(AssociationHandle, Association)> = None;
    let mut header = [0u8; 8];
    let (mut of_client, mut of_server) = (0, 0);
    let first = |d: &[u8]| u32::from_be_bytes(d[28..32].try_into().unwrap());
    for _ in 0..6 {
        for d in drain(&mut client, now) {
            if d[12] == 1 {
                of_client = first(&d);
            }
            if d[4..8] != [0; 4] {
                header.copy_from_slice(&d[..8]);
            }
            match server_ep.handle(now, a, None, d) {
                Some((ch, DatagramEvent::NewAssociation(conn))) => server = Some((ch, conn)),
                Some((_, DatagramEvent::AssociationEvent(e))) => server.as_mut().unwrap().1.handle_event(e),
                _ => {}
            }
        }
        let Some((_, s)) = server.as_mut() else { break };
        while s.poll().is_some() {}
        for d in drain(s, now) {
            if d[12] == 2 {
                of_server = first(&d);
            }
            if let Some((_, DatagramEvent::AssociationEvent(e))) = client_ep.handle(now, b, None, d) {
                client.handle_event(e);
            }
        }
        while client.poll().is_some() {}
    }
    let Some((ch, mut s)) = server else { return };
    let mut rest = data;
    while let [how, len, tail @ ..] = rest {
        let len = usize::from(*len) * if how & 1 == 1 { 4 } else { 1 };
        let (body, tail) = tail.split_at(len.min(tail.len()));
        rest = tail;
        let mut packet = Vec::with_capacity(12 + body.len());
        packet.extend_from_slice(&header);
        if how & 2 == 2 {
            packet[4..8].fill(0);
        }
        packet.extend_from_slice(&[0; 4]);
        packet.extend_from_slice(body);
        place(&mut packet[12..], of_client, of_server);
        let sum = crc32c::crc32c(&packet);
        packet[8..12].copy_from_slice(&sum.to_le_bytes());
        match server_ep.handle(now, a, None, packet.into()) {
            Some((_, DatagramEvent::AssociationEvent(e))) => s.handle_event(e),
            Some((other, DatagramEvent::NewAssociation(_))) => {
                assert!(other != ch);
            }
            _ => {}
        }
        while let Some(event) = s.poll() {
            if let Event::Stream(StreamEvent::Readable { id }) = event {
                if let Ok(mut stream) = s.stream(id) {
                    while let Ok(Some(chunks)) = stream.read() {
                        let mut buf = vec![0; 70_000];
                        let _ = chunks.read(&mut buf);
                    }
                }
            }
        }
        if how & 4 == 4 {
            if let Ok(mut stream) = s.stream(1) {
                let _ = stream.write(now, &Bytes::from_static(&[7; 3000]));
            }
        }
        let _ = drain(&mut s, now);
        while let Some(e) = s.poll_endpoint_event() {
            server_ep.handle_event(ch, e);
            return;
        }
        if how & 8 == 8 {
            now += Duration::from_millis(u64::from(how >> 4) * 700);
            if s.poll_timeout().is_some_and(|at| at <= now) {
                s.handle_timeout(now);
            }
            let _ = drain(&mut s, now);
        }
    }
});
