// SPDX-License-Identifier: AGPL-3.0-only

//! What a [`FakeServer`] says about communities, their files, the directory
//! and other servers.
//!
//! Its own communities are rooms of its [`FakeMatrix`]: those that a test
//! makes there count as well as those of [`ServerApi::create_community`],
//! and the directory has those whose owner lists them. What is on other
//! servers, what else the directory has and which files there are, a test
//! says.

use std::collections::BTreeSet;

use usir_types::media::InCommunity;
use usir_types::server_api::{
    Closing, CommunityCard, CommunityFile, CommunityMedia, CommunityPreview, DirectoryCategory, DirectoryPage,
    DirectoryQuery, ListingState, ListingStatus, MediaUsage, MemberUsage, NewCommunity, Reachability, Usage,
};
use usir_types::{CommunityRef, EventId, JoinMode, MediaUri, ReportReason, RoomId};

use super::*;
use crate::matrix::KnownCommunity;

/// How many communities the directory gives in one page.
const DIRECTORY_PAGE: usize = 20;
/// How many files the server gives in one page.
const MEDIA_PAGE: usize = 100;

/// How long the server believes what it found out about another one.
const FRESH: Duration = MINUTE;

pub(super) struct Communities {
    /// The communities that came of requests, by the account and the ID of
    /// the request.
    created: HashMap<(UserId, String), RoomId>,
    /// Those of other servers; `None` for one that was dissolved.
    elsewhere: BTreeMap<CommunityRef, Option<CommunityPreview>>,
    /// The other servers that answer.
    answering: BTreeSet<String>,
    /// What the last try to reach each server gave.
    tried: BTreeMap<String, Tried>,
    blocked_servers: BTreeSet<String>,
    blocked_communities: BTreeSet<RoomId>,
    /// What the owners of the communities that the operator is closing are
    /// told.
    closings: BTreeMap<RoomId, Closing>,
    /// `None` while it does not answer.
    directory: Option<FakeDirectory>,
    /// What the directory made of communities, where a test says so.
    listings: BTreeMap<RoomId, ListingStatus>,
    /// The files of each community, by the names of their entries.
    files: BTreeMap<RoomId, BTreeMap<String, CommunityFile>>,
    /// How much the files of an account and of a community may take.
    file_limits: (u64, u64),
}

impl Default for Communities {
    fn default() -> Self {
        let names = [("zh-Hans", "学习"), ("en", "Learning")];
        let learning = DirectoryCategory {
            key: "learning".to_owned(),
            names: BTreeMap::from(names.map(|(language, name)| (language.to_owned(), name.to_owned()))),
        };
        Self {
            created: HashMap::new(),
            elsewhere: BTreeMap::new(),
            answering: BTreeSet::new(),
            tried: BTreeMap::new(),
            blocked_servers: BTreeSet::new(),
            blocked_communities: BTreeSet::new(),
            closings: BTreeMap::new(),
            directory: Some(FakeDirectory {
                categories: vec![learning],
                cards: Vec::new(),
            }),
            listings: BTreeMap::new(),
            files: BTreeMap::new(),
            file_limits: (2 << 30, 10 << 30),
        }
    }
}

/// A try to reach another server.
#[derive(Clone, Copy)]
struct Tried {
    at: Timestamp,
    reachable: bool,
    last_success: Option<Timestamp>,
    last_failure: Option<Timestamp>,
}

/// What the directory of communities has.
#[derive(Clone, Debug, Default)]
pub struct FakeDirectory {
    /// The interest categories.
    pub categories: Vec<DirectoryCategory>,
    /// The communities, in any order, besides those that the server lists
    /// there itself.
    pub cards: Vec<CommunityCard>,
}

impl FakeServer {
    /// Test control: what `community`, on another server, shows; `None` for
    /// one that was dissolved. That server can be reached from now on.
    pub fn add_community_elsewhere(&self, community: &CommunityRef, preview: Option<CommunityPreview>) {
        let mut state = self.lock();
        let known = &mut state.communities;
        known.answering.insert(community.server_name.clone());
        known.elsewhere.insert(community.clone(), preview);
    }

    /// Test control: whether this server can reach the one called
    /// `server_name`. It cannot reach one that no test said anything about.
    pub fn set_server_answers(&self, server_name: &str, answers: bool) {
        let answering = &mut self.lock().communities.answering;
        match answers {
            true => answering.insert(server_name.to_owned()),
            false => answering.remove(server_name),
        };
    }

    /// Test control: this server deals with `server_name` and what is there
    /// no more.
    pub fn block_server(&self, server_name: &str) {
        self.lock().communities.blocked_servers.insert(server_name.to_owned());
    }

    /// Test control: this server does not let its accounts into the
    /// community of another server whose space is `space`.
    pub fn block_community(&self, space: &RoomId) {
        self.lock().communities.blocked_communities.insert(space.clone());
    }

    /// Test control: the operator of this server closes its community whose
    /// space is `space`, for it to be dissolved at `dissolves`; `None` takes
    /// that back. The owner is not told why, but with [`Self::tell_owner`].
    pub fn close_community(&self, space: &RoomId, dissolves: Option<Timestamp>) -> Result<()> {
        self.matrix.close_community(space, dissolves)?;
        let since = self.matrix.clock().now();
        let closings = &mut self.lock().communities.closings;
        match dissolves {
            // Another time to dissolve it does not begin it anew.
            Some(_) => {
                closings.entry(space.clone()).or_insert(Closing {
                    since,
                    reason: None,
                    message: None,
                });
            }
            None => {
                closings.remove(space);
            }
        }
        Ok(())
    }

    /// Test control: what the operator tells the owner of the community that
    /// they are closing, whose space is `space`.
    ///
    /// # Panics
    ///
    /// Panics when nobody is closing it.
    pub fn tell_owner(&self, space: &RoomId, reason: Option<ReportReason>, message: Option<&str>) {
        let mut state = self.lock();
        let closing = state.communities.closings.get_mut(space);
        let closing = closing.expect("a community that is being closed");
        (closing.reason, closing.message) = (reason, message.map(str::to_owned));
    }

    /// Test control: what the directory has; `None` when it does not answer.
    /// At the start it has one category and no community.
    pub fn set_directory(&self, directory: Option<FakeDirectory>) {
        self.lock().communities.directory = directory;
    }

    /// Test control: what the directory made of the community whose space is
    /// `space`. With `None`, as at the start, it has taken every community
    /// that is listed at once, or gives no answer if it never does.
    pub fn set_listing_status(&self, space: &RoomId, status: Option<ListingStatus>) {
        let listings = &mut self.lock().communities.listings;
        match status {
            Some(status) => listings.insert(space.clone(), status),
            None => listings.remove(space),
        };
    }

    /// Test control: `file` is one of the files of the community whose space
    /// is `space`.
    pub fn add_file(&self, space: &RoomId, file: CommunityFile) {
        let mut state = self.lock();
        let files = state.communities.files.entry(space.clone()).or_default();
        files.insert(file.claim_id.clone(), file);
    }

    /// Test control: how many bytes the files of each account and of each
    /// community may take.
    pub fn set_file_limits(&self, account: u64, community: u64) {
        self.lock().communities.file_limits = (account, community);
    }
}

impl Communities {
    /// Fails when the server does not deal with the community, which is on
    /// another one.
    fn check_not_blocked(&self, community: &CommunityRef) -> Result<()> {
        if self.is_blocked(&community.server_name) {
            return Err(refused(USIR_GOVERNANCE_SERVER_BLOCKED, json!({})));
        }
        match self.blocked_communities.contains(&community.space_id) {
            true => Err(refused(USIR_GOVERNANCE_COMMUNITY_BLOCKED, json!({}))),
            false => Ok(()),
        }
    }

    /// Whether the server does not deal with the one called `server_name`.
    pub(super) fn is_blocked(&self, server_name: &str) -> bool {
        self.blocked_servers.contains(server_name)
    }

    /// Tries to reach `server_name`, unless it did a short while ago.
    fn reach(&mut self, server_name: &str, now: Timestamp) -> Tried {
        let last = self.tried.get(server_name).copied();
        if let Some(last) = last.filter(|last| now.saturating_duration_since(last.at) < FRESH) {
            return last;
        }
        let reachable = self.answering.contains(server_name);
        let tried = Tried {
            at: now,
            reachable,
            last_success: reachable.then_some(now).or(last.and_then(|last| last.last_success)),
            last_failure: (!reachable).then_some(now).or(last.and_then(|last| last.last_failure)),
        };
        self.tried.insert(server_name.to_owned(), tried);
        tried
    }
}

/// `text` as far as C3 allows, `max` characters.
pub(super) fn is_text(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.contains('\0')
}

pub(super) fn is_server_name(name: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-:[]".contains(&b);
    !name.is_empty() && name.len() <= 255 && name.bytes().all(allowed)
}

pub(super) fn is_room(id: &RoomId) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._~+/=:-".contains(&b);
    let rest = id.as_str().strip_prefix('!').filter(|rest| !rest.is_empty());
    rest.is_some_and(|rest| rest.len() < 255 && rest.bytes().all(allowed))
}

fn limit_exceeded(limit: &str, max: u32) -> UsirError {
    refused(USIR_COMMUNITY_LIMIT_EXCEEDED, json!({ "limit": limit, "max": max }))
}

fn preview_of(community: KnownCommunity, max_members: Option<u32>) -> CommunityPreview {
    let asks = community.join_mode == JoinMode::Approval;
    CommunityPreview {
        name: community.name,
        avatar: community.avatar,
        member_count: community.members.len() as u32,
        max_members,
        join_question: community.join_question.filter(|_| asks),
        join_mode: community.join_mode,
        dissolves: community.dissolves,
    }
}

/// Whether `card` is one of those that `query` looks for: all that it names
/// has to match.
fn matches(card: &CommunityCard, query: &DirectoryQuery) -> bool {
    let has = |text: &str, words: &str| text.to_lowercase().contains(words);
    let words = |text: &String| {
        let words = text.trim().to_lowercase();
        let described = card
            .description
            .as_ref()
            .is_some_and(|description| has(description, &words));
        has(&card.name, &words) || described || card.tags.iter().any(|tag| has(tag, &words))
    };
    let tagged = |tag: &String| {
        card.tags
            .iter()
            .any(|own| own.to_lowercase() == tag.trim().to_lowercase())
    };
    let speaks = |language: &String| {
        let rest = card.language.strip_prefix(language.as_str());
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    };
    query.text.as_ref().is_none_or(words)
        && query
            .category
            .as_ref()
            .is_none_or(|category| card.category == *category)
        && query.tag.as_ref().is_none_or(tagged)
        && query.language.as_ref().is_none_or(speaks)
}

impl FakeServerApi {
    /// How many communities `user` owns on this server.
    pub(super) fn owned_communities(&self, state: &State, user: &UserId) -> i64 {
        let communities = self.server.matrix.communities_of(user);
        let made = communities.iter().filter(|community| community.owner == *user).count();
        made as i64 + state.accounts.get(user).map_or(0, |account| account.owned_communities)
    }

    pub(super) fn preview(&self, community: &CommunityRef) -> Result<CommunityPreview> {
        self.as_account(|state, _, _, _| {
            if !is_server_name(&community.server_name) || !is_room(&community.space_id) {
                return Err(invalid_param());
            }
            let not_found = || refused(USIR_COMMUNITY_NOT_FOUND, json!({}));
            let dissolved = || refused(USIR_COMMUNITY_DISSOLVED, json!({}));
            if community.server_name == self.server_name() {
                let known = self
                    .server
                    .matrix
                    .community(&community.space_id)
                    .ok_or_else(not_found)?;
                return match known.dissolved {
                    true => Err(dissolved()),
                    false => Ok(preview_of(known, state.info.limits.members)),
                };
            }
            let communities = &state.communities;
            communities.check_not_blocked(community)?;
            if !communities.answering.contains(&community.server_name) {
                return Err(refused(USIR_COMMUNITY_REMOTE_UNREACHABLE, json!({})));
            }
            let there = communities.elsewhere.get(community).ok_or_else(not_found)?;
            there.clone().ok_or_else(dissolved)
        })
    }

    pub(super) fn create(&self, new: &NewCommunity, request_id: &str) -> Result<CommunityRef> {
        self.as_account(|state, _, user, _| {
            let visible = |id: &str| (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_graphic());
            let described = new
                .description
                .as_ref()
                .is_none_or(|description| is_text(description, 1000));
            let named = !new.name.is_empty() && is_text(&new.name, 64);
            if !named || !described || !visible(request_id) || new.retention_days == Some(0) {
                return Err(invalid_param());
            }
            let created = |space_id: RoomId| CommunityRef {
                server_name: self.server_name(),
                space_id,
            };
            let request = (user.clone(), request_id.to_owned());
            if let Some(space) = state.communities.created.get(&request) {
                return Ok(created(space.clone()));
            }
            let (retention, limits) = (state.info.retention, state.info.limits);
            let days = new.retention_days.or(retention.community_days_default).unwrap_or(90);
            let most = retention.community_days_max.unwrap_or(u32::MAX);
            if days < retention.community_days_min.unwrap_or(1) || days > most {
                return Err(limit_exceeded("retention_days", most));
            }
            state.require_good_standing(user)?;
            let full = |has: i64, limit: Option<u32>| limit.filter(|max| has >= i64::from(*max));
            if let Some(max) = full(self.owned_communities(state, user), limits.owned_communities) {
                return Err(limit_exceeded("owned_communities", max));
            }
            let joined = self.server.matrix.communities_of(user).len() as i64;
            if let Some(max) = full(joined, limits.joined_communities) {
                return Err(limit_exceeded("joined_communities", max));
            }
            let space = self.server.matrix.create_community(user, new, days)?;
            state.communities.created.insert(request, space.clone());
            Ok(created(space))
        })
    }

    /// The directory, unless the server has none or it does not answer.
    fn directory(state: &State) -> Result<&FakeDirectory> {
        let directory = state.communities.directory.as_ref().filter(|_| state.info.directory);
        directory.ok_or_else(|| refused(USIR_DIRECTORY_UNAVAILABLE, json!({})))
    }

    pub(super) fn categories(&self) -> Result<Vec<DirectoryCategory>> {
        self.as_account(|state, _, _, _| Ok(Self::directory(state)?.categories.clone()))
    }

    pub(super) fn search(&self, query: &DirectoryQuery) -> Result<DirectoryPage> {
        self.as_account(|state, _, _, _| {
            let fits = |text: &Option<String>, max: usize| text.as_ref().is_none_or(|text| is_text(text, max));
            // The cursor of the fake is the number of what came before.
            let start: Option<usize> = query.cursor.as_ref().map_or(Some(0), |cursor| cursor.parse().ok());
            let Some(start) = start.filter(|_| fits(&query.text, 100) && fits(&query.tag, 32)) else {
                return Err(invalid_param());
            };
            let of_this_server = self.server.matrix.listed_communities();
            let cards = Self::directory(state)?.cards.iter().chain(&of_this_server);
            let mut found: Vec<_> = cards.filter(|card| matches(card, query)).collect();
            let named = |card: &CommunityCard| {
                let words = query.text.as_ref().map(|text| text.trim().to_lowercase());
                words.is_some_and(|words| card.name.to_lowercase().contains(&words))
            };
            found.sort_by_key(|card| {
                let (members, updated) = (card.member_count, card.updated.as_millis());
                (!named(card), u32::MAX - members, -updated, card.community.clone())
            });
            let next = start + DIRECTORY_PAGE;
            let page = found.iter().skip(start).take(DIRECTORY_PAGE);
            // The server takes out what it does not deal with after the
            // directory has made the page.
            let dealt_with = |card: &&CommunityCard| state.communities.check_not_blocked(&card.community).is_ok();
            Ok(DirectoryPage {
                items: page.copied().filter(dealt_with).cloned().collect(),
                next_cursor: (found.len() > next).then(|| next.to_string()),
            })
        })
    }

    pub(super) fn listing(&self, space: &RoomId) -> Result<ListingStatus> {
        self.as_account(|state, _, user, _| {
            if !is_room(space) {
                return Err(UsirError::invalid_input("not the ID of a space"));
            }
            if !state.info.directory {
                return Err(refused(USIR_DIRECTORY_UNAVAILABLE, json!({})));
            }
            let known = self.server.matrix.community(space);
            if known.is_none_or(|known| known.owner != *user) {
                return Err(answer(403, M_FORBIDDEN, json!({})));
            }
            if let Some(told) = state.communities.listings.get(space) {
                return Ok(*told);
            }
            let mut cards = self.server.matrix.listed_communities().into_iter();
            let card = cards.find(|card| card.community.space_id == *space);
            let since = card.map(|card| card.updated);
            let answers = state.communities.directory.is_some();
            Ok(ListingStatus {
                state: match since {
                    None => ListingState::NotListed,
                    Some(_) if answers => ListingState::Taken,
                    Some(_) => ListingState::NoAnswer,
                },
                since,
                answered: since.filter(|_| answers),
            })
        })
    }

    pub(super) fn told(&self, space: &RoomId) -> Result<Option<Closing>> {
        self.as_account(|state, _, user, _| {
            if !is_room(space) {
                return Err(UsirError::invalid_input("not the ID of a space"));
            }
            let known = self.server.matrix.community(space);
            let owned = known.is_some_and(|known| known.owner == *user && !known.dissolved);
            Ok(state.communities.closings.get(space).filter(|_| owned).cloned())
        })
    }

    pub(super) fn usage(&self, community: Option<&CommunityRef>) -> Result<MediaUsage> {
        self.as_account(|state, _, user, _| {
            if community.is_some_and(|community| !is_room(&community.space_id)) {
                return Err(invalid_param());
            }
            let (account, of_one) = state.communities.file_limits;
            let files = &state.communities.files;
            let own = files
                .values()
                .flat_map(BTreeMap::values)
                .filter(|file| file.user_id == *user);
            Ok(MediaUsage {
                account: Usage {
                    used: own.map(|file| file.size).sum(),
                    limit: account,
                },
                community: community.map(|community| Usage {
                    used: files
                        .get(&community.space_id)
                        .map_or(0, |files| files.values().map(|file| file.size).sum()),
                    limit: of_one,
                }),
            })
        })
    }

    pub(super) fn media(&self, community: &CommunityRef, cursor: Option<&str>) -> Result<CommunityMedia> {
        self.as_account(|state, _, user, _| {
            if !is_room(&community.space_id) {
                return Err(invalid_param());
            }
            let known = self.server.matrix.community(&community.space_id);
            let manages = known.is_some_and(|known| {
                known.members.contains(user) && (known.owner == *user || known.admins.contains(user))
            });
            if !manages {
                return Err(answer(403, M_FORBIDDEN, json!({})));
            }
            let none = BTreeMap::new();
            let files = state.communities.files.get(&community.space_id).unwrap_or(&none);
            let mut members: BTreeMap<UserId, u64> = BTreeMap::new();
            for file in files.values() {
                *members.entry(file.user_id.clone()).or_default() += file.size;
            }
            let mut rest = files
                .iter()
                .filter(|(id, _)| cursor.is_none_or(|cursor| id.as_str() > cursor));
            let page: Vec<CommunityFile> = rest.by_ref().take(MEDIA_PAGE).map(|(_, file)| file.clone()).collect();
            let last = page.last().map(|file| file.claim_id.clone());
            Ok(CommunityMedia {
                next_cursor: rest.next().and(last),
                files: page,
                members: members
                    .into_iter()
                    .map(|(user_id, used)| MemberUsage { user_id, used })
                    .collect(),
            })
        })
    }

    pub(super) fn reachability(&self, server_name: &str) -> Result<Reachability> {
        self.as_account(|state, now, _, _| {
            if !is_server_name(server_name) {
                return Err(UsirError::invalid_input("not the name of a server"));
            }
            if server_name == self.server_name() {
                return Ok(Reachability {
                    reachable: true,
                    last_success_ago: Some(Duration::ZERO),
                    last_failure_ago: None,
                });
            }
            let communities = &mut state.communities;
            if communities.blocked_servers.contains(server_name) {
                return Err(refused(USIR_GOVERNANCE_SERVER_BLOCKED, json!({})));
            }
            let tried = communities.reach(server_name, now);
            let ago = |then: Timestamp| now.saturating_duration_since(then);
            Ok(Reachability {
                reachable: tried.reachable,
                last_success_ago: tried.last_success.map(ago),
                last_failure_ago: tried.last_failure.map(ago),
            })
        })
    }
}

/// A file of `user` with `size` bytes, for [`FakeServer::add_file`]:
/// `name` tells it from the others of the community, and gives the order of
/// the list. It is in the channel `channel_key` with a message.
///
/// # Panics
///
/// Panics when `name` cannot be in the address of a file.
pub fn file_of(user: &UserId, name: &str, channel_key: &str, size: u64, uploaded: Timestamp) -> CommunityFile {
    CommunityFile {
        claim_id: name.to_owned(),
        uri: MediaUri::parse(&format!("mxc://{}/{name}", user.server_name().unwrap_or("a.server")))
            .expect("the address of a file"),
        used_for: InCommunity::Channel(channel_key.to_owned()),
        size,
        user_id: user.clone(),
        uploaded,
        event_id: Some(EventId::new(format!("${name}"))),
    }
}
