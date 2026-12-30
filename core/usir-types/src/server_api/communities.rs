// SPDX-License-Identifier: AGPL-3.0-only

//! What a server says about communities, their files and the directory of
//! communities, and about other servers (C3, `client-community.yaml` and the
//! directory in `client-governance.yaml`).
//!
//! Much of it was written by strangers and comes from other servers. The
//! client takes control characters out of names and texts and cuts them to
//! the length that C3 allows; what a caller does with them besides showing
//! them is up to it.

use std::collections::BTreeMap;
use std::time::Duration;

use super::Removal;
use crate::media::InCommunity;
use crate::{CommunityRef, EventId, JoinMode, MediaUri, Timestamp, UserId};

/// What a community shows to somebody who is not in it: what is in effect on
/// its server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityPreview {
    /// Its name, at most 64 characters. Empty when it has none.
    pub name: String,
    /// Its picture, an `mxc://` address.
    pub avatar: Option<String>,
    /// How many members it has, without the service account; at most a
    /// minute old.
    pub member_count: u32,
    /// The most members that its server lets in; `None` when that one does
    /// not say. A community with as many is full.
    pub max_members: Option<u32>,
    /// How people join.
    pub join_mode: JoinMode,
    /// What it asks those who apply, at most 500 characters. Only with
    /// [`JoinMode::Approval`], and only if it asks something.
    pub join_question: Option<String>,
    /// When it will be dissolved, while the operator of its server is
    /// closing it: until then nobody can join or apply, whatever
    /// `join_mode` says, but for those whom it has invited already.
    pub dissolves: Option<Timestamp>,
}

/// A community to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCommunity {
    /// The name, 1 to 64 characters.
    pub name: String,
    /// The description, at most 1000 characters.
    pub description: Option<String>,
    /// The picture, the `mxc://` address of a file.
    pub avatar: Option<String>,
    /// How people join.
    pub join_mode: JoinMode,
    /// How many days the server keeps the messages of the chat channels,
    /// within what it allows ([`super::ServerRetention`]); `None` for its
    /// default.
    pub retention_days: Option<u32>,
}

/// An interest category of the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryCategory {
    /// What a search and a community's listing name it by.
    pub key: String,
    /// Its names, each at most 64 characters, by language (BCP 47 tags): at
    /// least `zh-Hans` and `en`.
    pub names: BTreeMap<String, String>,
}

/// What to look for in the directory. All that is there has to match; with
/// nothing every listed community does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectoryQuery {
    /// Words from the name, the description or the tags, at most 100
    /// characters.
    pub text: Option<String>,
    /// The key of a category.
    pub category: Option<String>,
    /// A tag, at most 32 characters.
    pub tag: Option<String>,
    /// A language, a BCP 47 tag; `zh` finds `zh-Hans` as well.
    pub language: Option<String>,
    /// [`DirectoryPage::next_cursor`] of the page before; `None` for the
    /// first one.
    pub cursor: Option<String>,
}

/// A page of what the directory found: communities whose name matches first,
/// then the larger ones, then the recently changed ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryPage {
    /// The communities of this page, which can be none although there are more:
    /// the account's server leaves out those that it does not deal with.
    pub items: Vec<CommunityCard>,
    /// For the next page; `None` after the last one.
    pub next_cursor: Option<String>,
}

/// A community as the directory lists it (`CommunityCard` in C3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityCard {
    /// The community.
    pub community: CommunityRef,
    /// Its name, at most 64 characters.
    pub name: String,
    /// Its description, at most 1000 characters.
    pub description: Option<String>,
    /// Its picture, an `mxc://` address.
    pub avatar: Option<String>,
    /// The key of its category.
    pub category: String,
    /// Its tags, at most five of at most 32 characters.
    pub tags: Vec<String>,
    /// Its language, a BCP 47 tag.
    pub language: String,
    /// How people join: [`JoinMode::Open`] or [`JoinMode::Approval`].
    pub join_mode: JoinMode,
    /// How many members it has.
    pub member_count: u32,
    /// When the card last changed.
    pub updated: Timestamp,
}

/// What the directory made of a community that is listed in it, or was. The
/// community's server keeps what the directory answered: it tells it of every
/// change, and of each listed community once a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingStatus {
    /// Where the listing stands.
    pub state: ListingState,
    /// Since when: the time of the change that waits for an answer with
    /// [`ListingState::Waiting`] and [`ListingState::NoAnswer`], and else the
    /// first of the answers in a row that said so. `None` when the server
    /// does not say, as with [`ListingState::NotListed`].
    pub since: Option<Timestamp>,
    /// When the directory last answered about the community; `None` before
    /// it did for the first time.
    pub answered: Option<Timestamp>,
    /// What the directory's operators tell the owner, only with
    /// [`ListingRefusal::Removed`]. `None` until the directory has said it to
    /// the server, and when one of the two is too old for that.
    pub removal: Option<Removal>,
    /// The host name of the directory, whose operators decide about the
    /// listing. `None` when the server is too old to say.
    pub directory: Option<String>,
}

/// Where the listing of a community stands with the directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingState {
    /// It is not listed, and the directory knows.
    NotListed,
    /// The server is about to tell the directory of the last change, which
    /// takes seconds, or the directory has not fetched it yet. Also anything
    /// that this version does not know.
    Waiting,
    /// The directory could not be reached, or its answer was none. The server
    /// tries again.
    NoAnswer,
    /// The directory has the listing. The search does not have to find the
    /// community yet: the directory's operators may look at it first, which
    /// it does not say.
    Taken,
    /// The directory could not get the listing from the server. Both try
    /// again.
    Unreachable,
    /// The directory does not take the community. The server submits it again
    /// every day.
    Refused(ListingRefusal),
}

/// Why the directory does not take a community, as far as it matters to the
/// owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingRefusal {
    /// The directory's operators removed the community.
    Removed,
    /// They take nothing from its server.
    ServerRefused,
    /// Nobody can ask to join it: such communities are not listed.
    InviteOnly,
    /// Something about its data or its server that is not as the directory
    /// wants it, which is for the server's operator to look at, or anything
    /// that this version does not know.
    Other,
}

/// How much of a space for files is taken, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// What the files take.
    pub used: u64,
    /// What they may take. The operator can lower it below what they do.
    pub limit: u64,
}

/// How much the files of an account and of a community take on a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaUsage {
    /// All files of the account.
    pub account: Usage,
    /// The files that all accounts of this server have in the community, if
    /// one was asked for.
    pub community: Option<Usage>,
}

/// A page of the files that a server keeps for a community: those of its own
/// accounts. Members with accounts on other servers have their files there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityMedia {
    /// The files of this page.
    pub files: Vec<CommunityFile>,
    /// How much the files of each account take, on every page all of them:
    /// also of accounts that are not in the community any more.
    pub members: Vec<MemberUsage>,
    /// For the next page; `None` after the last one.
    pub next_cursor: Option<String>,
}

/// A file that a server keeps for a community. One in a channel goes when its
/// message is deleted, a picture with [`crate::ServerApi::release_media`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityFile {
    /// The server's name for the entry.
    pub claim_id: String,
    /// The address of the file.
    pub uri: MediaUri,
    /// What it is for.
    pub used_for: InCommunity,
    /// Its size, in bytes.
    pub size: u64,
    /// Who uploaded it.
    pub user_id: UserId,
    /// When.
    pub uploaded: Timestamp,
    /// The event that shows it; `None` while there is none.
    pub event_id: Option<EventId>,
}

/// How much the files of an account take in a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberUsage {
    /// The account.
    pub user_id: UserId,
    /// In bytes.
    pub used: u64,
}

/// Whether a server could reach another one lately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reachability {
    /// Whether the last try got an answer.
    pub reachable: bool,
    /// How long ago the last try was that got one; `None` when none did
    /// since the asking server started.
    pub last_success_ago: Option<Duration>,
    /// How long ago the last try was that got none; `None` when every one
    /// did.
    pub last_failure_ago: Option<Duration>,
}
