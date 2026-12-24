// SPDX-License-Identifier: AGPL-3.0-only

//! The interface objects of C1, one file each. Every public item here is
//! part of the Dart bindings (`tools/gen_ffi.sh`); `pub(crate)` items are
//! not.
//!
//! # Rules
//!
//! The app's mock core (`app/lib/core_api/mock/`) implements the Dart
//! interface of every object. Only instance methods of opaque objects are
//! abstract in Dart; static methods, free functions and methods of data
//! types call the core library directly, and a mock cannot stand in for
//! them. Hence:
//!
//! - No free functions and no static methods, except [`app::UsirApp::open`]
//!   and [`selfcheck::run_selfcheck`], which exist only in the real core.
//!   CI fails when the generated Dart calls the core library anywhere else.
//! - Interface objects are opaque (`#[frb(opaque)]`) and come from instance
//!   methods of [`app::UsirApp`] or of other interface objects, never from
//!   a constructor.
//! - Data types are plain structs and enums without methods. Enums may
//!   carry data, such as [`app::LinkTarget`]; Dart gets a `freezed` sealed
//!   class for them.
//!
//! Every function is asynchronous unless it only reads state that is at
//! hand (`#[frb(sync)]`). Errors are [`error::UsirError`]; Dart throws them.
//!
//! # Streams
//!
//! A stream is a `StreamSink<T>` parameter; Dart gets a `Stream<T>`. The
//! current value comes first, then every change. A sink has no cancel
//! callback: when `add` fails, the listener is gone, and the core drops the
//! sink and whatever feeds it.
//!
//! A function with a stream always answers `Ok(())`. Its error would reach
//! nobody in Dart, where the stream just ends. What can fail is checked by
//! the asynchronous function that hands out the object, such as `open_…`, or
//! is said in what the stream brings. Each object has a test in
//! `app/test/host_core/` that listens to its streams and looks for errors
//! that nobody has caught.
//!
//! What belongs to the account goes on whoever logs in and out, and ends when
//! the app closes. Without an account it brings what there is then, such as an
//! empty list. `Core::online.follow` makes such a stream, and `Core::forward`
//! hands it to the app.
//!
//! Lists are C1's `Vec<Diff<T>>`. The bindings have no generic types, so
//! each list has its own change enum with the same four variants, for
//! example for the list of private chats:
//!
//! ```ignore
//! pub enum ChatListDiff {
//!     /// The whole list; the first batch is this alone.
//!     Reset { items: Vec<ChatSummary> },
//!     /// `item` goes in at position `index`.
//!     Insert { index: u32, item: ChatSummary },
//!     /// The item at position `index` becomes `item`.
//!     Update { index: u32, item: ChatSummary },
//!     /// The item at position `index` goes away.
//!     Remove { index: u32 },
//! }
//!
//! pub fn chat_list(&self, sink: StreamSink<Vec<ChatListDiff>>) -> Result<(), UsirError>;
//! ```
//!
//! Each element of the stream is a batch that the app applies in order;
//! positions count in the list as it is after the changes before them.
//!
//! # Long operations
//!
//! An export, an upload or a migration returns a task object at once, with
//! a progress stream, `cancel` and `wait`; see [`task`].

pub mod app;
pub mod auth;
pub mod backup;
pub mod chats;
pub mod communities;
pub mod community;
pub mod conversation;
pub mod diagnostics;
pub mod directory;
pub mod error;
pub mod push;
pub mod reports;
pub mod security;
pub mod selfcheck;
pub mod settings;
pub mod task;
pub mod updates;
