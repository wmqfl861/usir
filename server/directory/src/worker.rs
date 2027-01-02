// SPDX-License-Identifier: AGPL-3.0-only

//! The pull worker: claims due fetches, pulls the listings, and writes what it
//! decided.
//!
//! The rules, from the requirements and contracts/http/directory.yaml:
//!
//! - A new submission is pulled at once. Valid listings are indexed, or held
//!   for manual review when a keyword matches. A refused or missing listing
//!   is forgotten; an unreachable server is tried a few more times.
//! - Listed and held communities are pulled again every day. A 404 delists at
//!   once. While the server is unreachable it is tried every hour; after
//!   seven days of that the community is delisted, but still tried daily for
//!   a while and listed again when its server answers.
//! - Anyone can submit, and a server that is slow on purpose costs a pull its
//!   whole time limit. So new submissions and the daily pulls have places of their
//!   own, and among each kind those go first that have not failed yet: a flood of
//!   the one does not hold up the other.
//! - A server says so when it is asked too often. What is due for it is spread then:
//!   after a day without the directory, all communities of a large server are due at
//!   once, and most of them would go on being turned away, hour after hour.
//! - Pulls of one community can overtake each other, and operators decide while one is
//!   under way. So a pull has a number: once one that began later has brought an answer,
//!   an earlier one says nothing any more. And its result is decided on the entry as it
//!   is when it comes in, not as it was when it began.
//! - Time comes from a [`Clock`], so the seven days can be compressed in
//!   tests.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::clock::Clock;
use crate::config::RecheckConfig;
use crate::fetch::{ASKED_TOO_OFTEN, Listing, ListingOutcome, ListingSource, ServerCheck};
use crate::store::{self, Claimed, Due, FetchUpdate, Status, Store};
use crate::text::KeywordFilter;

/// What a pull meant for the community, as the submitting server sees it.
/// Holding for review is not distinguished from listing, so that the result
/// of a submission does not reveal the keyword list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Processed {
    Listed,
    NotListed,
    Rejected(&'static str),
    Unreachable,
    /// The pull came too late to count (see [`Store::arrive`]).
    Late,
}

impl Processed {
    pub fn as_str(self) -> &'static str {
        match self {
            Processed::Listed => "listed",
            Processed::NotListed => "not_listed",
            Processed::Rejected(_) => "rejected",
            Processed::Unreachable => "unreachable",
            Processed::Late => "late",
        }
    }

    /// The result that the 202 of a submission names (`Submitted` in
    /// contracts/http/directory.yaml), if there is one, or the reason of its 403.
    pub fn answer(self) -> Result<Option<&'static str>, &'static str> {
        match self {
            Processed::Listed => Ok(Some("taken")),
            Processed::NotListed => Ok(Some("not_listed")),
            Processed::Unreachable => Ok(Some("unreachable")),
            Processed::Late => Ok(None),
            Processed::Rejected(reason) => Err(reason),
        }
    }
}

/// Reason stored when a community is delisted because the server says it is
/// not listed.
pub const REASON_NOT_LISTED: &str = "not_listed";
/// Reason stored when a community is delisted or dropped because its server
/// stayed unreachable.
pub const REASON_UNREACHABLE: &str = "unreachable";
/// Reason of the refusal when `GET /_usir/public/v1/version` does not show a
/// U社 server that serves listings.
pub const REASON_NOT_USIR_SERVER: &str = "not_usir_server";

/// How far apart the due pulls of a server go that says it is asked too often. A
/// server takes one a second from one address (`LISTING_LIMIT` in
/// server/synapse-modules/usir_synapse/directory/listing.py).
const SPREAD_MS: i64 = 2_000;

/// Decides what to write for one pull, with the entry as it is now. Pure, so the state
/// machine can be tested without a database or a network.
pub fn decide(
    entry: &Claimed,
    outcome: ListingOutcome,
    filter: &KeywordFilter,
    now: i64,
    config: &RecheckConfig,
) -> (FetchUpdate, Processed) {
    let forget_or_delist = |reason: &str| {
        if entry.status == Status::Pending && !entry.ever_listed {
            FetchUpdate::Drop
        } else {
            FetchUpdate::Delist {
                reason: reason.to_owned(),
            }
        }
    };
    match outcome {
        ListingOutcome::Listed(Listing { card, .. }) => {
            let approved =
                entry.approved_hash.as_deref() == Some(store::content_hash(&card).as_str());
            let hit = if approved {
                None
            } else {
                filter
                    .first_match(&store::card_texts(&card))
                    .map(str::to_owned)
            };
            let status = if hit.is_some() {
                Status::Review
            } else {
                Status::Listed
            };
            let update = FetchUpdate::Good {
                card,
                status,
                review_reason: hit,
                next_fetch_ts: now + config.interval_ms,
            };
            (update, Processed::Listed)
        }
        ListingOutcome::NotListed => (forget_or_delist(REASON_NOT_LISTED), Processed::NotListed),
        ListingOutcome::Invalid(reason) => (forget_or_delist(reason), Processed::Rejected(reason)),
        ListingOutcome::Unreachable(reason) => {
            let attempts = entry.attempts.saturating_add(1);
            let update = match entry.status {
                Status::Pending if attempts >= config.pending_attempts => {
                    forget_or_delist(REASON_UNREACHABLE)
                }
                // Delisted: by an earlier pull, while this one ran.
                Status::Pending | Status::Delisted => FetchUpdate::Unreachable {
                    status: Status::Pending,
                    attempts,
                    unreachable_since_ts: None,
                    next_fetch_ts: Some(now + config.pending_retry_ms),
                    reason,
                },
                Status::Listed | Status::Review => {
                    let since = entry.unreachable_since_ts.unwrap_or(now);
                    if now - since >= config.unreachable_delist_after_ms {
                        FetchUpdate::Unreachable {
                            status: Status::Unreachable,
                            attempts,
                            unreachable_since_ts: Some(since),
                            next_fetch_ts: Some(now + config.interval_ms),
                            reason,
                        }
                    } else {
                        FetchUpdate::Unreachable {
                            status: entry.status,
                            attempts,
                            unreachable_since_ts: Some(since),
                            next_fetch_ts: Some(
                                now + config.outage_retry_ms.min(config.interval_ms),
                            ),
                            reason,
                        }
                    }
                }
                Status::Unreachable => {
                    let since = entry.unreachable_since_ts.unwrap_or(now);
                    if now - since >= config.unreachable_retry_for_ms {
                        FetchUpdate::Delist {
                            reason: REASON_UNREACHABLE.to_owned(),
                        }
                    } else {
                        FetchUpdate::Unreachable {
                            status: Status::Unreachable,
                            attempts,
                            unreachable_since_ts: Some(since),
                            next_fetch_ts: Some(now + config.interval_ms),
                            reason,
                        }
                    }
                }
                // No pull arrives at these.
                Status::Removed | Status::RejectedServer => FetchUpdate::Delist {
                    reason: REASON_UNREACHABLE.to_owned(),
                },
            };
            (update, Processed::Unreachable)
        }
    }
}

/// What the worker does side by side, each with its own number of places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    /// Communities that were listed before.
    Known,
    /// New submissions.
    Submitted,
}

impl Lane {
    /// The groups of due fetches, in the order in which they go.
    fn groups(self) -> &'static [Due] {
        match self {
            Lane::Known => &[Due::Answering, Due::Failing],
            Lane::Submitted => &[Due::Submitted],
        }
    }
}

#[derive(Clone)]
pub struct Worker {
    store: Store,
    source: Arc<dyn ListingSource>,
    clock: Arc<dyn Clock>,
    config: RecheckConfig,
}

impl Worker {
    pub fn new(
        store: Store,
        source: Arc<dyn ListingSource>,
        clock: Arc<dyn Clock>,
        config: RecheckConfig,
    ) -> Self {
        Worker {
            store,
            source,
            clock,
            config,
        }
    }

    /// [`Worker::pull_listing`], which has many steps with time limits of their own,
    /// with one limit over all of them.
    async fn pull(&self, claimed: &Claimed) -> ListingOutcome {
        let limit = Duration::from_millis(self.config.pull_timeout_ms.unsigned_abs());
        match tokio::time::timeout(limit, self.pull_listing(claimed)).await {
            Ok(outcome) => outcome,
            Err(_) => ListingOutcome::Unreachable("timeout".into()),
        }
    }

    /// Pulls a listing. Before the first successful pull of a community the
    /// server must show that it runs the U社 module and serves listings.
    async fn pull_listing(&self, claimed: &Claimed) -> ListingOutcome {
        if !claimed.ever_listed {
            match self.source.check_server(&claimed.server_name).await {
                ServerCheck::ServesListings => {}
                ServerCheck::NotUsirServer => {
                    return ListingOutcome::Invalid(REASON_NOT_USIR_SERVER);
                }
                ServerCheck::Unreachable(reason) => return ListingOutcome::Unreachable(reason),
            }
        }
        self.source
            .fetch_listing(&claimed.server_name, &claimed.space_id)
            .await
    }

    /// How long a claimed fetch is left to whoever claimed it.
    pub fn lease_ms(&self) -> i64 {
        self.config.lease_ms
    }

    /// Whether a submission with this secret comes from the community's own server, which
    /// shows the hash of it in the listing. Nothing else of the listing is used.
    pub async fn is_own(&self, server_name: &str, space_id: &str, ask: &str) -> bool {
        match self.source.fetch_listing(server_name, space_id).await {
            ListingOutcome::Listed(listing) => listing.is_asked_with(ask),
            _ => false,
        }
    }

    /// Pulls one claimed community and writes the result.
    pub async fn process(&self, claimed: Claimed) -> Result<Processed, sqlx::Error> {
        let outcome = self.pull(&claimed).await;
        let now = self.clock.now_ms();
        let detail = match &outcome {
            ListingOutcome::Invalid(r) => Some((*r).to_owned()),
            ListingOutcome::Unreachable(r) => Some(r.clone()),
            _ => None,
        };
        if detail.as_deref() == Some(ASKED_TOO_OFTEN) {
            self.store
                .spread_due(&claimed.server_name, now, SPREAD_MS)
                .await?;
        }
        let server_name = claimed.server_name.as_str();
        let space_id = claimed.space_id.as_str();
        let Some(arrival) = self.store.arrive(&claimed).await? else {
            tracing::debug!(server_name, space_id, "a pull came too late");
            return Ok(Processed::Late);
        };
        let filter = KeywordFilter::new(&arrival.keywords);
        let (update, processed) = decide(&arrival.entry, outcome, &filter, now, &self.config);
        let before = arrival.entry.status;
        let after = arrival.write(now, update).await?;
        let changed = after != Some(before);
        let before = before.as_str();
        let after = after.map_or("forgotten", Status::as_str);
        let detail = detail.as_deref().unwrap_or("");
        if changed {
            tracing::info!(
                server_name,
                space_id,
                before,
                after,
                detail,
                "listing status changed"
            );
        } else {
            tracing::debug!(
                server_name,
                space_id,
                status = after,
                detail,
                "listing pulled"
            );
        }
        Ok(processed)
    }

    /// Pulls everything that is due now. Returns how many pulls ran.
    pub async fn run_once(&self) -> Result<usize, sqlx::Error> {
        let (known, submitted) = tokio::join!(
            self.drain(Lane::Known, || false),
            self.drain(Lane::Submitted, || false)
        );
        Ok(known? + submitted?)
    }

    fn places(&self, lane: Lane) -> usize {
        match lane {
            Lane::Known => self.config.concurrency,
            Lane::Submitted => self.config.pending_concurrency,
        }
    }

    /// Up to `limit` due fetches of a lane.
    async fn claim(&self, lane: Lane, limit: usize) -> Result<Vec<Claimed>, sqlx::Error> {
        let mut claimed = Vec::new();
        for which in lane.groups() {
            let missing = i64::try_from(limit - claimed.len()).unwrap_or(i64::MAX);
            if missing > 0 {
                let now = self.clock.now_ms();
                let lease_ms = self.config.lease_ms;
                claimed.extend(self.store.claim_due(*which, now, lease_ms, missing).await?);
            }
        }
        Ok(claimed)
    }

    /// Pulls what is due in one lane, so many at a time, until nothing is or `stop`
    /// says so. A slow server holds up only its own place: the next pull starts as soon
    /// as one is done, and while there is room, what becomes due meanwhile is looked for
    /// as often as when nothing runs. An error is returned once the running ones are
    /// done.
    async fn drain(&self, lane: Lane, stop: impl Fn() -> bool) -> Result<usize, sqlx::Error> {
        let places = self.places(lane);
        let mut tasks = JoinSet::new();
        let mut total = 0;
        let mut failed = None;
        loop {
            if tasks.len() < places && failed.is_none() && !stop() {
                match self.claim(lane, places - tasks.len()).await {
                    Ok(claimed) => {
                        total += claimed.len();
                        for claimed in claimed {
                            let worker = self.clone();
                            tasks.spawn(async move { worker.process(claimed).await });
                        }
                    }
                    Err(e) => failed = Some(e),
                }
            }
            let room = !tasks.is_empty() && tasks.len() < places;
            tokio::select! {
                done = tasks.join_next() => match done {
                    None => return failed.map_or(Ok(total), Err),
                    Some(Ok(Ok(_))) => {}
                    Some(Ok(Err(e))) => tracing::warn!(error = %e, "writing a pull result failed"),
                    Some(Err(e)) => tracing::warn!(error = %e, "a pull task failed"),
                },
                _ = tokio::time::sleep(self.tick()), if room => {}
            }
        }
    }

    fn tick(&self) -> Duration {
        Duration::from_millis(self.config.tick_ms)
    }

    /// Runs until `shutdown` turns true.
    pub async fn run(self, shutdown: watch::Receiver<bool>) {
        tokio::join!(
            self.run_lane(Lane::Known, shutdown.clone()),
            self.run_lane(Lane::Submitted, shutdown)
        );
    }

    async fn run_lane(&self, lane: Lane, mut shutdown: watch::Receiver<bool>) {
        loop {
            if *shutdown.borrow() {
                return;
            }
            if let Err(e) = self.drain(lane, || *shutdown.borrow()).await {
                tracing::warn!(error = %e, "pull round failed");
            }
            tokio::select! {
                _ = tokio::time::sleep(self.tick()) => {}
                _ = shutdown.changed() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Card;
    use crate::clock::DAY_MS;

    const HOUR: i64 = 60 * 60 * 1000;

    fn card(name: &str) -> Card {
        Card {
            server_name: "a.example".into(),
            space_id: "!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0".into(),
            name: name.into(),
            description: None,
            avatar: None,
            category: "games".into(),
            tags: vec!["桌游".into()],
            lang: "zh-Hans".into(),
            join_mode: "open".into(),
            member_count: 3,
            updated_ts: 1,
        }
    }

    fn listed(name: &str) -> ListingOutcome {
        ListingOutcome::Listed(Listing {
            card: card(name),
            ask_sha256: None,
        })
    }

    fn claimed(status: Status) -> Claimed {
        Claimed {
            server_name: "a.example".into(),
            space_id: "!aKRpQnmpLwVVu0chNx_wTdjlIUG6fyNDS8ijCpjjnv0".into(),
            status,
            attempts: 0,
            unreachable_since_ts: None,
            approved_hash: None,
            ever_listed: status != Status::Pending,
            pull: 1,
        }
    }

    fn config() -> RecheckConfig {
        RecheckConfig::default()
    }

    fn no_keywords() -> KeywordFilter {
        KeywordFilter::new(Vec::<String>::new())
    }

    #[test]
    fn valid_listings_are_listed_or_held() {
        let now = 10 * DAY_MS;
        let (update, processed) = decide(
            &claimed(Status::Pending),
            listed("桌游俱乐部"),
            &no_keywords(),
            now,
            &config(),
        );
        assert_eq!(processed, Processed::Listed);
        match update {
            FetchUpdate::Good {
                status,
                next_fetch_ts,
                review_reason,
                ..
            } => {
                assert_eq!(status, Status::Listed);
                assert_eq!(next_fetch_ts, now + DAY_MS);
                assert_eq!(review_reason, None);
            }
            other => panic!("unexpected {other:?}"),
        }
        let filter = KeywordFilter::new(["俱乐部"]);
        let (update, processed) = decide(
            &claimed(Status::Listed),
            listed("桌游俱乐部"),
            &filter,
            now,
            &config(),
        );
        // Held for review, but the submitter is not told.
        assert_eq!(processed, Processed::Listed);
        assert!(
            matches!(update, FetchUpdate::Good { status: Status::Review, review_reason: Some(ref r), .. } if r == "俱乐部")
        );
        // An operator approved exactly this content.
        let mut approved = claimed(Status::Review);
        approved.approved_hash = Some(store::content_hash(&card("桌游俱乐部")));
        let (update, _) = decide(&approved, listed("桌游俱乐部"), &filter, now, &config());
        assert!(matches!(
            update,
            FetchUpdate::Good {
                status: Status::Listed,
                ..
            }
        ));
        // Changed content needs a new approval.
        let (update, _) = decide(&approved, listed("桌游俱乐部 2"), &filter, now, &config());
        assert!(matches!(
            update,
            FetchUpdate::Good {
                status: Status::Review,
                ..
            }
        ));
    }

    #[test]
    fn not_listed_and_invalid() {
        let now = DAY_MS;
        let (update, p) = decide(
            &claimed(Status::Pending),
            ListingOutcome::NotListed,
            &no_keywords(),
            now,
            &config(),
        );
        assert!(matches!(update, FetchUpdate::Drop));
        assert_eq!(p, Processed::NotListed);
        let (update, _) = decide(
            &claimed(Status::Listed),
            ListingOutcome::NotListed,
            &no_keywords(),
            now,
            &config(),
        );
        assert!(
            matches!(update, FetchUpdate::Delist { ref reason } if reason == REASON_NOT_LISTED)
        );
        let (update, p) = decide(
            &claimed(Status::Pending),
            ListingOutcome::Invalid("create_event_hash_mismatch"),
            &no_keywords(),
            now,
            &config(),
        );
        assert!(matches!(update, FetchUpdate::Drop));
        assert_eq!(p, Processed::Rejected("create_event_hash_mismatch"));
        let (update, _) = decide(
            &claimed(Status::Review),
            ListingOutcome::Invalid("invite_only"),
            &no_keywords(),
            now,
            &config(),
        );
        assert!(matches!(update, FetchUpdate::Delist { ref reason } if reason == "invite_only"));
        // A resubmitted community that was listed before keeps its row.
        let mut resubmitted = claimed(Status::Pending);
        resubmitted.ever_listed = true;
        let (update, _) = decide(
            &resubmitted,
            ListingOutcome::NotListed,
            &no_keywords(),
            now,
            &config(),
        );
        assert!(matches!(update, FetchUpdate::Delist { .. }));
    }

    #[test]
    fn new_submissions_get_a_few_attempts() {
        let c = config();
        let mut entry = claimed(Status::Pending);
        let now = DAY_MS;
        for attempt in 1..c.pending_attempts {
            let (update, p) = decide(
                &entry,
                ListingOutcome::Unreachable("timeout".into()),
                &no_keywords(),
                now,
                &c,
            );
            assert_eq!(p, Processed::Unreachable);
            match update {
                FetchUpdate::Unreachable {
                    status,
                    attempts,
                    next_fetch_ts,
                    ..
                } => {
                    assert_eq!(status, Status::Pending);
                    assert_eq!(attempts, attempt);
                    assert_eq!(next_fetch_ts, Some(now + c.pending_retry_ms));
                }
                other => panic!("unexpected {other:?}"),
            }
            entry.attempts = attempt;
        }
        let (update, _) = decide(
            &entry,
            ListingOutcome::Unreachable("timeout".into()),
            &no_keywords(),
            now,
            &c,
        );
        assert!(matches!(update, FetchUpdate::Drop));
    }

    #[test]
    fn seven_days_unreachable_delists_and_recovery_relists() {
        let c = config();
        let start = 100 * DAY_MS;
        let mut entry = claimed(Status::Listed);
        // First failure starts the outage clock and retries hourly.
        let (update, _) = decide(
            &entry,
            ListingOutcome::Unreachable("timeout".into()),
            &no_keywords(),
            start,
            &c,
        );
        match update {
            FetchUpdate::Unreachable {
                status,
                unreachable_since_ts,
                next_fetch_ts,
                ..
            } => {
                assert_eq!(status, Status::Listed);
                assert_eq!(unreachable_since_ts, Some(start));
                assert_eq!(next_fetch_ts, Some(start + HOUR));
            }
            other => panic!("unexpected {other:?}"),
        }
        entry.unreachable_since_ts = Some(start);
        // Just short of seven days: still listed.
        let almost = start + 7 * DAY_MS - HOUR;
        let (update, _) = decide(
            &entry,
            ListingOutcome::Unreachable("timeout".into()),
            &no_keywords(),
            almost,
            &c,
        );
        assert!(matches!(
            update,
            FetchUpdate::Unreachable {
                status: Status::Listed,
                ..
            }
        ));
        // Seven days: delisted, checked daily from now on.
        let week = start + 7 * DAY_MS;
        let (update, _) = decide(
            &entry,
            ListingOutcome::Unreachable("timeout".into()),
            &no_keywords(),
            week,
            &c,
        );
        match update {
            FetchUpdate::Unreachable {
                status,
                next_fetch_ts,
                ..
            } => {
                assert_eq!(status, Status::Unreachable);
                assert_eq!(next_fetch_ts, Some(week + DAY_MS));
            }
            other => panic!("unexpected {other:?}"),
        }
        entry.status = Status::Unreachable;
        // Back: listed again.
        let (update, _) = decide(
            &entry,
            listed("桌游俱乐部"),
            &no_keywords(),
            week + DAY_MS,
            &c,
        );
        assert!(matches!(
            update,
            FetchUpdate::Good {
                status: Status::Listed,
                ..
            }
        ));
        // Gone for good: no more checks.
        let late = start + c.unreachable_retry_for_ms;
        let (update, _) = decide(
            &entry,
            ListingOutcome::Unreachable("timeout".into()),
            &no_keywords(),
            late,
            &c,
        );
        assert!(
            matches!(update, FetchUpdate::Delist { ref reason } if reason == REASON_UNREACHABLE)
        );
    }
}
