// SPDX-License-Identifier: AGPL-3.0-only

//! The answers of `client-community.yaml`, and those about the directory of
//! `client-governance.yaml`.
//!
//! What a community or the directory says comes through the account's server
//! from others. An entry of a list that is not as C3 says is left out, and
//! the rest of the list stays usable.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use usir_security::account_id::is_server_name;
use usir_types::media::{InCommunity, MediaClaim, MediaUse};
use usir_types::server_api::{
    self as api, CommunityCard, CommunityFile, CommunityMedia, CommunityPreview, DirectoryCategory, DirectoryPage,
    ListingRefusal, ListingState, ListingStatus, MediaUsage, MemberUsage, Reachability, ServerAddress,
};
use usir_types::{CommunityRef, EventId, JoinMode, MediaUri, Result, RoomId, Timestamp, UserId};

use super::standing::Removed;
use super::{Answer, Wire, plain};

/// The most characters of names and texts (C3).
const MAX_NAME_CHARS: usize = 64;
const MAX_QUESTION_CHARS: usize = 500;
const MAX_DESCRIPTION_CHARS: usize = 1000;
const MAX_TAG_CHARS: usize = 32;
/// The most tags of a community.
const MAX_TAGS: usize = 5;
/// The longest identifier of Matrix, in bytes.
const MAX_ID: usize = 255;

/// Keeps the line breaks of a text.
fn text(text: &str, max: usize) -> String {
    plain(text, max, |c| c == '\n' || c == '\t')
}

/// A name, in one line.
fn name(name: &str, max: usize) -> String {
    plain(name, max, |_| false)
}

/// A number of members: more than the app can count is that much.
fn count(members: u64) -> u32 {
    u32::try_from(members).unwrap_or(u32::MAX)
}

/// Whether `id` is `sigil` and what Matrix allows after it.
fn is_id(id: &str, sigil: char) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._~+/=:-".contains(&b);
    let rest = id.strip_prefix(sigil).filter(|rest| !rest.is_empty());
    id.len() <= MAX_ID && rest.is_some_and(|rest| rest.bytes().all(allowed))
}

pub(crate) fn is_room(id: &RoomId) -> bool {
    is_id(id.as_str(), '!')
}

pub(crate) fn is_event(id: &EventId) -> bool {
    is_id(id.as_str(), '$')
}

pub(super) fn is_account(id: &UserId) -> bool {
    let named = id.localpart().is_some_and(|localpart| !localpart.is_empty());
    named && id.as_str().len() <= MAX_ID && id.server_name().is_some_and(is_server_name)
}

/// Whether `address` is that of a file on a Matrix server.
fn is_file(address: &str) -> bool {
    MediaUri::parse(address).is_some_and(|uri| is_server_name(uri.server_name()))
}

/// `[a-z][a-z0-9_]{0,31}`
fn is_category(key: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
    key.len() <= 32 && key.starts_with(|c: char| c.is_ascii_lowercase()) && key.bytes().all(allowed)
}

/// A BCP 47 tag.
fn is_language(tag: &str) -> bool {
    let of_a_tag = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    (2..=35).contains(&tag.len()) && tag.bytes().all(of_a_tag)
}

/// Those of `entries` that are a `W` which `make` makes something of.
pub(crate) fn usable<W: DeserializeOwned, T>(entries: Vec<Value>, make: impl Fn(W) -> Option<T>) -> Vec<T> {
    let wires = entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value(entry).ok());
    wires.filter_map(make).collect()
}

fn community(server_name: String, space_id: String) -> Option<CommunityRef> {
    (is_server_name(&server_name) && is_id(&space_id, '!')).then(|| CommunityRef {
        server_name,
        space_id: RoomId::new(space_id),
    })
}

#[derive(Deserialize)]
pub(crate) struct Preview {
    name: String,
    avatar: Option<String>,
    member_count: u64,
    max_members: Option<u64>,
    join_mode: JoinMode,
    join_question: Option<String>,
    dissolves_ts: Option<i64>,
}

impl Wire<CommunityPreview> for Preview {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<CommunityPreview> {
        let question = self.join_question.map(|question| text(&question, MAX_QUESTION_CHARS));
        let asks = |question: &String| self.join_mode == JoinMode::Approval && !question.trim().is_empty();
        Ok(CommunityPreview {
            name: name(&self.name, MAX_NAME_CHARS),
            avatar: self.avatar.filter(|avatar| is_file(avatar)),
            member_count: count(self.member_count),
            max_members: self.max_members.map(count),
            join_question: question.filter(asks),
            join_mode: self.join_mode,
            dissolves: self.dissolves_ts.map(Timestamp::said_by_server),
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Created {
    space_id: String,
    server_name: String,
}

impl Wire<CommunityRef> for Created {
    fn check(self, answer: &Answer, server: &ServerAddress) -> Result<CommunityRef> {
        let created = community(self.server_name, self.space_id);
        let here = created.filter(|community| community.server_name == server.name);
        here.ok_or_else(|| answer.not_as_agreed("no community of this server"))
    }
}

#[derive(Deserialize)]
pub(crate) struct Categories {
    categories: Vec<Value>,
}

#[derive(Deserialize)]
struct Category {
    key: String,
    names: BTreeMap<String, String>,
}

impl Wire<Vec<DirectoryCategory>> for Categories {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<Vec<DirectoryCategory>> {
        Ok(usable(self.categories, |category: Category| {
            let names = category
                .names
                .into_iter()
                .map(|(tag, it)| (tag, name(&it, MAX_NAME_CHARS)));
            let names: BTreeMap<_, _> = names
                .filter(|(tag, name)| is_language(tag) && !name.is_empty())
                .collect();
            (is_category(&category.key) && !names.is_empty()).then_some(DirectoryCategory {
                key: category.key,
                names,
            })
        }))
    }
}

#[derive(Deserialize)]
pub(crate) struct Found {
    items: Vec<Value>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Card {
    server_name: String,
    space_id: String,
    name: String,
    description: Option<String>,
    avatar: Option<String>,
    category: String,
    tags: Vec<String>,
    lang: String,
    join_mode: JoinMode,
    member_count: u64,
    updated_ts: i64,
}

impl Wire<DirectoryPage> for Found {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<DirectoryPage> {
        let items = usable(self.items, |card: Card| {
            // Nobody finds a community that takes only those whom it invites.
            let listed = is_category(&card.category) && is_language(&card.lang) && card.join_mode != JoinMode::Invite;
            let tags = card.tags.iter().map(|tag| name(tag, MAX_TAG_CHARS));
            Some(CommunityCard {
                community: community(card.server_name, card.space_id).filter(|_| listed)?,
                name: name(&card.name, MAX_NAME_CHARS),
                description: card
                    .description
                    .map(|description| text(&description, MAX_DESCRIPTION_CHARS))
                    .filter(|description| !description.trim().is_empty()),
                avatar: card.avatar.filter(|avatar| is_file(avatar)),
                category: card.category,
                tags: tags.filter(|tag| !tag.is_empty()).take(MAX_TAGS).collect(),
                language: card.lang,
                join_mode: card.join_mode,
                member_count: count(card.member_count),
                updated: Timestamp::said_by_server(card.updated_ts),
            })
        });
        Ok(DirectoryPage {
            items,
            next_cursor: self.next_cursor,
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Listing {
    state: String,
    reason: Option<String>,
    since_ts: Option<i64>,
    answered_ts: Option<i64>,
    removal: Option<Removed>,
    directory: Option<String>,
}

impl Wire<ListingStatus> for Listing {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<ListingStatus> {
        let refusal = match self.reason.as_deref() {
            Some("removed") => ListingRefusal::Removed,
            Some("server_rejected") => ListingRefusal::ServerRefused,
            Some("invite_only") => ListingRefusal::InviteOnly,
            _ => ListingRefusal::Other,
        };
        let state = match self.state.as_str() {
            "not_listed" => ListingState::NotListed,
            "no_answer" => ListingState::NoAnswer,
            "taken" => ListingState::Taken,
            "unreachable" => ListingState::Unreachable,
            "refused" => ListingState::Refused(refusal),
            _ => ListingState::Waiting,
        };
        let is_removed = state == ListingState::Refused(ListingRefusal::Removed);
        Ok(ListingStatus {
            state,
            since: self.since_ts.map(Timestamp::said_by_server),
            answered: self.answered_ts.map(Timestamp::said_by_server),
            removal: self.removal.filter(|_| is_removed).map(Into::into),
            directory: self.directory.filter(|name| is_server_name(name)),
        })
    }
}

#[derive(Deserialize)]
struct Usage {
    used_bytes: u64,
    limit_bytes: u64,
}

impl From<Usage> for api::Usage {
    fn from(usage: Usage) -> Self {
        Self {
            used: usage.used_bytes,
            limit: usage.limit_bytes,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Usages {
    account: Usage,
    community: Option<Usage>,
}

impl Wire<MediaUsage> for Usages {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<MediaUsage> {
        Ok(MediaUsage {
            account: self.account.into(),
            community: self.community.map(Into::into),
        })
    }
}

/// What a file is for, as C3 has it: `kind`, `community` and `channel_key`.
pub(crate) fn kind_of(used_for: &MediaUse) -> (&'static str, Option<&CommunityRef>, Option<&str>) {
    match used_for {
        MediaUse::Community(community, InCommunity::Channel(key)) => ("community", Some(community), Some(key)),
        MediaUse::Community(community, InCommunity::Picture) => ("community", Some(community), None),
        MediaUse::Community(community, InCommunity::MemberPicture) => ("member", Some(community), None),
        MediaUse::DirectChat => ("dm", None, None),
        MediaUse::Profile => ("profile", None, None),
    }
}

#[derive(Deserialize)]
pub(crate) struct Claim {
    claim_id: String,
    expires_ts: i64,
}

impl Wire<MediaClaim> for Claim {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<MediaClaim> {
        if self.claim_id.is_empty() || self.claim_id.len() > MAX_ID {
            return Err(answer.not_as_agreed("no name of a claim"));
        }
        Ok(MediaClaim {
            id: self.claim_id,
            valid_for: answer.time_until(self.expires_ts),
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Media {
    files: Vec<Value>,
    members: Vec<Value>,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct File {
    claim_id: String,
    mxc_uri: String,
    size: u64,
    user_id: UserId,
    ts: i64,
    kind: Option<String>,
    channel_key: Option<String>,
    event_id: Option<String>,
}

impl File {
    fn used_for(&self) -> Option<InCommunity> {
        match (self.kind.as_deref(), &self.channel_key) {
            // Servers that do not know `member` yet leave out `kind`.
            (None | Some("community"), Some(key)) => Some(InCommunity::Channel(key.clone())),
            (None | Some("community"), None) => Some(InCommunity::Picture),
            (Some("member"), None) => Some(InCommunity::MemberPicture),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct Member {
    user_id: UserId,
    used_bytes: u64,
}

impl Wire<CommunityMedia> for Media {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<CommunityMedia> {
        Ok(CommunityMedia {
            files: usable(self.files, |file: File| {
                let used_for = file.used_for()?;
                let uri = MediaUri::parse(&file.mxc_uri).filter(|uri| is_server_name(uri.server_name()))?;
                is_account(&file.user_id).then(|| CommunityFile {
                    claim_id: file.claim_id,
                    uri,
                    used_for,
                    size: file.size,
                    user_id: file.user_id,
                    uploaded: Timestamp::said_by_server(file.ts),
                    event_id: file.event_id.filter(|id| is_id(id, '$')).map(EventId::new),
                })
            }),
            members: usable(self.members, |member: Member| {
                is_account(&member.user_id).then_some(MemberUsage {
                    user_id: member.user_id,
                    used: member.used_bytes,
                })
            }),
            next_cursor: self.next_cursor,
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Reached {
    reachable: bool,
    last_success_ts: Option<i64>,
    last_failure_ts: Option<i64>,
}

impl Wire<Reachability> for Reached {
    fn check(self, answer: &Answer, _: &ServerAddress) -> Result<Reachability> {
        Ok(Reachability {
            reachable: self.reachable,
            last_success_ago: self.last_success_ts.map(|ts| answer.time_since(ts)),
            last_failure_ago: self.last_failure_ts.map(|ts| answer.time_since(ts)),
        })
    }
}
