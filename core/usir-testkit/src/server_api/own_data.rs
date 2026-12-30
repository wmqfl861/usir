// SPDX-License-Identifier: AGPL-3.0-only

//! The copy that an account gets of what a [`FakeServer`] keeps about it: who
//! it is, its rooms, and what it said where the server can read it.

use usir_types::server_api::OwnDataPage;

use super::*;

/// How many messages a page has: so few that a copy soon has several.
const MESSAGES_PER_PAGE: usize = 2;

impl FakeServerApi {
    pub(super) fn copy(&self, cursor: Option<&str>) -> Result<OwnDataPage> {
        self.as_account(|_, now, user, _| {
            let Some(cursor) = cursor else {
                let rooms = self.server.matrix.rooms_of(user).into_iter();
                let rooms: Vec<_> = rooms
                    .map(|(room, membership)| json!({ "room_id": room, "membership": membership }))
                    .collect();
                let about = [
                    ("user_id", json!(user)),
                    ("as_of_ts", json!(now)),
                    ("rooms", json!(rooms)),
                ];
                return Ok(page(about, Some(0)));
            };
            let from: usize = cursor.parse().map_err(|_| invalid_param())?;
            let said = self.server.matrix.said_by(user);
            let next = from.saturating_add(MESSAGES_PER_PAGE);
            let messages: Vec<_> = said.iter().skip(from).take(MESSAGES_PER_PAGE).collect();
            Ok(page(
                [("messages", json!(messages))],
                (next < said.len()).then_some(next),
            ))
        })
    }
}

fn page<const N: usize>(sections: [(&str, Value); N], next: Option<usize>) -> OwnDataPage {
    OwnDataPage {
        sections: sections
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
        next_cursor: next.map(|next| next.to_string()),
    }
}
