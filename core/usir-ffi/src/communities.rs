// SPDX-License-Identifier: AGPL-3.0-only

//! What the account's server says about communities, as C1 shows it
//! ([`crate::api::communities`], [`crate::api::directory`]).

use usir_types::{CommunityRef, JoinMode, UsirError, server_api};

use crate::api::{communities, community, directory};

/// The community that the app names by `id`, which it has from the core.
pub(crate) fn named(id: &str) -> Result<CommunityRef, UsirError> {
    CommunityRef::from_id(id).ok_or_else(|| UsirError::invalid_input("not the ID of a community"))
}

/// What `community` shows to somebody who is not in it.
pub(crate) fn preview(community: &CommunityRef, shown: server_api::CommunityPreview) -> communities::CommunityPreview {
    communities::CommunityPreview {
        community_id: community.id(),
        server_name: community.server_name.clone(),
        name: shown.name,
        avatar: shown.avatar,
        member_count: shown.member_count,
        max_members: shown.max_members,
        join_mode: shown.join_mode.into(),
        join_question: shown.join_question,
    }
}

impl From<JoinMode> for community::JoinMode {
    fn from(mode: JoinMode) -> Self {
        match mode {
            JoinMode::Open => Self::Open,
            JoinMode::Approval => Self::Approval,
            JoinMode::Invite => Self::Invite,
        }
    }
}

impl From<server_api::DirectoryCategory> for directory::DirectoryCategory {
    fn from(category: server_api::DirectoryCategory) -> Self {
        let names = category.names.into_iter();
        Self {
            key: category.key,
            names: names
                .map(|(lang, name)| directory::CategoryName { lang, name })
                .collect(),
        }
    }
}

impl From<directory::DirectoryQuery> for server_api::DirectoryQuery {
    fn from(query: directory::DirectoryQuery) -> Self {
        Self {
            text: query.text,
            category: query.category,
            tag: query.tag,
            language: query.lang,
            cursor: query.cursor,
        }
    }
}

impl From<server_api::DirectoryPage> for directory::DirectoryPage {
    fn from(page: server_api::DirectoryPage) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            next_cursor: page.next_cursor,
        }
    }
}

impl From<server_api::CommunityCard> for directory::DirectoryCard {
    fn from(card: server_api::CommunityCard) -> Self {
        Self {
            community_id: card.community.id(),
            server_name: card.community.server_name,
            name: card.name,
            description: card.description,
            avatar: card.avatar,
            category: card.category,
            tags: card.tags,
            lang: card.language,
            join_mode: card.join_mode.into(),
            member_count: card.member_count,
            updated_at_ms: card.updated.as_millis(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use usir_testkit::server_api::FakeDirectory;
    use usir_types::error_codes::{
        USIR_COMMUNITY_DISSOLVED, USIR_COMMUNITY_NOT_FOUND, USIR_COMMUNITY_REMOTE_UNREACHABLE,
        USIR_DIRECTORY_UNAVAILABLE,
    };
    use usir_types::{ErrorKind, RoomId, Timestamp};

    use super::*;
    use crate::api::app::{SessionPhase, SessionReason};
    use crate::api::communities::CommunitiesApi;
    use crate::api::directory::DirectoryApi;
    use crate::session::tests::{Phone, World, state};

    const ELSEWHERE: &str = "other.usir.test";

    fn elsewhere(space: &str) -> CommunityRef {
        CommunityRef {
            server_name: ELSEWHERE.to_owned(),
            space_id: RoomId::new(space),
        }
    }

    fn query() -> directory::DirectoryQuery {
        directory::DirectoryQuery {
            text: None,
            category: None,
            tag: None,
            lang: None,
            cursor: None,
        }
    }

    async fn logged_in(world: &World) -> Phone {
        let phone = world.phone().await;
        phone.log_in(world, "alice@mail.test").await;
        phone
    }

    #[tokio::test]
    async fn a_community_shows_itself_before_the_account_joins() {
        let world = World::new();
        let phone = logged_in(&world).await;
        let api = CommunitiesApi::new(phone.core.clone());
        let (book, gone) = (elsewhere("!book"), elsewhere("!gone"));
        let shown = server_api::CommunityPreview {
            name: "读书会".to_owned(),
            avatar: Some("mxc://other.usir.test/book".to_owned()),
            member_count: 7,
            max_members: Some(500),
            join_mode: JoinMode::Approval,
            join_question: Some("为什么想加入？".to_owned()),
        };
        world.server.add_community_elsewhere(&book, Some(shown));
        world.server.add_community_elsewhere(&gone, None);
        let expected = communities::CommunityPreview {
            community_id: "other.usir.test/!book".to_owned(),
            server_name: ELSEWHERE.to_owned(),
            name: "读书会".to_owned(),
            avatar: Some("mxc://other.usir.test/book".to_owned()),
            member_count: 7,
            max_members: Some(500),
            join_mode: community::JoinMode::Approval,
            join_question: Some("为什么想加入？".to_owned()),
        };
        assert_eq!(api.preview_community(book.id()).await.unwrap(), expected);

        let refusal = async |id: String| {
            let error = api.preview_community(id).await.unwrap_err();
            (error.kind, error.code)
        };
        let not_found = |code: &str| (ErrorKind::NotFound, code.to_owned());
        assert_eq!(refusal(gone.id()).await, not_found(USIR_COMMUNITY_DISSOLVED));
        assert_eq!(
            refusal(elsewhere("!none").id()).await,
            not_found(USIR_COMMUNITY_NOT_FOUND)
        );
        world.server.set_server_answers(ELSEWHERE, false);
        let unreachable = (ErrorKind::Unavailable, USIR_COMMUNITY_REMOTE_UNREACHABLE.to_owned());
        assert_eq!(refusal(book.id()).await, unreachable);
        assert_eq!(refusal("读书会".to_owned()).await.0, ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn the_directory_answers_with_what_it_has() {
        let world = World::new();
        let phone = logged_in(&world).await;
        let api = DirectoryApi::new(phone.core.clone());
        let card = |number: u32, language: &str| server_api::CommunityCard {
            community: elsewhere(&format!("!book{number}")),
            name: format!("读书会 {number}"),
            description: Some("每周一本".to_owned()),
            avatar: Some("mxc://other.usir.test/book".to_owned()),
            category: "learning".to_owned(),
            tags: vec!["推理".to_owned(), format!("第 {number} 组")],
            language: language.to_owned(),
            join_mode: JoinMode::Open,
            member_count: 100 - number,
            updated: Timestamp::from_millis(1_700_000_000_000),
        };
        let names = [("en", "Learning"), ("zh-Hans", "学习")];
        let category = server_api::DirectoryCategory {
            key: "learning".to_owned(),
            names: BTreeMap::from(names.map(|(lang, name)| (lang.to_owned(), name.to_owned()))),
        };
        world.server.set_directory(Some(FakeDirectory {
            categories: vec![category],
            cards: (0..25)
                .map(|number| card(number, "zh-Hans"))
                .chain([card(25, "en")])
                .collect(),
        }));
        let categories = api.categories().await.unwrap();
        let names = names.map(|(lang, name)| directory::CategoryName {
            lang: lang.to_owned(),
            name: name.to_owned(),
        });
        let learning = directory::DirectoryCategory {
            key: "learning".to_owned(),
            names: names.to_vec(),
        };
        assert_eq!(categories, [learning]);

        // The largest first, a page at a time.
        let first = api.search(query()).await.unwrap();
        let shown = directory::DirectoryCard {
            community_id: "other.usir.test/!book0".to_owned(),
            server_name: ELSEWHERE.to_owned(),
            name: "读书会 0".to_owned(),
            description: Some("每周一本".to_owned()),
            avatar: Some("mxc://other.usir.test/book".to_owned()),
            category: "learning".to_owned(),
            tags: vec!["推理".to_owned(), "第 0 组".to_owned()],
            lang: "zh-Hans".to_owned(),
            join_mode: community::JoinMode::Open,
            member_count: 100,
            updated_at_ms: 1_700_000_000_000,
        };
        assert_eq!((first.items.len(), &first.items[0]), (20, &shown));
        let cursor = first.next_cursor;
        let rest = api
            .search(directory::DirectoryQuery { cursor, ..query() })
            .await
            .unwrap();
        assert_eq!((rest.items.len(), rest.next_cursor), (6, None));

        // Everything that the app asks for narrows the search.
        let some = |text: &str| Some(text.to_owned());
        for (narrowed, found) in [
            (
                directory::DirectoryQuery {
                    text: some("读书会 7"),
                    ..query()
                },
                1,
            ),
            (
                directory::DirectoryQuery {
                    tag: some("第 7 组"),
                    ..query()
                },
                1,
            ),
            (
                directory::DirectoryQuery {
                    lang: some("en"),
                    ..query()
                },
                1,
            ),
            (
                directory::DirectoryQuery {
                    category: some("music"),
                    ..query()
                },
                0,
            ),
        ] {
            let page = api.search(narrowed.clone()).await.unwrap();
            assert_eq!(page.items.len(), found, "{narrowed:?}");
        }

        world.server.set_directory(None);
        for error in [
            api.categories().await.unwrap_err(),
            api.search(query()).await.unwrap_err(),
        ] {
            assert_eq!(
                (error.kind, error.code.as_str()),
                (ErrorKind::Unavailable, USIR_DIRECTORY_UNAVAILABLE)
            );
        }
    }

    /// Only a login can ask, and one that the server ended is over here too.
    #[tokio::test]
    async fn without_a_login_there_is_nobody_to_ask() {
        let world = World::new();
        let old = world.phone().await;
        let api = DirectoryApi::new(old.core.clone());
        assert_eq!(api.categories().await.unwrap_err(), UsirError::no_session());
        let (_, user) = old.log_in(&world, "alice@mail.test").await;
        api.categories().await.unwrap();

        // In the background it does not sync: only the answer can tell it.
        old.core.set_foreground(false);
        let new = logged_in(&world).await;
        new.auth.complete_takeover().await.unwrap();
        assert!(api.categories().await.unwrap_err().is_login_over());
        let gone = Some(SessionReason::DeviceGone);
        old.hears(state(SessionPhase::ReadOnly, user.as_deref(), gone)).await;
        assert_eq!(api.categories().await.unwrap_err(), UsirError::no_session());
    }
}
