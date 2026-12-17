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
