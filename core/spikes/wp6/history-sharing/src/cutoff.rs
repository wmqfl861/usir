// SPDX-License-Identifier: AGPL-3.0-only

//! Issue #214 measured again on WP3's history invites (PR #266): the key
//! bundle of an invitation holds only the sessions the inviter's device
//! saw used at or after the invitation's cutoff, which the app sets to the
//! start of the retention period. One channel whose session rotates with
//! every message (`rotation_period_msgs: 1`), `--old` messages before the
//! cutoff and `--new` after it, everyone on the core library's client
//! (`usir-matrix`) on the real clock:
//!
//! 1. Admin A's phone syncs throughout, as the app does, and its syncs
//!    skip some messages in the bursts (a limited timeline). A newcomer
//!    invited with the cutoff gets a bundle of the newer sessions only and
//!    reads exactly the newer messages; one invited without a cutoff gets
//!    every session.
//! 2. Admin B's phone is offline while the messages come. Back online it
//!    takes every room key, but its sync skips to the latest messages, so
//!    it has seen few of the sessions used. A newcomer B invites with the
//!    cutoff should get the same as from A.
//!
//! Before #295 was fixed (PR #329), only sessions of messages a sync
//! brought or that were fetched went into a bundle: A fetched what its
//! syncs skipped, and B handed over 6 of the 2,700. Now an invite first
//! pages back through what the syncs skipped, as far as its cutoff, so A
//! fetches nothing and both depend on that.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use futures::future::try_join_all;
use serde_json::json;
use tokio::task::JoinHandle;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::devlogin::{DevClock, DevServer};
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, StateEvent, SyncItem};
use usir_types::{Clock, CryptoGateway, EventId, MatrixGateway, RoomId, Timestamp, UserId};

use crate::env::{HS1, Server, secs, sql, wait_for};
use crate::{Args, LONG, Report};

/// Bytes of one session in a key bundle and of the bundle around them, as
/// verification 05 measured.
const PER_SESSION: u64 = 529;
const OVERHEAD: u64 = 29;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// One phone on the core library's client, syncing in the background
/// while it is online.
struct Phone {
    name: String,
    client: Arc<MatrixClient>,
    user: UserId,
    online: Arc<AtomicBool>,
    /// The events its syncs brought.
    seen: Arc<Mutex<BTreeSet<EventId>>>,
    invited: Arc<Mutex<BTreeSet<RoomId>>>,
    sync: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl Drop for Phone {
    fn drop(&mut self) {
        self.sync.abort();
    }
}

impl Phone {
    async fn login(name: &str, server: &'static Server) -> Result<Self> {
        let login = DevServer::new(server.url)
            .login()
            .await
            .map_err(|e| anyhow!("development login of {name}: {e}"))?;
        let dir = tempfile::tempdir()?;
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow!("store key: {e}"))?;
        let config = MatrixConfig::new(server.url, dir.path()).with_clock(Arc::new(DevClock));
        let client = MatrixClient::new(config, &key)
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
        let online = Arc::new(AtomicBool::new(true));
        let seen = Arc::new(Mutex::new(BTreeSet::new()));
        let invited = Arc::new(Mutex::new(BTreeSet::new()));
        let sync = {
            let (client, online, seen, invited) = (client.clone(), online.clone(), seen.clone(), invited.clone());
            tokio::spawn(async move {
                loop {
                    if !online.load(Ordering::SeqCst) {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                    match client.sync_once(Duration::from_secs(1)).await {
                        Ok(batch) => {
                            for item in batch {
                                match item {
                                    SyncItem::Timeline(event) => {
                                        lock(&seen).insert(event.event_id);
                                    }
                                    SyncItem::Invited { room_id, .. } => {
                                        lock(&invited).insert(room_id);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
                    }
                }
            })
        };
        Ok(Self {
            name: name.to_owned(),
            client,
            user: session.user_id,
            online,
            seen,
            invited,
            sync,
            _dir: dir,
        })
    }

    /// Joins `room` once a sync brought the invitation, as the app does,
    /// so that the client takes the inviter's key bundle.
    async fn join_after_invite(&self, room: &RoomId) -> Result<f64> {
        wait_for(&format!("the invitation of {}", self.name), LONG, || async {
            Ok(lock(&self.invited).contains(room).then_some(()))
        })
        .await?;
        let started = Instant::now();
        self.client
            .join(room)
            .await
            .map_err(|e| anyhow!("{} joins: {e}", self.name))?;
        Ok(secs(started.elapsed()))
    }

    /// How many of `events` its syncs brought.
    fn seen_of(&self, events: &[EventId]) -> usize {
        let seen = lock(&self.seen);
        events.iter().filter(|e| seen.contains(*e)).count()
    }

    /// How many of `events` it decrypts, fetched one by one.
    async fn readable(&self, room: &RoomId, events: &[EventId]) -> Result<usize> {
        let mut readable = 0;
        for event in events {
            let got = self
                .client
                .event(room, event)
                .await
                .map_err(|e| anyhow!("{} fetches an event: {e}", self.name))?;
            if matches!(got.encryption, EventEncryption::Decrypted { .. }) {
                readable += 1;
            }
        }
        Ok(readable)
    }

    /// Whether it holds the session of `event`, without counting the
    /// session as seen used: the key export reads the event raw.
    async fn holds_key_of(&self, room: &RoomId, event: &EventId) -> bool {
        self.client
            .export_room_keys(room, std::slice::from_ref(event))
            .await
            .is_ok()
    }
}

/// `count` messages from `talkers` in turn, each talker sending its share
/// in order, all talkers at once.
async fn talk(talkers: &[Phone], room: &RoomId, count: usize, label: &str) -> Result<Vec<EventId>> {
    let shares = talkers.iter().enumerate().map(|(i, talker)| async move {
        let mut sent = Vec::new();
        for n in (i..count).step_by(talkers.len()) {
            let event = talker
                .client
                .send_message(
                    room,
                    "m.room.message",
                    json!({ "msgtype": "m.text", "body": format!("{label} {n}") }),
                )
                .await
                .map_err(|e| anyhow!("{} sends: {e}", talker.name))?;
            sent.push(event);
        }
        Ok::<_, anyhow::Error>(sent)
    });
    Ok(try_join_all(shares).await?.into_iter().flatten().collect())
}

/// Waits a while for admin A's syncs to bring every one of `events`; how
/// many they skipped. A does not fetch those: its history invites page
/// back to them (#295).
async fn skipped_by_syncs(admin: &Phone, events: &[EventId]) -> usize {
    let _ = wait_for("admin A seeing every message", Duration::from_secs(60), || async {
        Ok((admin.seen_of(events) == events.len()).then_some(()))
    })
    .await;
    events.len() - admin.seen_of(events)
}

/// The size of the newest file `user` uploaded, and how many it has.
fn newest_upload(server: &Server, user: &UserId) -> Result<(u64, u64)> {
    let user = user.as_str().replace('\'', "''");
    let count: u64 = sql(
        server,
        &format!("SELECT count(*) FROM local_media_repository WHERE user_id = '{user}'"),
    )?
    .parse()?;
    if count == 0 {
        return Ok((0, 0));
    }
    let bytes: u64 = sql(
        server,
        &format!(
            "SELECT media_length FROM local_media_repository WHERE user_id = '{user}' ORDER BY created_ts DESC LIMIT 1"
        ),
    )?
    .parse()?;
    Ok((bytes, count))
}

/// Invites `newcomer` with the history since `since`; the bundle's size in
/// bytes (0 when none was uploaded) and the invitation's time.
async fn invite(admin: &Phone, newcomer: &Phone, room: &RoomId, since: Timestamp) -> Result<(u64, f64)> {
    let (_, before) = newest_upload(&HS1, &admin.user)?;
    let started = Instant::now();
    admin
        .client
        .invite_with_history(room, &newcomer.user, since)
        .await
        .map_err(|e| anyhow!("{} invites with history: {e}", admin.name))?;
    let took = secs(started.elapsed());
    let (bytes, after) = newest_upload(&HS1, &admin.user)?;
    Ok((if after > before { bytes } else { 0 }, took))
}

/// Every `n`-th of `events`, about `want` of them.
fn sample(events: &[EventId], want: usize) -> Vec<EventId> {
    let step = (events.len() / want.max(1)).max(1);
    events.iter().step_by(step).cloned().collect()
}

fn bundle_of(sessions: usize) -> u64 {
    sessions as u64 * PER_SESSION + OVERHEAD
}

pub async fn scenario_cutoff(args: &Args, report: &mut Report) -> Result<()> {
    let (old, new) = (args.old, args.new);
    let operator = Phone::login("operator", &HS1).await?;
    let admin_a = Phone::login("admin A", &HS1).await?;
    let admin_b = Phone::login("admin B", &HS1).await?;
    let mut talkers = Vec::new();
    for i in 0..args.senders {
        talkers.push(Phone::login(&format!("member {i}"), &HS1).await?);
    }

    // The channel, created by the operator as the service account creates
    // the channels; a new session for every message.
    let mut invite_list = vec![admin_a.user.clone(), admin_b.user.clone()];
    invite_list.extend(talkers.iter().map(|t| t.user.clone()));
    let room = operator
        .client
        .create_room(CreateRoom {
            encrypted: false,
            name: Some("cutoff".to_owned()),
            invite: invite_list,
            is_direct: false,
            initial_state: vec![StateEvent::new(
                "m.room.encryption",
                json!({ "algorithm": "m.megolm.v1.aes-sha2", "rotation_period_msgs": 1 }),
            )],
        })
        .await
        .map_err(|e| anyhow!("create the channel: {e}"))?;
    let mut levels = operator
        .client
        .state(&room, "m.room.power_levels", "")
        .await
        .map_err(|e| anyhow!("read the power levels: {e}"))?
        .ok_or_else(|| anyhow!("no power levels"))?;
    levels["users"][admin_a.user.as_str()] = json!(50);
    levels["users"][admin_b.user.as_str()] = json!(50);
    operator
        .client
        .send_state(&room, StateEvent::new("m.room.power_levels", levels))
        .await
        .map_err(|e| anyhow!("make A and B admins: {e}"))?;
    for phone in std::iter::once(&admin_a).chain([&admin_b]).chain(&talkers) {
        phone.join_after_invite(&room).await?;
    }
    for phone in std::iter::once(&admin_a).chain([&admin_b]).chain(&talkers) {
        let phone_name = phone.name.clone();
        wait_for(&format!("{phone_name} setting the key rule"), LONG, || async {
            Ok(phone.client.set_key_rule(&room, KeyRule::Community).await.ok())
        })
        .await?;
    }
    admin_b.online.store(false, Ordering::SeqCst);

    // The history: older messages, the cutoff, newer messages.
    let started = Instant::now();
    let older = talk(&talkers, &room, old, "older").await?;
    report.record(
        "cutoff.older_messages",
        json!({ "count": older.len(), "send_s": secs(started.elapsed()) }),
    );
    let missed_older = skipped_by_syncs(&admin_a, &older).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let cutoff = DevClock.now();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let started = Instant::now();
    let newer = talk(&talkers, &room, new, "newer").await?;
    report.record(
        "cutoff.newer_messages",
        json!({ "count": newer.len(), "send_s": secs(started.elapsed()) }),
    );
    let missed_newer = skipped_by_syncs(&admin_a, &newer).await;
    report.record(
        "cutoff.admin_a_sync_skipped",
        json!({ "older": missed_older, "newer": missed_newer }),
    );

    // 1. Admin A, online throughout.
    let first = Phone::login("newcomer 1", &HS1).await?;
    let (bytes, invite_s) = invite(&admin_a, &first, &room, cutoff).await?;
    let join_s = first.join_after_invite(&room).await?;
    let read_newer = first.readable(&room, &newer).await?;
    let older_sample = sample(&older, 300);
    let read_older = first.readable(&room, &older_sample).await?;
    report.record(
        "cutoff.with_cutoff",
        json!({
            "bundle_bytes": bytes, "expected_bytes": bundle_of(new),
            "invite_s": invite_s, "join_s": join_s,
            "newer_readable": read_newer, "newer": newer.len(),
            "older_sample_readable": read_older, "older_sample": older_sample.len(),
        }),
    );
    report.check(
        "the bundle holds only the sessions after the cutoff",
        bytes == bundle_of(new),
        json!({ "bytes": bytes, "expected": bundle_of(new) }),
    );
    report.check(
        "the newcomer reads every newer message and none of the older",
        read_newer == newer.len() && read_older == 0,
        json!({ "newer": [read_newer, newer.len()], "older_sample": [read_older, older_sample.len()] }),
    );

    let second = Phone::login("newcomer 2", &HS1).await?;
    let (bytes, invite_s) = invite(&admin_a, &second, &room, Timestamp::from_millis(0)).await?;
    let join_s = second.join_after_invite(&room).await?;
    let read_older = second.readable(&room, &older_sample).await?;
    report.record(
        "cutoff.without_cutoff",
        json!({
            "bundle_bytes": bytes, "expected_bytes": bundle_of(old + new),
            "invite_s": invite_s, "join_s": join_s,
            "older_sample_readable": read_older, "older_sample": older_sample.len(),
        }),
    );
    report.check(
        "without a cutoff the bundle holds every session",
        bytes == bundle_of(old + new) && read_older == older_sample.len(),
        json!({ "bytes": bytes, "expected": bundle_of(old + new), "older_sample": [read_older, older_sample.len()] }),
    );

    // 2. Admin B, offline while the messages came.
    admin_b.online.store(true, Ordering::SeqCst);
    let started = Instant::now();
    let (first_older, last_newer) = (older[0].clone(), newer[newer.len() - 1].clone());
    wait_for("admin B taking the room keys", LONG, || async {
        Ok(
            (admin_b.holds_key_of(&room, &first_older).await && admin_b.holds_key_of(&room, &last_newer).await)
                .then_some(()),
        )
    })
    .await?;
    let catch_up_s = secs(started.elapsed());
    let keys_of_newer = {
        let mut held = 0;
        for event in &sample(&newer, 100) {
            if admin_b.holds_key_of(&room, event).await {
                held += 1;
            }
        }
        held
    };
    let seen_newer = admin_b.seen_of(&newer);
    let seen_older = admin_b.seen_of(&older);
    let third = Phone::login("newcomer 3", &HS1).await?;
    let (bytes, invite_s) = invite(&admin_b, &third, &room, cutoff).await?;
    let join_s = third.join_after_invite(&room).await?;
    let read_newer = third.readable(&room, &newer).await?;
    let read_older = third.readable(&room, &older_sample).await?;
    report.record(
        "cutoff.offline_admin",
        json!({
            "catch_up_s": catch_up_s,
            "keys_of_newer_sample": [keys_of_newer, sample(&newer, 100).len()],
            "seen": { "older": seen_older, "newer": seen_newer },
            "bundle_bytes": bytes, "expected_bytes": bundle_of(new),
            "invite_s": invite_s, "join_s": join_s,
            "newer_readable": read_newer, "newer": newer.len(),
            "older_sample_readable": read_older, "older_sample": older_sample.len(),
        }),
    );
    report.check(
        "a newcomer invited by the admin who was offline reads every newer message",
        read_newer == newer.len(),
        json!({ "readable": read_newer, "newer": newer.len(), "admin_b_saw": seen_newer, "bundle_bytes": bytes }),
    );
    report.check(
        "the bundle of the admin who was offline holds only the sessions after the cutoff",
        bytes == bundle_of(new) && read_older == 0,
        json!({
            "bytes": bytes, "expected": bundle_of(new),
            "older_sample": [read_older, older_sample.len()],
        }),
    );
    Ok(())
}
