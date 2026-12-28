// SPDX-License-Identifier: AGPL-3.0-only

//! What waits for the user, as the app lists it
//! ([`crate::api::app::UsirApp::notices`]).

use std::cmp::Reverse;

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_core::online::{changes_only, together};

use crate::api::app::Notice;
use crate::core::Core;
use crate::{chats, communities};

/// The notices of the private chats and of the communities.
pub(crate) fn notices(core: &Core) -> BoxStream<'static, Vec<Notice>> {
    let both = together(chats::notices(core), communities::notices::notices(core));
    let lists = both.map(|(of_chats, of_communities)| latest_first(of_chats, of_communities));
    changes_only(lists.boxed())
}

/// Both in one list.
fn latest_first(mut all: Vec<Notice>, others: Vec<Notice>) -> Vec<Notice> {
    all.extend(others);
    all.sort_by_key(|notice| Reverse(notice.created_at_ms));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app::NoticeKind;

    #[test]
    fn the_latest_notices_come_first() {
        let list = |notices: [(&str, i64); 2]| -> Vec<Notice> {
            let notice = |(id, created_at_ms): (&str, i64)| Notice {
                id: id.to_owned(),
                kind: NoticeKind::DmRequest,
                subject_id: String::new(),
                created_at_ms,
            };
            notices.map(notice).into()
        };
        let of_communities = list([("latest", 4), ("third", 2)]);
        let all = latest_first(list([("second", 3), ("oldest", 1)]), of_communities);
        let ids: Vec<&str> = all.iter().map(|notice| notice.id.as_str()).collect();
        assert_eq!(ids, ["latest", "second", "third", "oldest"]);
    }
}
