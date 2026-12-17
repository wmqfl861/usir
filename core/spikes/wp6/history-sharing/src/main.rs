// SPDX-License-Identifier: AGPL-3.0-only

//! Verification 05, encrypted history sharing, against the two development
//! servers. Every person is a matrix-sdk 0.20.0 client with history sharing
//! on invite switched on and keys only for cross-signed devices, the way the
//! app will run. See README.md for the scenarios and how to run them.

// matrix-sdk's sync future is deeply nested; spawning it needs more room.
#![recursion_limit = "256"]

mod actor;
mod capture;
mod cutoff;
mod env;
mod keyrule;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use futures::future::try_join_all;
use matrix_sdk::RoomState;
use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility;
use matrix_sdk::ruma::{OwnedRoomId, OwnedServerName, RoomId, UserId};
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::prelude::*;

use actor::{Actor, room_id};
use capture::{CaptureLayer, Captured};
use env::{HS1, HS2, Server, now_ms, secs, sql, wait_for};

const SETTINGS: &str = "org.usir.community";
const ROLES: &str = "org.usir.community.roles";
const CHANNELS: &str = "org.usir.community.channels";
const STATUS: &str = "org.usir.community.status";
const LONG: Duration = Duration::from_secs(300);

// ---------------------------------------------------------------------------
// Report

#[derive(Default)]
struct Report {
    checks: Vec<Value>,
    data: serde_json::Map<String, Value>,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: Value) {
        println!("[{}] {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        self.checks.push(json!({ "name": name, "ok": ok, "detail": detail }));
    }

    fn record(&mut self, key: &str, value: Value) {
        println!("  {key} = {value}");
        self.data.insert(key.to_owned(), value);
    }

    fn to_json(&self, args: &Args) -> Value {
        if args.scenario == "cutoff" {
            return json!({
                "scenario": args.scenario,
                "older_sessions": args.old,
                "newer_sessions": args.new,
                "senders": args.senders,
                "started_ms": args.started_ms,
                "checks": self.checks,
                "data": self.data,
            });
        }
        json!({
            "scenario": args.scenario,
            "channels": args.channels,
            "sessions_per_chat": args.sessions,
            "sessions_per_other": args.other_sessions,
            "started_ms": args.started_ms,
            "checks": self.checks,
            "data": self.data,
        })
    }
}

// ---------------------------------------------------------------------------
// Arguments

struct Args {
    scenario: String,
    channels: usize,
    sessions: usize,
    other_sessions: usize,
    levels: Vec<usize>,
    senders: usize,
    old: usize,
    new: usize,
    out: Option<String>,
    stamp: String,
    started_ms: u64,
}

impl Args {
    fn parse() -> Result<Self> {
        let started_ms = now_ms();
        let mut args = Self {
            scenario: "main".to_owned(),
            channels: 30,
            sessions: 20,
            other_sessions: 6,
            levels: vec![100, 1000, 5000],
            senders: 4,
            old: 8250,
            new: 2700,
            out: None,
            stamp: format!("{:x}", started_ms % 0xffffff),
            started_ms,
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            let mut value = || it.next().ok_or_else(|| anyhow!("{arg} needs a value"));
            match arg.as_str() {
                "--channels" => args.channels = value()?.parse()?,
                "--sessions" => args.sessions = value()?.parse()?,
                "--other-sessions" => args.other_sessions = value()?.parse()?,
                "--levels" => {
                    args.levels = value()?
                        .split(',')
                        .map(str::parse)
                        .collect::<std::result::Result<_, _>>()?
                }
                "--senders" => args.senders = value()?.parse()?,
                "--old" => args.old = value()?.parse()?,
                "--new" => args.new = value()?.parse()?,
                "--out" => args.out = Some(value()?),
                "--stamp" => args.stamp = value()?,
                s if !s.starts_with('-') => args.scenario = s.to_owned(),
                other => bail!("unknown argument {other}"),
            }
        }
        if args.channels < 3 {
            bail!("--channels must be at least 3");
        }
        Ok(args)
    }
}

// ---------------------------------------------------------------------------
// The community as the app sees it

#[derive(Clone, Debug)]
struct Channel {
    key: String,
    kind: String,
    order: i64,
    room: OwnedRoomId,
}

#[derive(Clone, Debug)]
struct Community {
    space: OwnedRoomId,
    channels: Vec<Channel>,
}

impl Community {
    /// The approval order: announcements and group files first, then the
    /// chat channels in their order.
    fn invite_order(&self) -> Vec<Channel> {
        let mut channels = self.channels.clone();
        channels.sort_by_key(|c| (c.kind == "chat", c.order));
        channels
    }

    fn chats(&self) -> Vec<Channel> {
        self.invite_order().into_iter().filter(|c| c.kind == "chat").collect()
    }

    fn others(&self) -> Vec<Channel> {
        self.invite_order().into_iter().filter(|c| c.kind != "chat").collect()
    }

    fn by_key(&self, key: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| c.key == key)
    }
}

/// The channels once the reconciler lists at least `count` of them.
async fn load_community(actor: &Actor, space: &RoomId, count: usize) -> Result<Community> {
    let status = wait_for(&format!("{count} channels"), LONG, || async {
        let status = actor.state(space, STATUS, "").await?;
        Ok(status.filter(|s| s["channels"].as_object().is_some_and(|m| m.len() >= count)))
    })
    .await?;
    let listing = actor.state(space, CHANNELS, "").await?.context("no channel list")?;
    let mut channels = Vec::new();
    for spec in listing["channels"].as_array().context("channel list")? {
        let key = spec["key"].as_str().context("key")?.to_owned();
        let Some(room) = status["channels"].get(&key) else {
            continue;
        };
        channels.push(Channel {
            kind: spec["kind"].as_str().unwrap_or("chat").to_owned(),
            order: spec["order"].as_i64().unwrap_or(0),
            room: room_id(room)?,
            key,
        });
    }
    Ok(Community {
        space: space.to_owned(),
        channels,
    })
}

/// The rooms the space lists as channels, read by `actor` itself: the only
/// invites the app accepts on its own.
async fn listed(actor: &Actor, space: &RoomId) -> Result<BTreeSet<OwnedRoomId>> {
    let status = actor.state(space, STATUS, "").await?.unwrap_or(Value::Null);
    let mut rooms = BTreeSet::new();
    if let Some(map) = status["channels"].as_object() {
        for room in map.values() {
            rooms.insert(room_id(room)?);
        }
    }
    Ok(rooms)
}

/// The reconciler's waiting list: user ID -> channel keys still to invite.
async fn pending(actor: &Actor, space: &RoomId) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let status = actor.state(space, STATUS, "").await?.unwrap_or(Value::Null);
    let mut out = BTreeMap::new();
    for entry in status["pending_invites"].as_array().into_iter().flatten() {
        let user = entry["user_id"].as_str().unwrap_or_default().to_owned();
        let keys = entry["channels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|k| k.as_str().map(ToOwned::to_owned))
            .collect();
        out.insert(user, keys);
    }
    Ok(out)
}

fn via(actor: &Actor) -> Vec<OwnedServerName> {
    if std::ptr::eq(actor.server, &HS1) {
        Vec::new()
    } else {
        vec![HS1.name.try_into().expect("server name")]
    }
}

fn via_str(actor: &Actor) -> Option<&'static str> {
    if std::ptr::eq(actor.server, &HS1) {
        None
    } else {
        Some(HS1.name)
    }
}

// ---------------------------------------------------------------------------
// The world: a community on hs1 with members on both servers and history

struct World {
    owner: Actor,
    admin_a: Actor,
    admin_b: Actor,
    member1: Actor,
    member2: Actor,
    community: Community,
    /// Encrypted messages sent in each room, by body.
    encrypted: BTreeMap<OwnedRoomId, BTreeSet<String>>,
    /// Messages sent before the community was encrypted.
    plain: BTreeMap<OwnedRoomId, BTreeSet<String>>,
    captured: Captured,
    stamp: String,
}

impl World {
    fn all(&self) -> [&Actor; 5] {
        [&self.owner, &self.admin_a, &self.admin_b, &self.member1, &self.member2]
    }

    fn expected(&self, room: &RoomId) -> BTreeSet<String> {
        let mut all = self.encrypted.get(room).cloned().unwrap_or_default();
        all.extend(self.plain.get(room).cloned().unwrap_or_default());
        all
    }

    fn senders(&self, channel: &Channel) -> Vec<&Actor> {
        if channel.kind == "chat" {
            vec![&self.member1, &self.member2, &self.owner, &self.admin_a, &self.admin_b]
        } else {
            vec![&self.owner, &self.admin_a, &self.admin_b]
        }
    }

    async fn login(&self, name: &str, server: &'static Server) -> Result<Actor> {
        Actor::login(name, server, &format!("v05{}{}", name.replace('-', ""), self.stamp)).await
    }
}

async fn setup(args: &Args, report: &mut Report, captured: Captured) -> Result<World> {
    let s = &args.stamp;
    let begin = Instant::now();
    let names = ["owner", "admina", "adminb", "member1", "member2"].map(|n| format!("v05{n}{s}"));
    let (owner, admin_a, admin_b, member1, member2) = tokio::try_join!(
        Actor::login("owner", &HS1, &names[0]),
        Actor::login("admin-a", &HS1, &names[1]),
        Actor::login("admin-b", &HS2, &names[2]),
        Actor::login("member1", &HS1, &names[3]),
        Actor::login("member2", &HS2, &names[4]),
    )?;
    println!("logged in five people in {:.1} s", begin.elapsed().as_secs_f64());

    let created = owner
        .ok(
            "POST",
            "/_usir/client/v1/communities",
            Some(&json!({ "v": 1, "name": "验证05", "join_mode": "open" })),
        )
        .await?;
    let space = room_id(&created["space_id"])?;
    load_community(&owner, &space, 3).await?;
    let listing = owner.state(&space, CHANNELS, "").await?.context("channel list")?;
    let mut specs = listing["channels"].as_array().cloned().unwrap_or_default();
    for i in 0..args.channels.saturating_sub(specs.len()) {
        specs.push(json!({ "key": format!("c{i:02}"), "name": format!("频道{i:02}"), "kind": "chat", "order": 3 + i }));
    }
    let mut content = listing.clone();
    content["channels"] = Value::Array(specs);
    let t = Instant::now();
    owner.put_state(&space, CHANNELS, "", &content).await?;
    let community = load_community(&owner, &space, args.channels).await?;
    report.record("setup.channels_created_s", json!(secs(t.elapsed())));

    // Members join while the community is open: those on hs1 are joined to
    // every channel by the reconciler, those on hs2 join them by themselves.
    let t = Instant::now();
    let mut too_early = 0;
    for member in [&admin_a, &member1, &admin_b, &member2] {
        member.self_join(&space, via_str(member)).await?;
    }
    for member in [&admin_b, &member2] {
        for channel in &community.channels {
            too_early += member.self_join(&channel.room, via_str(member)).await?.too_early;
        }
    }
    for member in [&owner, &admin_a, &member1, &admin_b, &member2] {
        for channel in &community.channels {
            member.room_in(&channel.room, RoomState::Joined, LONG).await?;
        }
    }
    report.record(
        "setup.members_in_every_channel_s",
        json!({ "seconds": secs(t.elapsed()), "remote_joins_refused_too_early": too_early }),
    );

    owner
        .put_state(
            &space,
            ROLES,
            "",
            &json!({ "v": 1, "admins": [admin_a.id(), admin_b.id()] }),
        )
        .await?;
    let first = community.invite_order()[0].room.clone();
    wait_for("admins' power levels", LONG, || async {
        let pl = owner
            .state(&first, "m.room.power_levels", "")
            .await?
            .unwrap_or(Value::Null);
        Ok((pl["users"][admin_a.id()] == 50 && pl["users"][admin_b.id()] == 50).then_some(()))
    })
    .await?;

    let mut world = World {
        owner,
        admin_a,
        admin_b,
        member1,
        member2,
        community,
        encrypted: BTreeMap::new(),
        plain: BTreeMap::new(),
        captured,
        stamp: args.stamp.clone(),
    };

    // One plain message per channel from the open days.
    for channel in world.community.channels.clone() {
        let bodies = world.owner.send_texts(&channel.room, "plain", 1).await?;
        world.plain.entry(channel.room.clone()).or_default().extend(bodies);
    }

    // Open -> approval: the reconciler encrypts every channel.
    let t = Instant::now();
    let mut settings = world.owner.state(&space, SETTINGS, "").await?.context("settings")?;
    settings["join_mode"] = json!("approval");
    world.owner.put_state(&space, SETTINGS, "", &settings).await?;
    for actor in world.all() {
        for channel in &world.community.channels {
            actor.wait_encrypted(&channel.room).await?;
        }
    }
    report.record("setup.encrypted_every_channel_s", json!(secs(t.elapsed())));

    generate_history(&mut world, args, report).await?;
    Ok(world)
}

/// Every chat channel gets `args.sessions` Megolm sessions, announcements and
/// group files `args.other_sessions`, spread over the people who may write
/// there. Then waits until both admins can read all of it: they share the
/// keys they hold.
async fn generate_history(world: &mut World, args: &Args, report: &mut Report) -> Result<()> {
    let t = Instant::now();
    let limit = Arc::new(Semaphore::new(8));
    let mut jobs = Vec::new();
    for channel in world.community.channels.clone() {
        let sessions = if channel.kind == "chat" {
            args.sessions
        } else {
            args.other_sessions
        };
        let senders = world.senders(&channel);
        for (i, sender) in senders.iter().enumerate() {
            let share = sessions / senders.len() + usize::from(i < sessions % senders.len());
            if share == 0 {
                continue;
            }
            let limit = limit.clone();
            let room = channel.room.clone();
            let key = channel.key.clone();
            let sender = *sender;
            jobs.push(async move {
                let _permit = limit.acquire().await?;
                let bodies = sender.send_sessions(&room, &format!("hist|{key}"), share).await?;
                anyhow::Ok((room, bodies))
            });
        }
    }
    for (room, bodies) in try_join_all(jobs).await? {
        world.encrypted.entry(room).or_default().extend(bodies);
    }
    let total: usize = world.encrypted.values().map(BTreeSet::len).sum();
    report.record(
        "history.sent",
        json!({ "messages": total, "sessions": total, "seconds": secs(t.elapsed()) }),
    );

    let t = Instant::now();
    for admin in [&world.admin_a, &world.admin_b] {
        for channel in &world.community.channels {
            let expected = world.expected(&channel.room);
            let (history, done) = admin.read_until(&channel.room, &expected, LONG).await?;
            if done.is_none() {
                bail!(
                    "{} cannot read the history of {}: {} of {} ({} undecryptable)",
                    admin.name,
                    channel.key,
                    history.bodies.len(),
                    expected.len(),
                    history.undecryptable
                );
            }
        }
    }
    report.record("history.admins_hold_every_key_s", json!(secs(t.elapsed())));
    Ok(())
}

// ---------------------------------------------------------------------------
// Approval

#[derive(Debug, Clone)]
struct Invite {
    key: String,
    kind: String,
    seconds: f64,
    outcome: String,
}

/// The applicant knocks on the space and the approver's app sees it.
async fn knock(applicant: &Actor, approver: &Actor, space: &RoomId) -> Result<()> {
    applicant
        .client
        .knock(
            space.to_owned().into(),
            Some("v05".to_owned()),
            vec![HS1.name.try_into()?],
        )
        .await
        .with_context(|| format!("{} knock", applicant.name))?;
    wait_for("the knock", LONG, || async {
        Ok((approver.membership(space, applicant.id()).await?.as_deref() == Some("knock")).then_some(()))
    })
    .await
}

async fn invite_space(approver: &Actor, user: &UserId, space: &RoomId) -> Result<f64> {
    let room = approver.room_in(space, RoomState::Joined, LONG).await?;
    let t = Instant::now();
    room.invite_user_by_id(user).await.context("invite to the space")?;
    Ok(secs(t.elapsed()))
}

/// Invites `user` to each channel in turn; the SDK uploads a key bundle and
/// sends it to the user's devices before each invite.
async fn invite_channels(
    approver: &Actor,
    user: &UserId,
    channels: &[Channel],
    captured: &Captured,
) -> Result<Vec<Invite>> {
    let mut out = Vec::new();
    for channel in channels {
        let room = approver.room_in(&channel.room, RoomState::Joined, LONG).await?;
        let t = Instant::now();
        room.invite_user_by_id(user)
            .await
            .with_context(|| format!("{} invite to {}", approver.name, channel.key))?;
        out.push(Invite {
            key: channel.key.clone(),
            kind: channel.kind.clone(),
            seconds: secs(t.elapsed()),
            outcome: captured.outcome(t, channel.room.as_str()),
        });
    }
    Ok(out)
}

/// The bundles `uploader` stored on its server since `since_ms`, oldest
/// first: (media ID, bytes, recorded as a system-category file).
fn uploads(uploader: &Actor, since_ms: u64) -> Result<Vec<(String, u64, bool)>> {
    let rows = sql(
        uploader.server,
        &format!(
            "SELECT m.media_id, m.media_length, s.media_id IS NOT NULL FROM local_media_repository m \
             LEFT JOIN usir_media_system s ON s.media_id = m.media_id \
             WHERE m.user_id = '{}' AND m.created_ts >= {since_ms} ORDER BY m.created_ts",
            uploader.id()
        ),
    )?;
    Ok(rows
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('|');
            Some((
                parts.next()?.to_owned(),
                parts.next()?.parse().ok()?,
                parts.next()? == "t",
            ))
        })
        .collect())
}

fn invites_json(invites: &[Invite]) -> Value {
    Value::Array(
        invites
            .iter()
            .map(|i| json!({ "channel": i.key, "kind": i.kind, "seconds": i.seconds, "outcome": i.outcome }))
            .collect(),
    )
}

fn summary(values: &[f64]) -> Value {
    if values.is_empty() {
        return json!(null);
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let sum: f64 = sorted.iter().sum();
    json!({
        "n": sorted.len(),
        "sum": (sum * 1000.0).round() / 1000.0,
        "min": sorted[0],
        "median": sorted[sorted.len() / 2],
        "max": sorted[sorted.len() - 1],
    })
}

/// The applicant's app accepts the space invite and then each channel invite
/// the space lists, in the order given.
async fn accept(applicant: &Actor, community: &Community, channels: &[Channel]) -> Result<Vec<(String, f64)>> {
    let via = via(applicant);
    applicant.accept_invite(&community.space, &via).await?;
    let listed = listed(applicant, &community.space).await?;
    let mut out = Vec::new();
    for channel in channels {
        if !listed.contains(&channel.room) {
            bail!("{} is not listed by the space", channel.key);
        }
        let took = applicant.accept_invite(&channel.room, &via).await?;
        out.push((channel.key.clone(), secs(took)));
    }
    Ok(out)
}

/// Checks that `reader` reads all of the history of each channel.
async fn reads_everything(
    world: &World,
    reader: &Actor,
    channels: &[Channel],
    report: &mut Report,
    label: &str,
) -> Result<bool> {
    let mut all_ok = true;
    let mut times = Vec::new();
    let mut failures = Vec::new();
    for channel in channels {
        let expected = world.expected(&channel.room);
        let (history, done) = reader
            .read_until(&channel.room, &expected, Duration::from_secs(120))
            .await?;
        match done {
            Some(t) => times.push(secs(t)),
            None => {
                all_ok = false;
                failures.push(json!({
                    "channel": channel.key,
                    "read": history.bodies.intersection(&expected).count(),
                    "expected": expected.len(),
                    "undecryptable": history.undecryptable,
                }));
            }
        }
    }
    report.check(
        &format!("{label}: reads the whole history of every channel"),
        all_ok,
        json!({ "channels": channels.len(), "failures": failures, "wait_after_join_s": summary(&times) }),
    );
    Ok(all_ok)
}

async fn scenario_approve(world: &World, report: &mut Report) -> Result<Actor> {
    println!("\n== approval with history: an applicant on hs2, approved by an admin on hs1");
    let applicant = world.login("applicant-p", &HS2).await?;
    knock(&applicant, &world.admin_a, &world.community.space).await?;

    let since_ms = now_ms();
    let start = Instant::now();
    let space_s = invite_space(&world.admin_a, &applicant.user_id, &world.community.space).await?;
    let order = world.community.invite_order();
    let invites = invite_channels(&world.admin_a, &applicant.user_id, &order, &world.captured).await?;
    let approve_s = secs(start.elapsed());
    tokio::time::sleep(Duration::from_secs(1)).await;
    let files = uploads(&world.admin_a, since_ms)?;
    let bytes: Vec<f64> = files.iter().map(|f| f.1 as f64).collect();
    let keys: Vec<f64> = order
        .iter()
        .flat_map(|c| world.captured.uploads(start, c.room.as_str()))
        .map(|(shared, _)| shared as f64)
        .collect();
    report.record(
        "approve.approver",
        json!({
            "channels": order.len(),
            "total_s": approve_s,
            "space_invite_s": space_s,
            "per_channel_invite_s": summary(&invites.iter().map(|i| i.seconds).collect::<Vec<_>>()),
            "bundles": files.len(),
            "bundle_bytes": summary(&bytes),
            "keys_per_bundle": summary(&keys),
            "invites": invites_json(&invites),
        }),
    );
    report.check(
        "approve: one key bundle per channel, each a system-category file",
        files.len() == order.len() && files.iter().all(|f| f.2),
        json!({ "bundles": files.len(), "channels": order.len(), "system": files.iter().filter(|f| f.2).count() }),
    );
    let order_ok = invites
        .iter()
        .position(|i| i.kind == "chat")
        .is_none_or(|first_chat| invites[first_chat..].iter().all(|i| i.kind == "chat"));
    report.check(
        "approve: announcements and group files are invited before the chat channels",
        order_ok,
        json!(invites.iter().map(|i| i.key.clone()).collect::<Vec<_>>()),
    );

    let start = Instant::now();
    let joins = accept(&applicant, &world.community, &order).await?;
    report.record(
        "approve.applicant_accepts",
        json!({
            "total_s": secs(start.elapsed()),
            "per_channel_join_s": summary(&joins.iter().map(|j| j.1).collect::<Vec<_>>()),
        }),
    );
    reads_everything(world, &applicant, &order, report, "approved member").await?;
    Ok(applicant)
}

async fn scenario_late_channel(world: &mut World, applicant: &Actor, report: &mut Report) -> Result<()> {
    println!("\n== a channel created after the member joined");
    let space = world.community.space.clone();
    let listing = world.owner.state(&space, CHANNELS, "").await?.context("channel list")?;
    let mut content = listing.clone();
    let mut specs = listing["channels"].as_array().cloned().unwrap_or_default();
    // At the server's limit (30 by default) the owner deletes a chat channel
    // to make room.
    let mut expected = specs.len() + 1;
    if specs.len() >= 30 {
        let last = specs
            .iter()
            .rposition(|c| c["kind"] == "chat")
            .context("a chat channel")?;
        let removed = specs.remove(last);
        report.record("late.deleted_to_make_room", removed["key"].clone());
        expected -= 1;
    }
    specs.push(json!({ "key": "late", "name": "新频道", "kind": "chat", "order": 99 }));
    content["channels"] = Value::Array(specs);
    world.owner.put_state(&space, CHANNELS, "", &content).await?;
    let late_room = wait_for("the new channel", LONG, || async {
        let status = world.owner.state(&space, STATUS, "").await?.unwrap_or(Value::Null);
        Ok(status["channels"].get("late").map(room_id).transpose()?)
    })
    .await?;
    let community = wait_for("the channel list after the change", LONG, || async {
        let community = load_community(&world.owner, &space, expected).await?;
        Ok(
            (community.channels.len() == expected && community.by_key("late").is_some_and(|c| c.room == late_room))
                .then_some(community),
        )
    })
    .await?;
    let late = community.by_key("late").context("late channel")?.clone();
    world.community = community;

    // Founders of the new channel: hs1 members are joined, hs2 members invited;
    // the apps of the other hs2 members accept at once.
    for member in [&world.admin_b, &world.member2] {
        if listed(member, &space).await?.contains(&late.room) {
            member.accept_invite(&late.room, &via(member)).await?;
        }
    }
    let writer = &world.member1;
    writer.wait_encrypted(&late.room).await?;
    let early = writer.send_sessions(&late.room, "late-early", 2).await?;
    let listed = listed(applicant, &space).await?;
    report.check(
        "later channel: the member's app finds the room listed by the space before accepting",
        listed.contains(&late.room),
        json!({ "channel": late.key }),
    );
    applicant.accept_invite(&late.room, &via(applicant)).await?;
    writer.sees_joined(&late.room, &applicant.user_id).await?;
    let after = writer.send_sessions(&late.room, "late-after", 2).await?;
    let expected: BTreeSet<String> = early.iter().chain(after.iter()).cloned().collect();
    let (history, done) = applicant
        .read_until(&late.room, &expected, Duration::from_secs(120))
        .await?;
    report.check(
        "later channel: the member reads it, messages sent before accepting the invite included",
        done.is_some(),
        json!({ "read": history.bodies.intersection(&expected).count(), "expected": expected.len() }),
    );
    world.encrypted.entry(late.room.clone()).or_default().extend(expected);
    Ok(())
}

async fn set_history_visible(world: &World, visible: bool) -> Result<()> {
    let space = &world.community.space;
    let mut settings = world.owner.state(space, SETTINGS, "").await?.context("settings")?;
    settings["history_visible"] = json!(visible);
    world.owner.put_state(space, SETTINGS, "", &settings).await?;
    let want = if visible {
        HistoryVisibility::Shared
    } else {
        HistoryVisibility::Joined
    };
    for actor in [&world.admin_a, &world.admin_b] {
        for channel in world.community.chats() {
            let room = actor.room_in(&channel.room, RoomState::Joined, LONG).await?;
            wait_for("history visibility", LONG, || async {
                Ok((room.history_visibility_or_default() == want).then_some(()))
            })
            .await?;
        }
    }
    Ok(())
}

async fn scenario_history_off(world: &World, report: &mut Report) -> Result<()> {
    println!("\n== the owner turns off history for new members");
    set_history_visible(world, false).await?;
    let applicant = world.login("applicant-r", &HS1).await?;
    knock(&applicant, &world.admin_a, &world.community.space).await?;
    let since_ms = now_ms();
    let start = Instant::now();
    invite_space(&world.admin_a, &applicant.user_id, &world.community.space).await?;
    let order = world.community.invite_order();
    let invites = invite_channels(&world.admin_a, &applicant.user_id, &order, &world.captured).await?;
    let approve_s = secs(start.elapsed());
    tokio::time::sleep(Duration::from_secs(1)).await;
    let files = uploads(&world.admin_a, since_ms)?;
    let chats_without = invites
        .iter()
        .filter(|i| i.kind == "chat")
        .all(|i| i.outcome.starts_with("history not shared"));
    let others_with = invites
        .iter()
        .filter(|i| i.kind != "chat")
        .all(|i| i.outcome.starts_with("bundle"));
    report.record(
        "history_off.approver",
        json!({ "total_s": approve_s, "bundles": files.len(), "invites": invites_json(&invites) }),
    );
    report.check(
        "history off: no bundle for chat channels, bundles for announcements and group files",
        chats_without && others_with && files.len() == world.community.others().len(),
        json!({ "bundles": files.len() }),
    );
    accept(&applicant, &world.community, &order).await?;
    reads_everything(
        world,
        &applicant,
        &world.community.others(),
        report,
        "history off, announcements and files",
    )
    .await?;
    let mut no_keys = true;
    let mut detail = Vec::new();
    for channel in world.community.chats() {
        let history = applicant.read_history(&channel.room).await?;
        let encrypted_before = world.encrypted.get(&channel.room).map_or(0, BTreeSet::len);
        let read_before = history
            .bodies
            .iter()
            .filter(|b| world.encrypted.get(&channel.room).is_some_and(|s| s.contains(*b)))
            .count();
        if read_before > 0 {
            no_keys = false;
        }
        detail.push(json!({
            "channel": channel.key,
            "encrypted_before_join": encrypted_before,
            "readable": read_before,
            "undecryptable_served": history.undecryptable,
            "plain_served": history.plain,
        }));
    }
    report.check(
        "history off: none of the encrypted chat messages from before joining can be read",
        no_keys,
        json!({ "first_channels": detail.iter().take(3).cloned().collect::<Vec<_>>() }),
    );
    let chat = world.community.chats()[0].clone();
    world.member1.sees_joined(&chat.room, &applicant.user_id).await?;
    let after = world.member1.send_sessions(&chat.room, "after-r", 1).await?;
    let (_, done) = applicant
        .read_until(&chat.room, &after.iter().cloned().collect(), Duration::from_secs(60))
        .await?;
    report.check(
        "history off: messages after joining are readable",
        done.is_some(),
        json!({}),
    );
    set_history_visible(world, true).await?;
    Ok(())
}

async fn scenario_complete(world: &World, report: &mut Report) -> Result<()> {
    println!("\n== the approver goes offline half way; another admin completes the invites");
    let applicant = world.login("applicant-q", &HS2).await?;
    knock(&applicant, &world.admin_a, &world.community.space).await?;
    let order = world.community.invite_order();
    let split = world.community.others().len() + (world.community.chats().len() / 2).clamp(1, 5);
    invite_space(&world.admin_a, &applicant.user_id, &world.community.space).await?;
    invite_channels(&world.admin_a, &applicant.user_id, &order[..split], &world.captured).await?;
    world.admin_a.stop_sync();
    accept(&applicant, &world.community, &order[..split]).await?;

    let rest: BTreeSet<String> = order[split..].iter().map(|c| c.key.clone()).collect();
    let t = Instant::now();
    let listed_rest = wait_for("the waiting list", LONG, || async {
        let waiting = pending(&world.admin_b, &world.community.space).await?;
        Ok(waiting.get(applicant.id()).filter(|keys| **keys == rest).cloned())
    })
    .await;
    report.check(
        "complete: the reconciler lists the channels still to invite",
        listed_rest.is_ok(),
        json!({ "expected": rest.len(), "seconds": secs(t.elapsed()) }),
    );

    // Admin B's app: what the waiting list names, in the approval order.
    let waiting = pending(&world.admin_b, &world.community.space).await?;
    let keys = waiting.get(applicant.id()).cloned().unwrap_or_default();
    let todo: Vec<Channel> = order.iter().filter(|c| keys.contains(&c.key)).cloned().collect();
    let since_ms = now_ms();
    let start = Instant::now();
    let invites = invite_channels(&world.admin_b, &applicant.user_id, &todo, &world.captured).await?;
    let complete_s = secs(start.elapsed());
    tokio::time::sleep(Duration::from_secs(1)).await;
    let files = uploads(&world.admin_b, since_ms)?;
    report.record(
        "complete.other_admin",
        json!({
            "channels": todo.len(),
            "total_s": complete_s,
            "bundles": files.len(),
            "bundle_bytes": summary(&files.iter().map(|f| f.1 as f64).collect::<Vec<_>>()),
            "invites": invites_json(&invites),
        }),
    );
    for channel in &todo {
        applicant.accept_invite(&channel.room, &via(&applicant)).await?;
    }
    reads_everything(world, &applicant, &order, report, "completed by another admin").await?;
    let cleared = wait_for("an empty waiting list for the member", LONG, || async {
        let waiting = pending(&world.admin_b, &world.community.space).await?;
        Ok((!waiting.contains_key(applicant.id())).then_some(()))
    })
    .await;
    report.check(
        "complete: the member leaves the waiting list",
        cleared.is_ok(),
        json!({}),
    );
    world.admin_a.start_sync();
    Ok(())
}

async fn scenario_fallback(world: &World, report: &mut Report) -> Result<()> {
    println!("\n== nobody completes the invites: the member joins the chat channels after 24 h");
    let applicant = world.login("applicant-f", &HS2).await?;
    knock(&applicant, &world.admin_b, &world.community.space).await?;
    invite_space(&world.admin_b, &applicant.user_id, &world.community.space).await?;
    applicant
        .accept_invite(&world.community.space, &via(&applicant))
        .await?;
    let everything: BTreeSet<String> = world.community.channels.iter().map(|c| c.key.clone()).collect();
    let waiting = wait_for("the member on the waiting list", LONG, || async {
        let waiting = pending(&world.admin_b, &world.community.space).await?;
        Ok(waiting.get(applicant.id()).filter(|keys| **keys == everything).cloned())
    })
    .await;
    report.check(
        "fallback: after joining the space the member waits for every channel",
        waiting.is_ok(),
        json!({ "channels": everything.len() }),
    );

    // 24 hours later (the app's clock; not waited here): chat channels only.
    let listed = listed(&applicant, &world.community.space).await?;
    let mut too_early = 0;
    for channel in world.community.chats() {
        if listed.contains(&channel.room) {
            too_early += applicant.self_join(&channel.room, via_str(&applicant)).await?.too_early;
        }
    }
    let chat = world.community.chats()[0].clone();
    applicant.room_in(&chat.room, RoomState::Joined, LONG).await?;
    world.member1.sees_joined(&chat.room, &applicant.user_id).await?;
    let after = world.member1.send_sessions(&chat.room, "after-f", 1).await?;
    let (history, done) = applicant
        .read_until(&chat.room, &after.iter().cloned().collect(), Duration::from_secs(60))
        .await?;
    let before = world.encrypted.get(&chat.room).cloned().unwrap_or_default();
    let read_before = history.bodies.intersection(&before).count();
    report.check(
        "fallback: in a chat channel joined without an invite, only messages after joining are readable",
        done.is_some() && read_before == 0,
        json!({
            "encrypted_before_join": before.len(),
            "readable_before_join": read_before,
            "undecryptable_served": history.undecryptable,
            "plain_from_open_days_served": history.plain,
            "remote_joins_refused_too_early": too_early,
        }),
    );
    let others: BTreeSet<String> = world.community.others().iter().map(|c| c.key.clone()).collect();
    let left = wait_for("announcements and files still waiting", LONG, || async {
        let waiting = pending(&world.admin_b, &world.community.space).await?;
        Ok(waiting.get(applicant.id()).filter(|keys| **keys == others).cloned())
    })
    .await;
    report.check(
        "fallback: announcements and group files keep waiting for an admin",
        left.is_ok(),
        json!({ "waiting": others }),
    );
    let todo = world.community.others();
    invite_channels(&world.admin_b, &applicant.user_id, &todo, &world.captured).await?;
    for channel in &todo {
        applicant.accept_invite(&channel.room, &via(&applicant)).await?;
    }
    reads_everything(
        world,
        &applicant,
        &todo,
        report,
        "fallback, announcements and files once completed",
    )
    .await?;
    Ok(())
}

async fn scenario_adversary(world: &World, report: &mut Report) -> Result<()> {
    println!("\n== the server operator gives the service account a device with keys");
    let row = sql(
        &HS1,
        "SELECT user_id, device_id, access_token FROM usir_common_service_account",
    )?;
    let mut parts = row.split('|');
    let (user, device, token) = (
        parts.next().context("service user")?.to_owned(),
        parts.next().context("service device")?.to_owned(),
        parts.next().context("service token")?.to_owned(),
    );
    let keys_before = sql(
        &HS1,
        &format!("SELECT count(*) FROM e2e_device_keys_json WHERE user_id = '{user}' AND device_id = '{device}'"),
    )?;
    report.check(
        "adversary: normally the service device has no keys, so nobody can encrypt for it",
        keys_before == "0",
        json!({ "device_keys": keys_before }),
    );
    if keys_before != "0" {
        // An earlier run gave the device keys; tools/dev/env.sh reset starts over.
        report.record("adversary.skipped", json!("the service device already has keys"));
        return Ok(());
    }

    // A bundle the service account can fetch: it is a member of the server.
    let bundle = sql(
        &HS1,
        &format!(
            "SELECT media_id FROM local_media_repository WHERE user_id = '{}' ORDER BY created_ts DESC LIMIT 1",
            world.admin_a.id()
        ),
    )?;

    let service = Actor::restore("service", &HS1, &user, &device, token).await?;
    service
        .client
        .encryption()
        .bootstrap_cross_signing_if_needed(None)
        .await
        .ok();
    service.start_sync();
    let keys_after = sql(
        &HS1,
        &format!("SELECT count(*) FROM e2e_device_keys_json WHERE user_id = '{user}' AND device_id = '{device}'"),
    )?;
    report.record("adversary.service_device_keys_uploaded", json!(keys_after));

    // Members' apps learn about the new device; then new messages.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let chat = world.community.chats()[0].clone();
    let announcements = world.community.others()[0].clone();
    let mut sent = BTreeSet::new();
    sent.extend(world.member1.send_sessions(&chat.room, "adv", 1).await?);
    sent.extend(world.member2.send_sessions(&chat.room, "adv", 1).await?);
    sent.extend(world.owner.send_sessions(&announcements.room, "adv", 1).await?);
    tokio::time::sleep(Duration::from_secs(5)).await;
    let mut readable = BTreeSet::new();
    for room in [&chat.room, &announcements.room] {
        service.room_in(room, RoomState::Joined, LONG).await?;
        let (history, _) = service.read_until(room, &sent, Duration::from_secs(20)).await?;
        readable.extend(history.bodies.intersection(&sent).cloned());
    }
    report.check(
        "adversary: the service account cannot read new messages after the operator gives it a cross-signed device",
        readable.is_empty(),
        json!({
            "sent": sent.len(),
            "read_by_service": readable.len(),
            "note": "plain matrix-sdk shares room keys with every cross-signed device of every member; \
                     excluding the rooms' creator is WP3's key-recipient rule (C2)",
        }),
    );

    // The bundle of an invite: the service account can download the file but
    // not decrypt it; the key went only to the invitee's devices.
    let mut bundle_readable = None;
    if !bundle.is_empty() {
        let (status, body) = service
            .call(
                "GET",
                &format!("/_matrix/client/v1/media/download/{}/{bundle}", HS1.name),
                None,
            )
            .await?;
        let raw = sql(
            &HS1,
            &format!("SELECT media_length FROM local_media_repository WHERE media_id = '{bundle}'"),
        )?;
        bundle_readable = Some(status == 200 && body != Value::Null);
        report.record(
            "adversary.bundle_download",
            json!({ "status": status, "parsed_as_json": body != Value::Null, "bytes": raw }),
        );
    }
    report.check(
        "adversary: a key bundle fetched by the service account is ciphertext",
        bundle_readable != Some(true),
        json!({ "bundle": !bundle.is_empty() }),
    );
    let bundles_to_service = sql(
        &HS1,
        &format!(
            "SELECT count(*) FROM device_inbox WHERE user_id = '{user}' AND message_json LIKE '%m.room_key_bundle%'"
        ),
    )?;
    report.record(
        "adversary.unencrypted_bundle_messages_for_service",
        json!(bundles_to_service),
    );
    service.stop_sync();
    Ok(())
}

/// Joint run with verification 06 (retention, file expiry and quota).
async fn scenario_quota(world: &World, report: &mut Report) -> Result<()> {
    println!("\n== with WP2's file rules: daily budget and expiry of system files");
    let usage = sql(
        world.admin_a.server,
        &format!(
            "SELECT coalesce(sum(bytes), 0) FROM usir_media_system_usage WHERE user_id = '{}'",
            world.admin_a.id()
        ),
    )?;
    let uploaded = sql(
        world.admin_a.server,
        &format!(
            "SELECT coalesce(sum(s.size), 0), count(*) FROM usir_media_system s JOIN local_media_repository m \
             ON m.media_id = s.media_id WHERE m.user_id = '{}'",
            world.admin_a.id()
        ),
    )?;
    report.record(
        "quota.approver_system_usage",
        json!({ "usage_bytes": usage, "files": uploaded }),
    );

    // An invite left for more than media.system_days: the bundle is gone.
    let late = world.login("applicant-y", &HS1).await?;
    knock(&late, &world.admin_a, &world.community.space).await?;
    let since_ms = now_ms();
    invite_space(&world.admin_a, &late.user_id, &world.community.space).await?;
    let first = world.community.others()[0].clone();
    invite_channels(
        &world.admin_a,
        &late.user_id,
        std::slice::from_ref(&first),
        &world.captured,
    )
    .await?;
    let files = uploads(&world.admin_a, since_ms)?;
    let old = now_ms() - 31 * 86_400_000;
    for (media, _, _) in &files {
        sql(
            &HS1,
            &format!("UPDATE usir_media_system SET uploaded_ts = {old} WHERE media_id = '{media}'"),
        )?;
    }
    env::restart(&HS1).await?;
    let gone = wait_for("the expired bundle deleted", Duration::from_secs(60), || async {
        let left = files
            .iter()
            .map(|(media, _, _)| {
                sql(
                    &HS1,
                    &format!("SELECT count(*) FROM usir_media_system WHERE media_id = '{media}'"),
                )
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(left.iter().all(|n| n == "0").then_some(()))
    })
    .await;
    report.check(
        "quota: a bundle older than media.system_days is deleted",
        gone.is_ok(),
        json!({ "files": files.len() }),
    );
    late.accept_invite(&world.community.space, &[]).await?;
    late.accept_invite(&first.room, &[]).await?;
    let expected = world.expected(&first.room);
    let (history, _) = late.read_until(&first.room, &expected, Duration::from_secs(20)).await?;
    let encrypted = world.encrypted.get(&first.room).cloned().unwrap_or_default();
    report.check(
        "quota: accepting after the bundle expired gives no history (as designed: accept within media.system_days)",
        history.bodies.intersection(&encrypted).count() == 0,
        json!({ "readable": history.bodies.intersection(&encrypted).count(), "encrypted": encrypted.len() }),
    );

    // The daily budget runs out: the SDK's invite fails as a whole.
    let today = now_ms() / 86_400_000 * 86_400_000;
    let used: u64 = sql(
        &HS1,
        &format!(
            "SELECT coalesce(max(bytes), 0) FROM usir_media_system_usage WHERE user_id = '{}' AND day_ts = {today}",
            world.admin_a.id()
        ),
    )?
    .parse()
    .unwrap_or(0);
    env::set_tunables(&HS1, &[("media.system_daily_bytes", Some(json!(used + 100)))]).await?;
    let blocked = world.login("applicant-x", &HS1).await?;
    knock(&blocked, &world.admin_a, &world.community.space).await?;
    invite_space(&world.admin_a, &blocked.user_id, &world.community.space).await?;
    let room = world.admin_a.room_in(&first.room, RoomState::Joined, LONG).await?;
    let outcome = room.invite_user_by_id(&blocked.user_id).await;
    let membership = world.admin_a.membership(&first.room, blocked.id()).await?;
    report.check(
        "quota: past the daily budget the bundle upload is refused and the invite is not sent",
        outcome.is_err() && membership.as_deref() != Some("invite"),
        json!({
            "error": outcome.err().map(|e| e.to_string()),
            "membership": membership,
        }),
    );
    env::set_tunables(&HS1, &[("media.system_daily_bytes", None)]).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Scale: one channel, growing history

async fn scenario_scale(args: &Args, report: &mut Report, captured: Captured) -> Result<()> {
    println!("\n== bundle size and time against the number of sessions in one channel");
    let s = &args.stamp;
    let owner = Actor::login("owner", &HS1, &format!("v05sowner{s}")).await?;
    let admin = Actor::login("admin", &HS1, &format!("v05sadmin{s}")).await?;
    let mut writers = Vec::new();
    for i in 0..args.senders {
        writers.push(Actor::login(&format!("writer{i}"), &HS1, &format!("v05swriter{i}{s}")).await?);
    }
    let created = owner
        .ok(
            "POST",
            "/_usir/client/v1/communities",
            Some(&json!({ "v": 1, "name": "验证05规模", "join_mode": "open" })),
        )
        .await?;
    let space = room_id(&created["space_id"])?;
    let community = load_community(&owner, &space, 3).await?;
    let general = community.by_key("general").context("general")?.clone();
    for member in std::iter::once(&admin).chain(writers.iter()) {
        member.self_join(&space, None).await?;
        member.room_in(&general.room, RoomState::Joined, LONG).await?;
    }
    owner
        .put_state(&space, ROLES, "", &json!({ "v": 1, "admins": [admin.id()] }))
        .await?;
    let mut settings = owner.state(&space, SETTINGS, "").await?.context("settings")?;
    settings["join_mode"] = json!("approval");
    owner.put_state(&space, SETTINGS, "", &settings).await?;
    for actor in std::iter::once(&admin).chain(writers.iter()) {
        actor.wait_encrypted(&general.room).await?;
    }

    let mut sent: BTreeSet<String> = BTreeSet::new();
    let mut levels = Vec::new();
    for (step, &level) in args.levels.iter().enumerate() {
        let missing = level.saturating_sub(sent.len());
        let t = Instant::now();
        let jobs = writers.iter().enumerate().map(|(i, w)| {
            let share = missing / writers.len() + usize::from(i < missing % writers.len());
            let room = general.room.clone();
            async move { w.send_sessions(&room, &format!("scale{step}"), share).await }
        });
        for bodies in try_join_all(jobs).await? {
            sent.extend(bodies);
        }
        let send_s = secs(t.elapsed());
        let t = Instant::now();
        let (_, done) = admin
            .read_until(&general.room, &sent, Duration::from_secs(1800))
            .await?;
        if done.is_none() {
            bail!("the admin did not get every key at {level}");
        }
        let admin_ready_s = secs(t.elapsed());

        let applicant = Actor::login(&format!("applicant{step}"), &HS1, &format!("v05sapplicant{step}{s}")).await?;
        knock(&applicant, &admin, &space).await?;
        invite_space(&admin, &applicant.user_id, &space).await?;
        let since_ms = now_ms();
        let start = Instant::now();
        let invites = invite_channels(&admin, &applicant.user_id, std::slice::from_ref(&general), &captured).await?;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let files = uploads(&admin, since_ms)?;
        let keys = captured.uploads(start, general.room.as_str());
        applicant.accept_invite(&space, &[]).await?;
        // Give the bundle time to arrive, so that joining imports it.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let join_s = applicant.accept_invite(&general.room, &[]).await?;
        let (history, done) = applicant
            .read_until(&general.room, &sent, Duration::from_secs(1800))
            .await?;
        let entry = json!({
            "sessions": sent.len(),
            "send_s": send_s,
            "admin_ready_s": admin_ready_s,
            "invite_s": invites[0].seconds,
            "bundle_bytes": files.first().map(|f| f.1),
            "bytes_per_key": files.first().map(|f| (f.1 as f64 / sent.len().max(1) as f64).round()),
            "keys": keys.first().map(|k| k.0),
            "withheld": keys.first().map(|k| k.1),
            "join_with_import_s": secs(join_s),
            "readable_after_s": done.map(secs),
            "read": history.bodies.intersection(&sent).count(),
        });
        report.record(&format!("scale.level{step}"), entry.clone());
        levels.push(entry);
        report.check(
            &format!("scale: the new member reads all {} sessions", sent.len()),
            done.is_some(),
            json!({}),
        );
    }
    report.record("scale.levels", Value::Array(levels));
    Ok(())
}

// ---------------------------------------------------------------------------

fn init_tracing() -> Captured {
    let captured = Captured::default();
    let capture =
        CaptureLayer(captured.clone()).with_filter(Targets::new().with_target(capture::TARGET, LevelFilter::DEBUG));
    // The SDK logs expected 404s (account data not set yet) and rooms its
    // latest-event cache has not seen yet as errors; leave those out.
    let logs = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(
            Targets::new()
                .with_default(LevelFilter::ERROR)
                .with_target("matrix_sdk::http_client", LevelFilter::OFF)
                .with_target("matrix_sdk::latest_events", LevelFilter::OFF),
        );
    tracing_subscriber::registry().with(capture).with(logs).init();
    captured
}

#[tokio::main(flavor = "multi_thread", worker_threads = 8)]
async fn main() -> Result<()> {
    let args = Args::parse()?;
    let captured = init_tracing();
    let mut report = Report::default();
    let started = Instant::now();
    let outcome: Result<()> = async {
        match args.scenario.as_str() {
            "main" => {
                let mut world = setup(&args, &mut report, captured).await?;
                let applicant = scenario_approve(&world, &mut report).await?;
                scenario_late_channel(&mut world, &applicant, &mut report).await?;
                scenario_history_off(&world, &mut report).await?;
                scenario_complete(&world, &mut report).await?;
                scenario_fallback(&world, &mut report).await?;
                scenario_adversary(&world, &mut report).await?;
                scenario_quota(&world, &mut report).await?;
                Ok(())
            }
            "scale" => scenario_scale(&args, &mut report, captured).await,
            "keyrule" => keyrule::scenario_key_rule(&args, &mut report).await,
            "cutoff" => cutoff::scenario_cutoff(&args, &mut report).await,
            other => bail!("unknown scenario {other} (main, scale, keyrule, cutoff)"),
        }
    }
    .await;
    if let Err(e) = &outcome {
        report.check("run completed", false, json!(format!("{e:#}")));
    }
    report.record("run_s", json!(secs(started.elapsed())));
    let json = serde_json::to_string_pretty(&report.to_json(&args))?;
    match &args.out {
        Some(path) => std::fs::write(path, &json)?,
        None => println!("{json}"),
    }
    let failed = report.checks.iter().filter(|c| c["ok"] == false).count();
    println!("\n{} checks, {failed} failed", report.checks.len());
    // Leave the sync tasks behind.
    std::process::exit(if outcome.is_ok() { 0 } else { 1 });
}
