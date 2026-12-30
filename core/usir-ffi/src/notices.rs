// SPDX-License-Identifier: AGPL-3.0-only

//! What waits for the user, as the app lists it
//! ([`crate::api::app::UsirApp::notices`]).

use std::cmp::Reverse;

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_core::online::{changes_only, together};

use crate::api::app::Notice;
use crate::core::Core;
use crate::{chats, communities, reports};

/// The notices of the private chats and of the communities, and about what the
/// user reported to operators.
pub(crate) fn notices(core: &Core) -> BoxStream<'static, Vec<Notice>> {
    let of_communities = together(communities::notices::notices(core), reports::notices(core));
    let all = together(chats::notices(core), of_communities);
    let lists =
        all.map(|(of_chats, (of_communities, of_reports))| latest_first([of_chats, of_communities, of_reports]));
    changes_only(lists.boxed())
}

/// All in one list.
fn latest_first(lists: [Vec<Notice>; 3]) -> Vec<Notice> {
    let mut all = lists.concat();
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
        let of_chats = list([("third", 4), ("oldest", 1)]);
        let of_communities = list([("latest", 6), ("fourth", 3)]);
        let all = latest_first([of_chats, of_communities, list([("second", 5), ("fifth", 2)])]);
        let ids: Vec<&str> = all.iter().map(|notice| notice.id.as_str()).collect();
        assert_eq!(ids, ["latest", "second", "third", "fourth", "fifth", "oldest"]);
    }
}
