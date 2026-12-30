// SPDX-License-Identifier: AGPL-3.0-only

//! Takes the place of the app where there is none: in tests, and in debug
//! builds on an emulator (`tests/e2e/wp9/android_notice.sh`). It leaves on the
//! phone what the app would: a login, a chat and a channel of a community.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use usir_community::view::SpaceState;
use usir_community::{ChannelKind, ChannelSpec, FileUploaders, Settings, Status};
use usir_core::OsRng;
use usir_core::account::kept_login;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_store::SqlArchive;
use usir_types::archive::{ConversationKind, ConversationRecord, Mutation};
use usir_types::{
    Archive, ConversationId, JoinMode, MatrixGateway, Result, RoomId, SecretBytes, SecretStore, Timestamp, UsirError,
};

use crate::entry::run;
use crate::webpush::PushKeys;

/// The account that is logged in.
pub(crate) const USER: &str = "@anna:a.usir.test";
/// Its device, which this phone is.
pub(crate) const DEVICE: &str = "STANDIN";
/// The room of the chat with [`PEER`].
pub(crate) const CHAT: &str = "!chat:a.usir.test";
pub(crate) const PEER: &str = "@bob:b.usir.test";
/// The room of a channel of the community in [`SPACE`].
pub(crate) const CHANNEL: &str = "!channel:a.usir.test";
pub(crate) const SPACE: &str = "!space:a.usir.test";
pub(crate) const OWNER: &str = "@olga:a.usir.test";
/// An admin of it who has left. The server has not taken them off the list yet.
pub(crate) const LEFT: &str = "@pavel:a.usir.test";

/// Makes this phone look as if [`USER`] had logged in with `token` at the
/// homeserver at `url`. `shows_all`: they want to see in the notifications who
/// wrote what.
pub(crate) fn log_in(
    data_dir: &str,
    secrets: &Arc<dyn SecretStore>,
    url: &str,
    token: &str,
    shows_all: bool,
) -> Result<()> {
    const PLACE: &str = "0000000000000000";
    let data_dir = Path::new(data_dir);
    let account = json!({
        "v": 1,
        "account": {
            "server": { "name": "a.usir.test", "url": url },
            "user_id": USER,
            "archive": PLACE,
            "device": { "id": DEVICE, "stores": PLACE, "takeover": null },
        },
        "ended": null,
        "devices": [DEVICE],
        "forget_key": null,
    });
    let secret = json!({
        "store_key": "A".repeat(43),
        "session": { "user_id": USER, "device_id": DEVICE, "access_token": token, "refresh_token": null },
    });
    std::fs::write(data_dir.join("account.json"), account.to_string())
        .map_err(|e| UsirError::internal(format!("write a login: {e}")))?;
    run(async || {
        let secret = SecretBytes::new(secret.to_string().into());
        secrets.put(&format!("matrix.{PLACE}"), secret).await?;
        let Some(login) = kept_login(data_dir, secrets).await? else {
            return Err(UsirError::internal("the login is not there"));
        };
        let archive = SqlArchive::open(&login.archive, &**secrets, Arc::new(OsRng)).await?;
        let mut kept = vec![chat(json!({}))];
        kept.extend(channel(JoinMode::Open));
        if shows_all {
            kept.push(show_all());
        }
        archive.commit(kept).await?;
        let client = MatrixClient::new(MatrixConfig::new(url, login.store_dir), &login.store_key).await?;
        client.restore_session(login.session).await
    })
}

/// Makes the keys for web pushes to `device`, as the app does when it registers
/// the phone.
pub(crate) fn make_push_keys(secrets: &dyn SecretStore, device: &str) -> Result<()> {
    run(async || PushKeys::find_or_make(secrets, &device.into()).await.map(drop))
}

/// The chat with [`PEER`] as `usir-dm` keeps it, with some fields changed.
pub(crate) fn chat(changes: Value) -> Mutation {
    let mut data = json!({
        "v": 1,
        "room_id": CHAT,
        "peer": PEER,
        "state": "active",
        "room_checked": true,
        "display_name": "Bob",
        "registration": { "master_key": "bob's", "updated": 0 },
        "checked": 0,
        "policy": { "never_server": false, "hide_ip": false, "clock": 0 },
        "last_activity": 0,
    });
    if let (Value::Object(data), Value::Object(changes)) = (&mut data, changes) {
        data.extend(changes);
    }
    let room = RoomId::new(CHAT);
    Mutation::PutConversation(ConversationRecord {
        id: ConversationId::of_direct_chat(&room),
        kind: ConversationKind::Direct,
        room_id: Some(room),
        last_activity: Timestamp::from_millis(0),
        data,
    })
}

/// A channel as `usir-core` keeps it, and its community as `usir-community`
/// does. The user has seen everything up to the fifth millisecond.
pub(crate) fn channel(join_mode: JoinMode) -> [Mutation; 2] {
    let room = RoomId::new(CHANNEL);
    let space = SpaceState {
        name: Some("Birds".to_owned()),
        avatar: Some("mxc://a.usir.test/birds".to_owned()),
        settings: Some(Settings {
            owner: OWNER.into(),
            join_mode,
            retention_days: 30,
            history_visible: true,
            file_uploaders: FileUploaders::Members,
        }),
        channels: vec![ChannelSpec {
            key: "one".to_owned(),
            name: "Garden".to_owned(),
            kind: ChannelKind::Chat,
            order: 0,
        }],
        status: Some(Status {
            channels: [("one".to_owned(), room.clone())].into(),
            ..Status::default()
        }),
        admins: [LEFT.into()].into(),
        ..SpaceState::default()
    };
    let mut community = json!({
        "v": 1,
        "community": { "server_name": "a.usir.test", "space_id": SPACE },
        "space": space,
        "channels": {},
    });
    community["space"]["members"] = json!({
        (OWNER): { "membership": "join", "sender": OWNER },
        (LEFT): { "membership": "leave", "sender": LEFT },
    });
    [
        record("community", format!("space/{SPACE}"), &community),
        Mutation::PutConversation(ConversationRecord {
            id: ConversationId::of_channel(&room),
            kind: ConversationKind::Channel,
            room_id: Some(room),
            last_activity: Timestamp::from_millis(0),
            data: json!({ "space": SPACE, "read": 5 }),
        }),
    ]
}

/// The user wants to see in the notifications who wrote what.
pub(crate) fn show_all() -> Mutation {
    Mutation::SetSetting {
        key: "privacy.notification_content".to_owned(),
        value: Some(json!("sender_and_text")),
    }
}

pub(crate) fn record(module: &str, key: String, value: &Value) -> Mutation {
    Mutation::SetRecord {
        module: module.to_owned(),
        key,
        value: Some(value.to_string().into_bytes()),
    }
}
