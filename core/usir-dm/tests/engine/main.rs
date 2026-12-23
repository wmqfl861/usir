// SPDX-License-Identifier: AGPL-3.0-only

//! The engine of direct chats on fake gateways: requests and consent, the
//! registered peer, and what happens when the network, the disk or the app
//! fails in between.

mod faults;
mod network;
mod origin;
mod peers;
mod random;
mod requests;
mod world;
