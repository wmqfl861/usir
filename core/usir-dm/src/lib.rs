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

pub mod delivery;
pub mod frame;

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

    /// Every code of this module.
    pub const ALL: &[&str] = &[NOTE_UNCONFIRMED, NO_RELAY, WRONG_STATE];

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
