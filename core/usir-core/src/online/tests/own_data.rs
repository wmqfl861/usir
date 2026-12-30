// SPDX-License-Identifier: AGPL-3.0-only

//! The file with what the server keeps about the account. How it is put
//! together is in `online/own_data.rs`.

use std::fs;

use serde_json::Value;
use tempfile::tempdir;
use usir_types::error::codes;
use usir_types::{ErrorKind, Result};

use super::standing::suspended;
use super::*;

/// Has the copy written, and reads it. `None` when there is none.
async fn copy_of(app: &App) -> Result<Option<Value>> {
    let dir = tempdir().unwrap();
    let path = dir.path().join("copy.json");
    let written = app.online.write_own_data(path.clone()).await;
    assert_eq!(path.exists(), written == Ok(true));
    let copy = || serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    written.map(|written| written.then(copy))
}

#[tokio::test]
async fn the_user_gets_what_the_server_keeps() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let community = alice.create_community().await;
    let copy = copy_of(&alice).await.unwrap().unwrap();
    assert_eq!(copy["user_id"], json!(alice.user_id()));
    let rooms = copy["rooms"].as_array().unwrap();
    assert!(rooms.iter().any(|room| room["room_id"] == json!(community.space_id)));

    // Whoever is suspended may have it as well.
    alice.is_told(&world, Some(suspended(&world))).await;
    assert_eq!(copy_of(&alice).await.unwrap().unwrap()["user_id"], copy["user_id"]);

    // It is on the server alone, which answers nobody without a login.
    world.server.set_reachable(false);
    assert_eq!(copy_of(&alice).await.unwrap_err().kind, ErrorKind::Network);
    world.server.set_reachable(true);
    alice.account.log_out(true).await.unwrap();
    assert_eq!(copy_of(&alice).await.unwrap_err().code, codes::NO_SESSION);
}
