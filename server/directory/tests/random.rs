// SPDX-License-Identifier: AGPL-3.0-only

//! Servers that list, change and hide communities, that are down and come back, answers
//! that take long, and operators who decide meanwhile, all at random. After every step the
//! directory shows what a simple model of it says it should.
//!
//! The seeds are fixed. Others run with `USIR_DIRECTORY_SEEDS=100..120`.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use usir_directory::store::Operator;

use common::*;

const SEEDS: std::ops::Range<u64> = 0..6;
const STEPS: usize = 200;

const SERVERS: [&str; 2] = ["hs1.example", "hs2.example"];
/// Submissions that are pulled at once at the same time; further ones wait for the worker.
const PLACES: usize = 3;
/// What the operators sometimes look for.
const KEYWORD: &str = "赌";
const NAMES: [&str; 6] = [
    "围棋社",
    "合唱团",
    "登山队",
    "摄影协会",
    "赌石交流",
    "賭馬消息",
];
/// The names that have the keyword, one of them in traditional characters.
const MATCHING: std::ops::RangeInclusive<usize> = 4..=5;

const MINUTE_MS: i64 = 60 * 1000;
/// `recheck.lease_ms`: as long as this a pull that nobody finishes keeps the next one.
const LEASE_MS: i64 = 5 * MINUTE_MS;

/// What a server says about a community.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Said {
    /// Listed, under this one of the names.
    Listed(usize),
    NotListed,
    /// Listed with a card that breaks the rules.
    Broken,
    /// An error, or no answer.
    Failed,
}

impl Said {
    fn answer(self, space: &Space) -> Answer {
        let card = |name, tags: &[&str]| card(space, name, "", "other", tags, 3);
        match self {
            Said::Listed(name) => listed(space, card(NAMES[name], &["周末"])),
            Said::NotListed => Answer::Status(404),
            Said::Broken => listed(space, card("没有标签", &[])),
            Said::Failed => Answer::Status(500),
        }
    }
}

/// What the directory makes of a community.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Not at all: unknown, waiting for its first pull, or delisted.
    No,
    Listed,
    /// Held back for the operators.
    Held,
    Removed,
    ServerRefused,
}

struct Community {
    space: Space,
    server: usize,
    /// What its server says now, while it is up.
    says: Said,
    shown: Shown,
    /// The name that the directory has.
    name: usize,
    approved: Option<usize>,
    /// The pull whose answer counts: what an earlier one brings changes nothing any more.
    counts: u64,
    /// The pull that came in last, and whether it got no answer.
    last: (u64, bool),
    failing_since: Option<i64>,
    /// The worker is to pull it as soon as it looks.
    due: bool,
}

impl Community {
    /// A pull comes in. Whether it counts.
    fn arrives(&mut self, pull: u64, said: Said, filtered: bool, now: i64) -> bool {
        if matches!(self.shown, Shown::Removed | Shown::ServerRefused) || pull < self.counts {
            return false;
        }
        self.last = (pull, said == Said::Failed);
        if said == Said::Failed {
            if matches!(self.shown, Shown::Listed | Shown::Held) {
                let since = *self.failing_since.get_or_insert(now);
                if now - since >= 7 * DAY_MS {
                    self.shown = Shown::No;
                }
            }
            return true;
        }
        self.counts = pull;
        self.failing_since = None;
        self.shown = Shown::No;
        if let Said::Listed(name) = said {
            self.name = name;
            self.shown = Shown::Listed;
            self.filter(filtered);
        }
        true
    }

    fn filter(&mut self, filtered: bool) {
        let matches = filtered && MATCHING.contains(&self.name);
        if self.shown == Shown::Listed && matches && self.approved != Some(self.name) {
            self.shown = Shown::Held;
        }
    }
}

/// A submission whose pull has its answer and does not bring it yet.
struct Late {
    community: usize,
    pull: u64,
    said: Said,
    gate: Gate,
    answer: JoinHandle<u16>,
}

struct Walk {
    rng: StdRng,
    dir: TestDirectory,
    servers: Vec<FakeHomeserver>,
    down: [bool; 2],
    refused: [bool; 2],
    filtered: bool,
    communities: Vec<Community>,
    late: Vec<Late>,
    /// The pulls begun so far.
    pulls: u64,
    /// The steps so far, for whoever looks into a failure.
    story: String,
}

impl Walk {
    async fn start(seed: u64) -> Walk {
        let mut servers = Vec::new();
        for name in SERVERS {
            servers.push(FakeHomeserver::start(name).await);
        }
        let config = format!(
            "[server]\ntrusted_proxy_hops = 1\nsubmit_wait_ms = 120000\n\
             [limits]\nimmediate_pulls = {PLACES}\nimmediate_pulls_per_caller = {PLACES}\n\
             requests_per_caller_per_minute = 1000000\nsubmit_per_caller_per_hour = 1000000\n\
             submit_per_server_per_hour = 1000000\n\
             [fetch]\ntimeout_ms = 120000\n\
             [recheck]\npull_timeout_ms = 120000\nlease_ms = {LEASE_MS}\n{}",
            admin_config()
        );
        let servers_now: Vec<&FakeHomeserver> = servers.iter().collect();
        let dir = TestDirectory::with_homeservers(&servers_now, &config).await;
        // One on each server: so what overlaps is often about the same one.
        let communities = SERVERS.iter().enumerate().map(|(server, name)| Community {
            space: space(name, 1),
            server,
            says: Said::NotListed,
            shown: Shown::No,
            name: 0,
            approved: None,
            counts: 0,
            last: (0, false),
            failing_since: None,
            due: false,
        });
        Walk {
            rng: StdRng::seed_from_u64(seed),
            dir,
            communities: communities.collect(),
            servers,
            down: [false; 2],
            refused: [false; 2],
            filtered: false,
            late: Vec::new(),
            pulls: 0,
            story: format!("seed {seed}"),
        }
    }

    fn tell(&mut self, step: &str) {
        let _ = write!(self.story, "\n  {step}");
    }

    fn now(&self) -> i64 {
        use usir_directory::clock::Clock as _;
        self.dir.clock.now_ms()
    }

    fn by_operator(&self) -> Operator<'static> {
        Operator {
            now: self.now(),
            ..by_operator()
        }
    }

    /// What a request for the community's listing gets now.
    fn said(&self, i: usize) -> Said {
        let c = &self.communities[i];
        if self.down[c.server] {
            Said::Failed
        } else {
            c.says
        }
    }

    /// Its server says something else from now on.
    fn says(&mut self, i: usize, says: Said) {
        self.tell(&format!("{i} is {says:?}"));
        let c = &mut self.communities[i];
        c.says = says;
        self.servers[c.server].answer(&c.space.id, says.answer(&c.space));
    }

    /// Anyone submits it.
    async fn submit(&mut self, i: usize) {
        let said = self.said(i);
        let c = &self.communities[i];
        let got = self.dir.submit(SERVERS[c.server], &c.space.id).await;
        self.tell(&format!("{i} is submitted: {got:?}"));
        let now = self.now();
        let c = &mut self.communities[i];
        let expected = if self.refused[c.server] || c.shown == Shown::Removed {
            403
        } else if self.late.len() == PLACES {
            c.due = true;
            assert_eq!(got.1, json!({"v": 1}), "{}", self.story);
            202
        } else {
            self.pulls += 1;
            c.due = false;
            assert!(c.arrives(self.pulls, said, self.filtered, now));
            let (status, result) = match said {
                Said::Listed(_) => (202, "taken"),
                Said::NotListed => (202, "not_listed"),
                Said::Failed => (202, "unreachable"),
                Said::Broken => (403, ""),
            };
            if status == 202 {
                assert_eq!(got.1["result"], result, "{}", self.story);
            }
            status
        };
        assert_eq!(got.0, expected, "{}", self.story);
    }

    /// Anyone submits it; its server answers as it does now, but the answer takes long.
    async fn submit_late(&mut self, i: usize) {
        let said = self.said(i);
        let c = &mut self.communities[i];
        if self.refused[c.server] || c.shown == Shown::Removed || self.late.len() == PLACES {
            return;
        }
        let server = &self.servers[c.server];
        let gate = Gate::closed();
        let before = server.requests();
        server.set_down(false);
        server.answer(&c.space.id, gate.hold(said.answer(&c.space)));
        let answer = self
            .dir
            .submitting("192.0.2.1", SERVERS[c.server], &c.space.id);
        eventually("it is being pulled", async || server.requests() > before).await;
        server.answer(&c.space.id, c.says.answer(&c.space));
        server.set_down(self.down[c.server]);
        self.pulls += 1;
        c.due = false;
        self.late.push(Late {
            community: i,
            pull: self.pulls,
            said,
            gate,
            answer,
        });
        self.tell(&format!("{i} is submitted, {said:?} comes late"));
    }

    /// One of the late answers comes.
    async fn arrive_late(&mut self) {
        if self.late.is_empty() {
            return;
        }
        let late = self
            .late
            .swap_remove(self.rng.random_range(0..self.late.len()));
        late.gate.open();
        let got = late.answer.await.expect("answer");
        let (i, now) = (late.community, self.now());
        let counts = self.communities[i].arrives(late.pull, late.said, self.filtered, now);
        self.tell(&format!("{i}: {:?} arrives: {got}", late.said));
        let refused = counts && late.said == Said::Broken;
        assert_eq!(got, if refused { 403 } else { 202 }, "{}", self.story);
    }

    /// Time passes, and the worker pulls what is due.
    async fn pass(&mut self, ms: i64) {
        let before: Vec<usize> = self.servers.iter().map(FakeHomeserver::requests).collect();
        self.dir.advance(ms).await;
        let now = self.now();
        let mut pulled = Vec::new();
        for (server, before) in self.servers.iter().zip(before) {
            for id in &server.asked()[before..] {
                let i = self.communities.iter().position(|c| c.space.id == *id);
                pulled.push(i.expect("one of them"));
            }
        }
        self.tell(&format!("{} min pass, pulled: {pulled:?}", ms / MINUTE_MS));
        for i in pulled {
            let said = self.said(i);
            self.pulls += 1;
            self.communities[i].due = false;
            let counts = self.communities[i].arrives(self.pulls, said, self.filtered, now);
            assert!(counts, "{i}\n{}", self.story);
        }
        for (i, c) in self.communities.iter_mut().enumerate() {
            // One that was never listed is not asked about while its server is down.
            let (due, down) = (std::mem::take(&mut c.due), self.down[c.server]);
            assert!(!due || down, "{i} is due\n{}", self.story);
            if down {
                c.last.0 = self.pulls;
            }
        }
    }

    /// An operator removes it, or restores or approves it.
    async fn decide(&mut self, i: usize, listed: bool) {
        let by = self.by_operator();
        let c = &mut self.communities[i];
        let id = &c.space.id;
        let entry = self
            .dir
            .store
            .set_listed(SERVERS[c.server], id, listed, None, None, by)
            .await
            .expect("decision");
        let verb = if listed { "approves" } else { "removes" };
        let step = format!("an operator {verb} {i}: {:?}", entry.map(|e| e.status));
        if !step.ends_with("None") {
            match (listed, c.shown) {
                (false, _) => (c.shown, c.due) = (Shown::Removed, false),
                (true, Shown::Held) => {
                    c.shown = Shown::Listed;
                    c.approved = Some(c.name);
                }
                (true, Shown::Removed) if self.refused[c.server] => c.shown = Shown::ServerRefused,
                (true, Shown::Removed) => (c.shown, c.due) = (Shown::No, true),
                (true, _) => {}
            }
        }
        self.tell(&step);
    }

    /// An operator refuses a server, or lets it in again.
    async fn refuse(&mut self, server: usize, refused: bool) {
        self.tell(&format!("server {server} is refused: {refused}"));
        let mut known = Vec::new();
        for c in &self.communities {
            let status = self.dir.status(SERVERS[c.server], &c.space.id).await;
            known.push(status.is_some());
        }
        self.refused[server] = refused;
        let entries: Vec<String> = (0..SERVERS.len())
            .filter(|s| self.refused[*s])
            .map(|s| SERVERS[s].to_owned())
            .collect();
        self.dir
            .store
            .set_rejected_servers(&entries, self.by_operator())
            .await
            .expect("refused servers");
        for (c, known) in self.communities.iter_mut().zip(known) {
            if c.server != server || c.shown == Shown::Removed || !known {
                continue;
            }
            if refused {
                (c.shown, c.due) = (Shown::ServerRefused, false);
            } else if c.shown == Shown::ServerRefused {
                (c.shown, c.due) = (Shown::No, true);
            }
        }
    }

    /// An operator looks for the keyword from now on, or no longer.
    async fn filter(&mut self, filtered: bool) {
        self.tell(&format!("the keyword is looked for: {filtered}"));
        self.filtered = filtered;
        let keywords: Vec<String> = filtered.then(|| KEYWORD.to_owned()).into_iter().collect();
        self.dir
            .store
            .set_keywords(&keywords, self.by_operator())
            .await
            .expect("keywords");
        for c in &mut self.communities {
            c.filter(filtered);
        }
    }

    fn set_down(&mut self, server: usize, down: bool) {
        self.tell(&format!("server {server} is down: {down}"));
        self.down[server] = down;
        self.servers[server].set_down(down);
    }

    async fn step(&mut self) {
        let i = self.rng.random_range(0..self.communities.len());
        let server = self.rng.random_range(0..SERVERS.len());
        match self.rng.random_range(0..100) {
            0..16 => {
                let says = match self.rng.random_range(0..10) {
                    0..3 => Said::NotListed,
                    3 => Said::Broken,
                    _ => Said::Listed(self.rng.random_range(0..NAMES.len())),
                };
                self.says(i, says);
                if self.rng.random_bool(0.7) {
                    self.submit(i).await;
                }
            }
            16..26 => self.submit(i).await,
            26..44 => self.submit_late(i).await,
            44..58 => self.arrive_late().await,
            58..65 => self.set_down(server, !self.down[server]),
            65..69 => {
                self.decide(i, false).await;
                if self.rng.random() {
                    self.decide(i, true).await;
                }
            }
            69..75 => self.decide(i, true).await,
            75..79 => {
                self.refuse(server, !self.refused[server]).await;
                if self.refused[server] && self.rng.random() {
                    self.refuse(server, false).await;
                }
            }
            79..84 => self.filter(!self.filtered).await,
            _ => {
                let pause = [0, 10 * MINUTE_MS, HOUR_MS, DAY_MS, 3 * DAY_MS];
                let pause = pause[self.rng.random_range(0..pause.len())];
                self.pass(pause).await;
            }
        }
        self.check().await;
    }

    /// The directory shows what it should, finds it by its name, and looks again in time.
    async fn check(&mut self) {
        let now = self.now();
        let mut expected = BTreeMap::new();
        for (i, c) in self.communities.iter_mut().enumerate() {
            let entry = self.dir.store.entry(SERVERS[c.server], &c.space.id).await;
            let entry = entry.expect("entry");
            let status = entry.as_ref().map(|e| e.status.as_str());
            let statuses = match c.shown {
                Shown::No => [None, Some("pending"), Some("delisted"), Some("unreachable")],
                Shown::Listed => [Some("listed"); 4],
                Shown::Held => [Some("review"); 4],
                Shown::Removed => [Some("removed"); 4],
                Shown::ServerRefused => [Some("rejected_server"); 4],
            };
            assert!(
                statuses.contains(&status),
                "{i} is {status:?} and not {:?}\n{}",
                c.shown,
                self.story
            );
            // Forgotten or given up, and with it what was under way for it before that.
            let (last, failed) = c.last;
            if status.is_none() {
                let newer = self.late.iter().any(|l| l.community == i && l.pull > last);
                assert!(!newer, "{i} is forgotten too early\n{}", self.story);
                c.counts = self.pulls;
            } else if status == Some("delisted") && failed {
                c.counts = last;
            }
            let pause = match c.shown {
                _ if c.due => 0,
                Shown::Listed | Shown::Held if c.failing_since.is_some() => HOUR_MS,
                Shown::Listed | Shown::Held => DAY_MS,
                _ => i64::MAX - now,
            };
            let next = entry.and_then(|e| e.next_fetch_ts).unwrap_or(i64::MAX);
            assert!(next <= now + pause, "{i}: {next}\n{}", self.story);
            if c.shown == Shown::Listed {
                expected.insert(c.space.id.clone(), NAMES[c.name].to_owned());
            }
        }
        assert_eq!(self.search("").await, expected, "{}", self.story);
        let name = NAMES[self.rng.random_range(0..NAMES.len())];
        expected.retain(|_, shown| shown == name);
        assert_eq!(self.search(name).await, expected, "{name}\n{}", self.story);
    }

    /// The communities found, with their names.
    async fn search(&self, words: &str) -> BTreeMap<String, String> {
        let body = json!({"v": 1, "q": words});
        let (status, got) = self.dir.post("/v1/search", body).await;
        assert_eq!(status, 200, "{got}");
        let text = |card: &Value, key: &str| card[key].as_str().expect("text").to_owned();
        let items = got["items"].as_array().expect("items").iter();
        items
            .map(|c| (text(c, "space_id"), text(c, "name")))
            .collect()
    }

    /// Everything comes in and everybody is there again: the directory shows what the
    /// servers say.
    async fn settle(mut self) {
        while !self.late.is_empty() {
            self.arrive_late().await;
        }
        for server in 0..SERVERS.len() {
            self.set_down(server, false);
            self.refuse(server, false).await;
        }
        for i in 0..self.communities.len() {
            self.decide(i, true).await;
            self.submit(i).await;
            let c = &self.communities[i];
            let shown = matches!(c.shown, Shown::Listed | Shown::Held);
            let listed = matches!(c.says, Said::Listed(_));
            assert_eq!(shown, listed, "{i}\n{}", self.story);
        }
        self.check().await;
        self.dir.finish().await;
    }
}

fn seeds() -> std::ops::Range<u64> {
    let Ok(text) = std::env::var("USIR_DIRECTORY_SEEDS") else {
        return SEEDS;
    };
    let (from, to) = text.split_once("..").expect("FROM..TO");
    from.parse().expect("number")..to.parse().expect("number")
}

#[test]
fn it_shows_what_came_in_last() {
    for seeds in seeds().collect::<Vec<u64>>().chunks(6) {
        std::thread::scope(|threads| {
            for seed in seeds {
                threads.spawn(|| {
                    let runtime = tokio::runtime::Runtime::new().expect("runtime");
                    runtime.block_on(async {
                        let mut walk = Walk::start(*seed).await;
                        for _ in 0..STEPS {
                            walk.step().await;
                        }
                        walk.settle().await;
                    });
                });
            }
        });
    }
}
