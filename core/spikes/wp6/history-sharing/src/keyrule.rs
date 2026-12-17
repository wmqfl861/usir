// SPDX-License-Identifier: AGPL-3.0-only

//! The service-account adversary again, with WP3's key rule (C2, PR #177):
//! the members who send run `usir-matrix`, which never hands a room key of a
//! community room to the room's creator, the service account. A member on
//! the other server reads with plain matrix-sdk, and the owner sends one
//! message with plain matrix-sdk as the control: that one the service
//! account can read.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::devlogin::DevServer;
use usir_types::matrix::{EventEncryption, KeyRule, KeyRuleAlert, SyncItem, codes};
use usir_types::{CryptoGateway, MatrixGateway, RoomId, UserId};

use crate::actor::{Actor, room_id};
use crate::env::{HS1, HS2, Server, sql, wait_for};
use crate::{Args, LONG, Report, SETTINGS, load_community};

/// A member's phone running the core library's Matrix client.
struct AppMember {
    name: String,
    client: Arc<MatrixClient>,
    user: UserId,
    items: Arc<Mutex<Vec<SyncItem>>>,
    sync: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl AppMember {
    async fn login(name: &str, server: &'static Server, localpart: &str) -> Result<Self> {
        let login = DevServer::new(server.url)
            .login_as(localpart)
            .await
            .map_err(|e| anyhow!("development login of {name}: {e}"))?;
        let dir = tempfile::tempdir()?;
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow!("store key: {e}"))?;
        let client = MatrixClient::new(MatrixConfig::new(server.url, dir.path()), &key)
            .await
            .map_err(|e| anyhow!("open the client of {name}: {e}"))?;
        let session = client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .map_err(|e| anyhow!("log in {name}: {e}"))?;
        client
            .sync_once(Duration::ZERO)
            .await
            .map_err(|e| anyhow!("first sync of {name}: {e}"))?;
        client
            .bootstrap_cross_signing()
            .await
            .map_err(|e| anyhow!("cross-signing of {name}: {e}"))?;
        let client = Arc::new(client);
        let items = Arc::new(Mutex::new(Vec::new()));
        let sync = {
            let client = client.clone();
            let items = items.clone();
            tokio::spawn(async move {
                loop {
                    match client.sync_once(Duration::from_secs(1)).await {
                        Ok(batch) => items.lock().unwrap_or_else(|p| p.into_inner()).extend(batch),
                        Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
                    }
                }
            })
        };
        Ok(Self {
            name: name.to_owned(),
            client,
            user: session.user_id,
            items,
            sync,
            _dir: dir,
        })
    }

    async fn membership(&self, room: &RoomId) -> Option<String> {
        let content = self
            .client
            .state(room, "m.room.member", self.user.as_str())
            .await
            .ok()
            .flatten()?;
        content.get("membership").and_then(Value::as_str).map(str::to_owned)
    }

    async fn wait_joined(&self, room: &RoomId) -> Result<()> {
        wait_for(&format!("{} joined {}", self.name, room.as_str()), LONG, || async {
            Ok((self.membership(room).await.as_deref() == Some("join")).then_some(()))
        })
        .await
    }

    async fn wait_encrypted(&self, room: &RoomId) -> Result<()> {
        wait_for(
            &format!("{} sees {} encrypted", self.name, room.as_str()),
            LONG,
            || async {
                Ok(self
                    .client
                    .state(room, "m.room.encryption", "")
                    .await
                    .ok()
                    .flatten()
                    .map(|_| ()))
            },
        )
        .await
    }

    async fn send(&self, room: &RoomId, body: &str) -> Result<()> {
        self.client
            .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": body }))
            .await
            .map(|_| ())
            .map_err(|e| anyhow!("{} sends in {}: {e}", self.name, room.as_str()))
    }

    fn decrypted(&self, room: &RoomId) -> BTreeSet<String> {
        self.items
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter_map(|item| match item {
                SyncItem::Timeline(event)
                    if event.room_id == *room && matches!(event.encryption, EventEncryption::Decrypted { .. }) =>
                {
                    event.content.get("body").and_then(Value::as_str).map(str::to_owned)
                }
                _ => None,
            })
            .collect()
    }

    fn creator_alerts(&self, room: &RoomId, creator: &UserId) -> usize {
        self.items
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter(|item| {
                matches!(item, SyncItem::KeyRuleAlert(KeyRuleAlert::CreatorDevice { room_id, user_id, .. })
                    if room_id == room && user_id == creator)
            })
            .count()
    }
}

impl Drop for AppMember {
    fn drop(&mut self) {
        self.sync.abort();
    }
}

pub(crate) async fn scenario_key_rule(args: &Args, report: &mut Report) -> Result<()> {
    println!("\n== the service account against WP3's key rule (usir-matrix)");
    let s = &args.stamp;

    let row = sql(
        &HS1,
        "SELECT user_id, device_id, access_token FROM usir_common_service_account",
    )?;
    let mut parts = row.split('|');
    let (service_user, device, token) = (
        parts.next().context("service user")?.to_owned(),
        parts.next().context("service device")?.to_owned(),
        parts.next().context("service token")?.to_owned(),
    );
    let device_keys = |when: &str| -> Result<String> {
        let n = sql(
            &HS1,
            &format!(
                "SELECT count(*) FROM e2e_device_keys_json WHERE user_id = '{service_user}' AND device_id = '{device}'"
            ),
        )?;
        println!("  service device keys {when}: {n}");
        Ok(n)
    };
    if device_keys("before")? != "0" {
        bail!("the service device already has keys from an earlier run: tools/dev/env.sh reset first");
    }

    // An open community on hs1 with two app members on hs1, whom the
    // reconciler joins to every channel, and a plain member on hs2.
    let owner = Actor::login("owner", &HS1, &format!("v05kowner{s}")).await?;
    let created = owner
        .ok(
            "POST",
            "/_usir/client/v1/communities",
            Some(&json!({ "v": 1, "name": "验证05密钥规则", "join_mode": "open" })),
        )
        .await?;
    let space = room_id(&created["space_id"])?;
    let community = load_community(&owner, &space, 3).await?;
    let general = community.by_key("general").context("general")?.clone();
    let room = RoomId::new(general.room.as_str());
    let space_u = RoomId::new(space.as_str());

    let m1 = AppMember::login("app-member-1", &HS1, &format!("v05km1{s}")).await?;
    let m2 = AppMember::login("app-member-2", &HS1, &format!("v05km2{s}")).await?;
    let remote = Actor::login("remote", &HS2, &format!("v05kremote{s}")).await?;
    for member in [&m1, &m2] {
        member
            .client
            .join(&space_u)
            .await
            .map_err(|e| anyhow!("{} joins the space: {e}", member.name))?;
    }
    remote.self_join(&space, Some(HS1.name)).await?;
    remote.self_join(&general.room, Some(HS1.name)).await?;
    for member in [&m1, &m2] {
        member.wait_joined(&room).await?;
    }

    // Approval: the reconciler encrypts every channel.
    let mut settings = owner.state(&space, SETTINGS, "").await?.context("settings")?;
    settings["join_mode"] = json!("approval");
    owner.put_state(&space, SETTINGS, "", &settings).await?;
    for member in [&m1, &m2] {
        member.wait_encrypted(&room).await?;
    }
    remote.wait_encrypted(&general.room).await?;

    // Without a key rule nothing goes out.
    let refused = m1
        .client
        .send_message(
            &room,
            "m.room.message",
            json!({ "msgtype": "m.text", "body": "no rule" }),
        )
        .await;
    report.check(
        "key rule: an encrypted message without a key rule is not sent",
        matches!(&refused, Err(e) if e.code == codes::KEY_RULE_MISSING),
        json!({ "error": refused.err().map(|e| e.code) }),
    );
    for member in [&m1, &m2] {
        member
            .client
            .set_key_rule(&room, KeyRule::Community)
            .await
            .map_err(|e| anyhow!("{} sets the key rule: {e}", member.name))?;
    }

    // The operator gives the service account a cross-signed device.
    let service = Actor::restore("service", &HS1, &service_user, &device, token).await?;
    service
        .client
        .encryption()
        .bootstrap_cross_signing_if_needed(None)
        .await
        .ok();
    service.start_sync();
    let keys_after = device_keys("after")?;
    report.record("key_rule.service_device_keys_uploaded", json!(keys_after));
    tokio::time::sleep(Duration::from_secs(5)).await;

    let mut sent = BTreeSet::new();
    for i in 0..3 {
        let body = format!("keyrule {s} {i}");
        m1.send(&room, &body).await?;
        sent.insert(body);
    }
    let body = format!("keyrule {s} m2");
    m2.send(&room, &body).await?;
    sent.insert(body);
    let control = owner.send_texts(&general.room, &format!("control{s}"), 1).await?;
    let control: BTreeSet<String> = control.into_iter().collect();

    let m2_read = wait_for(
        "app member 2 decrypts every message",
        Duration::from_secs(60),
        || async {
            let got = m2.decrypted(&room);
            let mine: BTreeSet<String> = sent.iter().filter(|b| !b.ends_with(" m2")).cloned().collect();
            Ok(mine.is_subset(&got).then_some(got))
        },
    )
    .await;
    report.check(
        "key rule: members on the community's server still read every message",
        m2_read.is_ok(),
        json!({ "sent_by_the_other": 3 }),
    );
    let (remote_history, remote_done) = remote.read_until(&general.room, &sent, Duration::from_secs(60)).await?;
    report.check(
        "key rule: a member on the other server still reads every message",
        remote_done.is_some(),
        json!({ "read": remote_history.bodies.intersection(&sent).count(), "sent": sent.len() }),
    );

    service
        .room_in(&general.room, matrix_sdk::RoomState::Joined, LONG)
        .await?;
    let mut expected = sent.clone();
    expected.extend(control.iter().cloned());
    let (history, _) = service
        .read_until(&general.room, &expected, Duration::from_secs(30))
        .await?;
    let read_rule = history.bodies.intersection(&sent).count();
    let read_control = history.bodies.intersection(&control).count();
    report.check(
        "key rule: the service account with a cross-signed device reads none of the messages sent under the key rule",
        read_rule == 0,
        json!({ "sent": sent.len(), "read_by_service": read_rule }),
    );
    report.check(
        "key rule, control: it reads the owner's message sent with plain matrix-sdk, so the test can see a leak",
        read_control == control.len(),
        json!({ "sent": control.len(), "read_by_service": read_control }),
    );

    let creator = UserId::new(service_user.as_str());
    let alerts = m1.creator_alerts(&room, &creator) + m2.creator_alerts(&room, &creator);
    report.check(
        "key rule: the members' apps are told that the creator has a device (KeyRuleAlert::CreatorDevice)",
        alerts > 0,
        json!({ "alerts": alerts }),
    );
    service.stop_sync();
    Ok(())
}
