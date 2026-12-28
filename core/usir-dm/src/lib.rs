// SPDX-License-Identifier: AGPL-3.0-only

//! Direct chats (WP5).
//!
//! WP5 implements here the [`usir_types::ConversationBackend`] for direct
//! chats: one encrypted Matrix room per chat for the request, the consent,
//! messages through the server and "ask the peer to come online"; direct and
//! relayed messages over [`usir_types::Transport`]; one message ID on all
//! three paths; and the registration of the peer ("a direct chat has only two
//! people"), with its encrypted copy in the room account data
//! `org.usir.dm.peer`.
//!
//! Like every module it depends only on `usir-types`; `usir-core` assembles it.
//! Skeleton by WP0 (0B).

mod chat;
pub mod delivery;
pub mod engine;
pub mod events;
pub mod frame;
pub mod view;

pub use engine::{Engine, Runner};

/// Client error codes of private chats (`USIR_CHAT_*`), besides those of
/// every module ([`usir_types::error::codes`]). The server's own codes of
/// private chats are `USIR_DM_*` (`contracts/errors/dm.yaml`), so the
/// prefixes never meet. The app gets them through `ChatsApi` (C1).
pub mod codes {
    /// A request with a note while "never through the server" is on,
    /// without the user's confirmation that the note goes through the
    /// server. Nothing was sent. Kind `InvalidInput`.
    pub const NOTE_UNCONFIRMED: &str = "USIR_CHAT_NOTE_UNCONFIRMED";
    /// "Hide IP" needs a relay of the account's server, and it has none.
    /// Kind `Forbidden`.
    pub const NO_RELAY: &str = "USIR_CHAT_NO_RELAY";
    /// The chat is not in the state the call needs, such as declining a
    /// chat that is not an incoming request. Kind `Conflict`.
    pub const WRONG_STATE: &str = "USIR_CHAT_WRONG_STATE";
    /// This account blocked the peer; the app offers to unblock it first.
    /// Kind `Conflict`.
    pub const PEER_BLOCKED: &str = "USIR_CHAT_PEER_BLOCKED";
    /// There is no such account, or it has not set up encryption yet: a
    /// server shows no master key for either, so there is nothing to
    /// register the peer by. Kind `NotFound`.
    pub const PEER_UNAVAILABLE: &str = "USIR_CHAT_PEER_UNAVAILABLE";
    /// The peer's identity changed since this phone last accepted it, and
    /// the user has to confirm it first; or the user has to say first who
    /// the peer is, in a chat that came back from the server only. Kind
    /// `Conflict`.
    pub const IDENTITY_UNCONFIRMED: &str = "USIR_CHAT_IDENTITY_UNCONFIRMED";
    /// The peer is changing its identity: its declaration still names its
    /// former master key, which takes the peer's app seconds to mend. When
    /// it lasts, [`IDENTITY_REFUSED`] follows. Kind `Unavailable`, with the
    /// time after which to try again.
    pub const IDENTITY_UPDATING: &str = "USIR_CHAT_IDENTITY_UPDATING";
    /// The peer's identity fails its check, or it is a key identity that
    /// declares none; only verifying it in person lets it through. Kind
    /// `Forbidden`.
    pub const IDENTITY_REFUSED: &str = "USIR_CHAT_IDENTITY_REFUSED";
    /// The two phones reach each other only through relays now, and those of
    /// the two servers do not take a file this large, nor does the server of
    /// this account, if the message may go there. Its message goes by itself
    /// once the phones reach each other without them. Kind `Conflict`, with
    /// the largest size that goes in
    /// [`ErrorParams::max_bytes`](usir_types::ErrorParams::max_bytes).
    pub const FILE_TOO_LARGE: &str = "USIR_CHAT_FILE_TOO_LARGE";

    /// Every code of this module.
    pub const ALL: &[&str] = &[
        NOTE_UNCONFIRMED,
        NO_RELAY,
        WRONG_STATE,
        PEER_BLOCKED,
        PEER_UNAVAILABLE,
        IDENTITY_UNCONFIRMED,
        IDENTITY_UPDATING,
        IDENTITY_REFUSED,
        FILE_TOO_LARGE,
    ];

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn codes_never_reuse_a_server_code() {
            for info in usir_types::error_codes::ALL {
                assert!(!info.code.starts_with("USIR_CHAT_"), "{}", info.code);
            }
            for code in ALL {
                assert!(code.starts_with("USIR_CHAT_"), "{code}");
            }
        }
    }
}
