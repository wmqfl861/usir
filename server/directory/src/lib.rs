// SPDX-License-Identifier: AGPL-3.0-only

//! U社 community directory (C6 in the interface contracts).
//!
//! The directory never talks to apps and never sees user accounts or
//! addresses. Servers tell it that a community's listing changed
//! (`POST /v1/submit`); the directory pulls the listing and the space's create
//! event from that server, checks that the create event really is the space
//! and was sent from that server, filters keywords, and indexes the card for
//! search. Every listed community is pulled again daily: a 404 delists it at
//! once, and seven days of being unreachable delist it automatically.
//!
//! Servers also announce reports of listed communities (`POST /v1/reports`):
//! the directory fetches each one back from the announcing server and keeps it
//! in its report queue.
//!
//! The project's operators work through the admin API (`/admin/v1`) from the
//! official server's governance backend, with short-lived assertions that the
//! official server signs: they remove, restore and approve communities, keep
//! the lists of refused servers, keywords and categories, and handle the
//! report queue.

pub mod admin;
pub mod api;
pub mod canonical;
pub mod card;
pub mod chinese;
pub mod clock;
pub mod config;
pub mod discovery;
pub mod error;
pub mod event;
pub mod fetch;
pub mod ids;
pub mod net;
pub mod ratelimit;
pub mod reports;
pub mod signing;
pub mod store;
pub mod text;
pub mod worker;

/// Error codes generated from contracts/errors/ by tools/gen_constants.py.
#[path = "../../../core/usir-types/src/error_codes.rs"]
pub mod error_codes;

/// Global constants generated from contracts/constants.yaml.
#[path = "../../../core/usir-types/src/constants.rs"]
pub mod constants;

/// Version of this service, reported in the User-Agent of outgoing requests.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Log filter unless USIR_DIRECTORY_LOG sets another. The libraries stay at
/// warnings: their debug output names the addresses they connect to.
pub const DEFAULT_LOG_FILTER: &str = "info,sqlx=warn,hyper=warn,hyper_util=warn,reqwest=warn,hickory_resolver=warn,hickory_proto=warn";
