// SPDX-License-Identifier: AGPL-3.0-only

//! The file with what the server keeps about the account, from what the app
//! calls to what is on the phone.

use serde_json::Value;
use usir_types::error::codes::NO_SESSION;

use super::*;

#[tokio::test]
async fn the_app_saves_what_the_server_keeps() {
    let world = World::new();
    let phone = world.phone().await;
    let path = phone.dir.path().join("copy.json");
    let export = || phone.auth.export_own_data(path.to_str().unwrap().to_owned());
    let nobody = export().await.unwrap();
    assert_eq!(nobody.wait().await.unwrap_err().code, NO_SESSION);

    let (_, user) = phone.log_in(&world, "alice@mail.test").await;
    let stopped = export().await.unwrap();
    stopped.cancel().await.unwrap();
    assert_eq!(stopped.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    assert!(!path.exists());

    let task = export().await.unwrap();
    task.wait().await.unwrap();
    let copy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(copy["user_id"].as_str(), user.as_deref());
    // The messages were on a page of their own.
    let TaskProgress { done, total, stage } = task.latest().unwrap();
    assert!(done > 0);
    assert_eq!((total, stage.as_str()), (None, "pages"));
}
