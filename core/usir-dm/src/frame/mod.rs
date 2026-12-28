// SPDX-License-Identifier: AGPL-3.0-only

//! The frames of the direct-connection protocol (C5,
//! `contracts/proto/usir/p2p/v1/frame.proto`).
//!
//! The types are generated into [`v1`] by `core/usir-dm/protogen` (pure
//! Rust, no `protoc`); this module only adds the encoding of one frame per
//! [`usir_types::Transport`] frame.

#[allow(clippy::all, missing_docs)]
#[rustfmt::skip]
pub mod v1;

use prost::Message;
use usir_types::{Result, UsirError};

pub use v1::frame::Body;
pub use v1::{
    Ack, Bye, FileChunk, FileGet, FilePart, FileStop, FilesTaken, Frame, Gap, Hello, Msg, MsgKind, Ping, Policy, Pong,
    Recall, Summary,
};

/// The version of the protocol in [`Hello::protocol_version`].
pub const PROTOCOL_VERSION: u32 = 1;

/// The bytes of one frame, as sent on a channel.
pub fn encode(body: Body) -> Vec<u8> {
    Frame { body: Some(body) }.encode_to_vec()
}

/// Reads one frame. Fails with `USIR_CLIENT_INVALID_INPUT` for bytes that
/// are not a frame or a frame without a body, which a newer version may send:
/// the caller skips it.
pub fn decode(bytes: &[u8]) -> Result<Body> {
    let frame = Frame::decode(bytes).map_err(|err| UsirError::invalid_input(format!("not a C5 frame: {err}")))?;
    frame
        .body
        .ok_or_else(|| UsirError::invalid_input("a C5 frame without a body, or of a newer version"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let ack = Body::Ack(Ack {
            epoch: 3,
            acked_seq: 41,
            gaps: vec![Gap { first: 43, last: 44 }],
            max_seq: 45,
        });
        let bytes = encode(ack.clone());
        assert_eq!(decode(&bytes).unwrap(), ack);
    }

    #[test]
    fn garbage_and_empty_frames_are_refused() {
        assert!(decode(&[0xff, 0xff, 0xff]).is_err());
        // A frame whose body is a field this version does not know.
        let unknown = [0xa2, 0x06, 0x00];
        assert!(decode(&unknown).is_err());
        assert!(decode(&[]).is_err());
    }
}
