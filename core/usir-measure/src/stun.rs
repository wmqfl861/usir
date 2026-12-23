// SPDX-License-Identifier: AGPL-3.0-only

//! The one question a relay answers without an account: which address a
//! request came from (a STUN binding, RFC 8489). The answer shows that the
//! network lets the packets of calls through. The address in it is the
//! phone's own: checked to be there and never handed on.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use usir_types::clock::timeout;
use usir_types::{Clock, Rng};

use crate::connection::Failure;

const HEADER: usize = 20;
const MAGIC: [u8; 4] = 0x2112_a442_u32.to_be_bytes();
const BINDING_REQUEST: u16 = 0x0001;
const BINDING_ANSWER: u16 = 0x0101;
const XOR_MAPPED_ADDRESS: u16 = 0x0020;

/// Packets may get lost: how often to ask over UDP, and how long to wait each
/// time.
const TRIES: usize = 3;
const PATIENCE: Duration = Duration::from_secs(2);

/// Asks over UDP.
pub(crate) async fn over_udp(relay: SocketAddr, clock: &dyn Clock, rng: &dyn Rng) -> Result<(), Failure> {
    let any: SocketAddr = match relay {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(any).await?;
    socket.connect(relay).await?;
    let request = request(rng);
    let mut answer = [0; 1500];
    for _ in 0..TRIES {
        socket.send(&request).await?;
        if let Ok(length) = timeout(clock, PATIENCE, socket.recv(&mut answer)).await {
            return check(&answer[..length?], &request);
        }
    }
    Err(Failure::TIMEOUT)
}

/// Asks over TCP.
pub(crate) async fn over_tcp(relay: SocketAddr, rng: &dyn Rng) -> Result<(), Failure> {
    let mut stream = TcpStream::connect(relay).await?;
    let request = request(rng);
    stream.write_all(&request).await?;
    let mut answer = vec![0; HEADER];
    stream.read_exact(&mut answer).await?;
    let body = usize::from(number(&answer, 2));
    answer.resize(HEADER + body, 0);
    stream.read_exact(&mut answer[HEADER..]).await?;
    check(&answer, &request)
}

/// The request: only a header, which ends with twelve random bytes.
fn request(rng: &dyn Rng) -> [u8; HEADER] {
    let mut request = [0; HEADER];
    request[..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
    request[4..8].copy_from_slice(&MAGIC);
    rng.fill_bytes(&mut request[8..]);
    request
}

/// The answer belongs to `request` and holds an address.
fn check(answer: &[u8], request: &[u8; HEADER]) -> Result<(), Failure> {
    if answer.len() < HEADER || number(answer, 0) != BINDING_ANSWER || answer[4..HEADER] != request[4..] {
        return Err(Failure::ANSWER);
    }
    let mut attributes = &answer[HEADER..];
    while attributes.len() >= 4 {
        if number(attributes, 0) == XOR_MAPPED_ADDRESS {
            return Ok(());
        }
        // Each one is filled up to a multiple of four bytes.
        let length = 4 + usize::from(number(attributes, 2)).next_multiple_of(4);
        attributes = attributes.get(length..).unwrap_or_default();
    }
    Err(Failure::ANSWER)
}

/// The number in the two bytes at `at`.
fn number(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST: [u8; HEADER] = [
        0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
    ];

    /// An answer to `REQUEST` with these attributes.
    fn answer(attributes: &[(u16, &[u8])]) -> Vec<u8> {
        let mut answer = REQUEST.to_vec();
        answer[0] = 1;
        for (kind, value) in attributes {
            answer.extend(kind.to_be_bytes());
            answer.extend(u16::try_from(value.len()).unwrap().to_be_bytes());
            answer.extend(*value);
            answer.resize(answer.len().next_multiple_of(4), 0);
        }
        answer
    }

    #[test]
    fn an_answer_holds_an_address() {
        let address: (u16, &[u8]) = (XOR_MAPPED_ADDRESS, &[0, 1, 2, 3, 4, 5, 6, 7]);
        let software: (u16, &[u8]) = (0x8022, b"relay");
        for good in [answer(&[address]), answer(&[software, address])] {
            assert_eq!(check(&good, &REQUEST), Ok(()));
        }

        let mut to_another = answer(&[address]);
        to_another[19] = 0;
        let mut a_request = answer(&[address]);
        a_request[0] = 0;
        let mut too_long = answer(&[software]);
        too_long[23] = 200;
        for bad in [
            answer(&[]),
            answer(&[software]),
            to_another,
            a_request,
            too_long,
            vec![1, 1],
        ] {
            assert_eq!(check(&bad, &REQUEST), Err(Failure::ANSWER), "{bad:?}");
        }
    }
}
