// SPDX-License-Identifier: AGPL-3.0-only

//! One kind of conversation.
//!
//! Defined by WP3: sending, recalling and the state machine of the messages
//! of one kind of conversation. WP3 implements it for channels, WP5 for
//! direct chats with their three delivery paths. `usir-core` routes the C1
//! `Conversation` object to the backend of its kind.
//!
//! 0B only declares the interface; WP3 adds the methods.

/// Sending and message states for one kind of conversation.
pub trait ConversationBackend: Send + Sync {}
