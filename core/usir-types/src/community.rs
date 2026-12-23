// SPDX-License-Identifier: AGPL-3.0-only

//! What names a community and says how people join it, wherever the modules
//! hand communities to each other.

use serde::{Deserialize, Serialize};

use crate::RoomId;

/// A community: the server it was created on and the room ID of its space.
/// Room IDs of room version 12 carry no server name, so the space alone does
/// not say where to ask for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CommunityRef {
    /// The community's server.
    pub server_name: String,
    /// Its space.
    pub space_id: RoomId,
}

impl CommunityRef {
    /// The community as the one string by which C1 names it (its
    /// `community_id`): `<server name>/<space ID>`.
    pub fn id(&self) -> String {
        format!("{}/{}", self.server_name, self.space_id)
    }

    /// The community that [`Self::id`] gave `id` for; `None` if it cannot
    /// be one. A server name has no slash, a room ID may have one.
    pub fn from_id(id: &str) -> Option<Self> {
        let (server_name, space_id) = id.split_once('/')?;
        let valid = !server_name.is_empty() && space_id.starts_with('!') && space_id.len() > 1;
        valid.then(|| Self {
            server_name: server_name.to_owned(),
            space_id: RoomId::new(space_id),
        })
    }
}

/// How people join a community (`join_mode` in C3 and C4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinMode {
    /// Anyone may join: the space's join rule is `public`.
    Open,
    /// Applicants knock and an admin approves; the channels are encrypted.
    Approval,
    /// Only invited people join; the channels are encrypted.
    Invite,
}

impl JoinMode {
    /// Whether the community's channels are end-to-end encrypted.
    pub fn encrypted(self) -> bool {
        !matches!(self, Self::Open)
    }

    /// The name in C3 and C4.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Approval => "approval",
            Self::Invite => "invite",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_community_is_one_string_for_the_app() {
        for (server_name, space_id) in [
            ("hs1.usir.test", "!space:hs1.usir.test"),
            ("hs1.usir.test:8448", "!aB-_c"),
            ("[::1]:8448", "!a/b"),
        ] {
            let community = CommunityRef {
                server_name: server_name.to_owned(),
                space_id: RoomId::new(space_id),
            };
            assert_eq!(community.id(), format!("{server_name}/{space_id}"));
            assert_eq!(CommunityRef::from_id(&community.id()), Some(community));
        }
        for id in [
            "",
            "/",
            "hs1.usir.test",
            "/!space",
            "hs1.usir.test/",
            "hs1.usir.test/!",
            "a/#b",
        ] {
            assert_eq!(CommunityRef::from_id(id), None, "{id:?}");
        }
    }

    #[test]
    fn join_modes_have_the_names_of_the_contracts() {
        for mode in [JoinMode::Open, JoinMode::Approval, JoinMode::Invite] {
            assert_eq!(serde_json::to_value(mode).unwrap(), json!(mode.as_str()));
            assert_eq!(mode.encrypted(), mode != JoinMode::Open);
        }
    }
}
