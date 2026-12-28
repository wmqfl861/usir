// SPDX-License-Identifier: AGPL-3.0-only

//! What takes up space, from what the archive has to what the app gets.

use std::slice::from_ref;

use serde_json::json;
use usir_types::archive::{FileOwner, Mutation};
use usir_types::error::codes;
use usir_types::{ErrorKind, MessageId, RoomId};

use super::*;
use crate::api::settings::SettingsApi;
use crate::backup::tests::{conversation, direct_chat, message, put_file, talk};
use crate::session::tests::World;

fn row(id: &ConversationId, names: [Option<&str>; 2], pictures_bytes: i64, files_bytes: i64) -> ConversationStorage {
    let [name, community_name] = names.map(|name| name.map(str::to_owned));
    ConversationStorage {
        conversation_id: id.as_str().to_owned(),
        kind: match id.as_str().starts_with("dm/") {
            true => StoredKind::Chat,
            false => StoredKind::Channel,
        },
        name,
        community_name,
        pictures_bytes,
        files_bytes,
    }
}

#[tokio::test]
async fn the_app_shows_what_takes_up_space_and_clears_it() {
    let world = World::new();
    let [alice, _bob] = talk(&world).await;
    let (_, room) = alice.creates_a_community().await;
    let api = SettingsApi::new(alice.core.clone());
    let nothing = api.storage_use().await.unwrap();
    assert!(nothing.messages_bytes > 0);
    assert_eq!((nothing.conversations, nothing.cache_bytes), (vec![], 0));

    let present = alice.core.online.present().await.unwrap();
    let archive = present.archive().unwrap();
    let chat = direct_chat(&**archive).await.id;
    // Of the second channel this phone only has the messages.
    let [general, unknown] = [room, RoomId::new("!unknown")].map(|room| ConversationId::of_channel(&room));
    let mut messages = Vec::from([&general, &unknown].map(|id| conversation(id, ConversationKind::Channel, json!({}))));
    messages.extend(
        [&chat, &general, &unknown]
            .into_iter()
            .flat_map(|id| [1, 2].map(|at| message(id, at))),
    );
    archive.commit(messages).await.unwrap();
    for (conversation, at, role, bytes) in [
        (&unknown, 1, FileRole::Document, 100),
        (&chat, 1, FileRole::Picture, 200),
        (&general, 1, FileRole::Picture, 3000),
        (&general, 2, FileRole::Document, 40),
    ] {
        put_file(
            &**archive,
            conversation,
            &MessageId::new(format!("m{at}")),
            role,
            &vec![0; bytes],
        )
        .await;
    }
    let mut copy = archive.create_file(None).await.unwrap();
    copy.write(b"a picture").await.unwrap();
    copy.finish().await.unwrap();
    let (id, name) = (copy.id().clone(), "a".to_owned());
    let owner = FileOwner::Copy { name };
    archive.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();

    let in_use = api.storage_use().await.unwrap();
    let names = [Some("综合聊天"), Some("读书会")];
    let of_unknown = row(&unknown, [None; 2], 0, 100);
    let of_chat = row(&chat, [Some("Bob"), None], 200, 0);
    let all = [row(&general, names, 3000, 40), of_chat.clone(), of_unknown.clone()];
    assert_eq!((&in_use.conversations[..], in_use.cache_bytes), (&all[..], 9));
    assert!(in_use.messages_bytes > nothing.messages_bytes);

    // The pictures of one, then the files of all.
    let ids = all.map(|of| of.conversation_id).to_vec();
    let task = api.clear_files(vec![ids[0].clone()], true, false).await.unwrap();
    task.wait().await.unwrap();
    let left = [of_chat.clone(), of_unknown, row(&general, names, 0, 40)];
    assert_eq!(api.storage_use().await.unwrap().conversations, left);
    let task = api.clear_files(ids.clone(), false, true).await.unwrap();
    task.wait().await.unwrap();
    let progress = TaskProgress {
        done: 1,
        total: Some(2),
        stage: "files".to_owned(),
    };
    assert_eq!(task.latest(), Some(progress));
    assert_eq!(api.storage_use().await.unwrap().conversations, from_ref(&of_chat));

    let task = api.clear_files(ids.clone(), true, true).await.unwrap();
    task.cancel().await.unwrap();
    assert_eq!(task.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(api.storage_use().await.unwrap().conversations, [of_chat]);
    let task = api.clear_files(ids, true, true).await.unwrap();
    task.wait().await.unwrap();
    api.clear_cache().await.unwrap();
    let nothing = api.storage_use().await.unwrap();
    assert_eq!((nothing.conversations, nothing.cache_bytes), (vec![], 0));
}

#[tokio::test]
async fn a_phone_without_an_account_has_nothing_to_clear() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SettingsApi::new(phone.core.clone());
    let task = api.clear_files(vec!["dm/!nowhere".to_owned()], true, true).await;
    let refused = [
        api.storage_use().await.map(drop),
        task.unwrap().wait().await,
        api.clear_cache().await,
    ];
    for result in refused {
        assert_eq!(result.unwrap_err().code, codes::NO_SESSION);
    }
}
