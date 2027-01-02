// SPDX-License-Identifier: AGPL-3.0-only

//! The engine of direct chats on fake gateways: requests and consent, the
//! registered peer, messages and settings through the server, and what
//! happens when the network, the disk or the app fails in between.

mod backup;
mod channels;
mod choices;
mod clock;
mod communities;
mod downloads;
mod faults;
mod files;
mod gaps;
mod ignoring;
mod list;
mod lost;
mod messages;
mod moments;
mod moving;
mod network;
mod notes;
mod nudges;
mod origin;
mod past;
mod peers;
mod random;
mod recalls;
mod requests;
mod restored;
mod rotation;
mod settings;
mod silence;
mod slow;
mod suspended;
mod timeline;
mod transfers;
mod trust;
mod uploads;
mod world;
