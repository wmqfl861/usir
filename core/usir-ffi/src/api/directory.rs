// SPDX-License-Identifier: AGPL-3.0-only

//! [`DirectoryApi`]: Interest categories, and search by category, tag and keyword.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! The account's server forwards both to the community directory, from its
//! own address and without the account, and leaves out communities on
//! servers it does not deal with and communities it blocked. What the
//! directory shows is public: owners list their communities themselves,
//! and invite-only communities are never listed. A card's `community_id`
//! opens the community's preview and joins it
//! ([`crate::api::communities::CommunitiesApi`]).
//!
//! Errors besides those of every module (`USIR_CLIENT_*`):
//! `USIR_DIRECTORY_UNAVAILABLE` (`Unavailable`) when the directory cannot be
//! reached, and `M_LIMIT_EXCEEDED` (`RateLimited`) when the account searched
//! too often.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::{ServerApi, UsirError};

use crate::api::community::JoinMode;
use crate::core::Core;

/// The name of an interest category in one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryName {
    /// The language, a BCP 47 tag such as `zh-Hans` or `en`.
    pub lang: String,
    /// The name, at most 64 characters.
    pub name: String,
}

/// One interest category of the directory: a fixed list the project keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryCategory {
    /// The category's key, for searching and for a community's listing.
    pub key: String,
    /// The names: at least in `zh-Hans` and `en`.
    pub names: Vec<CategoryName>,
}

/// What to look for in the directory. Every field that is set narrows the
/// search; with none set, every listed community matches. Communities whose
/// name matches the keywords come first, then the larger ones, then the
/// recently updated ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryQuery {
    /// Keywords, at most 100 characters, matched against names,
    /// descriptions and tags. They go to the directory in the body of a
    /// request, never in an address that servers log.
    pub text: Option<String>,
    /// A category key of [`DirectoryApi::categories`].
    pub category: Option<String>,
    /// One tag, at most 32 characters.
    pub tag: Option<String>,
    /// The language of the communities, a BCP 47 tag.
    pub lang: Option<String>,
    /// Where to go on: `next_cursor` of the page before; `None` for the
    /// first page.
    pub cursor: Option<String>,
}

/// A listed community as the directory shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryCard {
    /// The community; opaque.
    pub community_id: String,
    /// The server it was created on.
    pub server_name: String,
    /// Its name, at most 64 characters.
    pub name: String,
    /// Its description, at most 1000 characters.
    pub description: Option<String>,
    /// Its picture, an `mxc://` URI.
    pub avatar: Option<String>,
    /// Its category key.
    pub category: String,
    /// One to five tags the owner chose.
    pub tags: Vec<String>,
    /// Its language, a BCP 47 tag.
    pub lang: String,
    /// How people join: [`JoinMode::Open`] or [`JoinMode::Approval`].
    pub join_mode: JoinMode,
    /// Joined members.
    pub member_count: u32,
    /// When the card last changed, milliseconds since the Unix epoch.
    pub updated_at_ms: i64,
}

/// One page of search results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryPage {
    /// The cards of this page. A page can hold fewer than the directory's
    /// page size, even none, because this account's server leaves some
    /// out.
    pub items: Vec<DirectoryCard>,
    /// Set while there is more: the `cursor` of the next query. The
    /// directory serves the first 1000 results at most.
    pub next_cursor: Option<String>,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct DirectoryApi {
    core: Arc<Core>,
}

impl DirectoryApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// The interest categories. The account's server keeps a copy that is
    /// at most an hour old and still answers with it while the directory
    /// cannot be reached.
    pub async fn categories(&self) -> Result<Vec<DirectoryCategory>, UsirError> {
        let request = |server: Arc<dyn ServerApi>| async move { server.directory_categories().await };
        let categories = self.core.ask_server(request).await?;
        Ok(categories.into_iter().map(Into::into).collect())
    }

    /// One page of the communities that match `query`. Keep asking with
    /// `next_cursor` while it is set.
    pub async fn search(&self, query: DirectoryQuery) -> Result<DirectoryPage, UsirError> {
        let request = |server: Arc<dyn ServerApi>| async move { server.search_directory(&query.into()).await };
        Ok(self.core.ask_server(request).await?.into())
    }
}
