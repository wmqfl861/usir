// SPDX-License-Identifier: AGPL-3.0-only

//! PostgreSQL storage.

use std::collections::BTreeSet;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgPool, PgPoolOptions, PgRow};
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, Row, Transaction};

use crate::canonical;
use crate::card::Card;
use crate::ids;
use crate::text;

/// Migrations, applied in order. Never edit one that has been released; add a
/// new one instead.
const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/0001_init.sql")),
    (2, include_str!("../migrations/0002_reports.sql")),
    (3, include_str!("../migrations/0003_admin.sql")),
    (4, include_str!("../migrations/0004_limits.sql")),
    (5, include_str!("../migrations/0005_reasons.sql")),
    (6, include_str!("../migrations/0006_told.sql")),
    (7, include_str!("../migrations/0007_pulls.sql")),
];

/// Advisory lock key that serialises migrations between processes.
const MIGRATION_LOCK: i64 = 0x7573_6972_6469_7231; // "usirdir1"
/// Advisory lock key of the refused servers: what depends on them holds it shared
/// until it is written, a change of the list takes it alone. So nothing that was
/// checked against the old list appears after the change has gone through the entries.
const REFUSED_LOCK: i64 = 0x7573_6972_6469_7232; // "usirdir2"
/// The same for the keywords.
const KEYWORDS_LOCK: i64 = 0x7573_6972_6469_7233; // "usirdir3"

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Listed,
    Review,
    Delisted,
    Unreachable,
    Removed,
    RejectedServer,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Listed => "listed",
            Status::Review => "review",
            Status::Delisted => "delisted",
            Status::Unreachable => "unreachable",
            Status::Removed => "removed",
            Status::RejectedServer => "rejected_server",
        }
    }
}

impl FromStr for Status {
    type Err = sqlx::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "pending" => Status::Pending,
            "listed" => Status::Listed,
            "review" => Status::Review,
            "delisted" => Status::Delisted,
            "unreachable" => Status::Unreachable,
            "removed" => Status::Removed,
            "rejected_server" => Status::RejectedServer,
            other => {
                return Err(sqlx::Error::Decode(
                    format!("unknown status {other}").into(),
                ));
            }
        })
    }
}

/// A community as the directory knows it.
#[derive(Debug, Clone)]
pub struct Entry {
    pub server_name: String,
    pub space_id: String,
    pub status: Status,
    pub card: Option<Card>,
    pub content_hash: Option<String>,
    pub approved_hash: Option<String>,
    pub review_reason: Option<String>,
    pub last_error: Option<String>,
    pub admin_note: Option<String>,
    /// Only of a removed community, and never empty.
    pub told: Option<Told>,
    /// When the community's server first heard of the removal what it says now.
    pub heard_ts: Option<i64>,
    pub submitted_ts: i64,
    pub status_ts: i64,
    pub last_ok_ts: Option<i64>,
    pub next_fetch_ts: Option<i64>,
    pub attempts: i32,
    pub unreachable_since_ts: Option<i64>,
}

impl Entry {
    /// What an operator decides about: another one once any of it is different.
    pub fn revision(&self) -> String {
        revision_of(&serde_json::json!([
            self.status.as_str(),
            self.content_hash,
            self.admin_note,
            self.told,
        ]))
    }
}

/// Columns read into an [`Entry`]. A macro so that queries stay `'static`
/// literals, which sqlx accepts without an injection audit.
macro_rules! entry_columns {
    () => {
        "server_name, space_id, status, card, content_hash, approved_hash, review_reason, \
         last_error, admin_note, told, heard_ts, submitted_ts, status_ts, last_ok_ts, \
         next_fetch_ts, attempts, unreachable_since_ts"
    };
}

/// Columns read into a [`Claimed`].
macro_rules! claimed_columns {
    () => {
        "server_name, space_id, status, attempts, unreachable_since_ts, approved_hash, \
         last_ok_ts, latest_pull"
    };
}

/// Claims fetches that are due and `$which`.
macro_rules! claim_due {
    ($which:literal) => {
        concat!(
            "UPDATE entries SET next_fetch_ts = $1 + $2, latest_pull = nextval('pull_numbers') \
             WHERE (server_name, space_id) IN ( \
                 SELECT server_name, space_id FROM entries \
                 WHERE next_fetch_ts IS NOT NULL AND next_fetch_ts <= $1 AND ",
            $which,
            " LIMIT $3 FOR UPDATE SKIP LOCKED) RETURNING ",
            claimed_columns!()
        )
    };
}

/// Columns read into a [`ReportRow`].
macro_rules! report_columns {
    () => {
        "id, from_server, source_report_id, server_name, space_id, report, received_ts, state, \
         state_ts, note"
    };
}

/// An operator's decision on a community: its status from then on, `$more` columns, and
/// the note. The time of the status changes only with the status.
macro_rules! decision {
    ($status:literal, $more:literal) => {
        concat!(
            "UPDATE entries SET status = ",
            $status,
            ", status_ts = CASE WHEN status = ",
            $status,
            " THEN status_ts ELSE $3 END, ",
            $more,
            " admin_note = COALESCE($4, admin_note) \
             WHERE server_name = $1 AND space_id = $2 RETURNING ",
            entry_columns!()
        )
    };
}

/// The entry of the log for a decision that changes nothing but the note.
const NOTE: &str = "listing.note";

fn entry_from_row(row: &PgRow) -> Result<Entry, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let card: Option<Json<Card>> = row.try_get("card")?;
    let told: Option<Json<Told>> = row.try_get("told")?;
    Ok(Entry {
        server_name: row.try_get("server_name")?,
        space_id: row.try_get("space_id")?,
        status: status.parse()?,
        card: card.map(|c| c.0),
        content_hash: row.try_get("content_hash")?,
        approved_hash: row.try_get("approved_hash")?,
        review_reason: row.try_get("review_reason")?,
        last_error: row.try_get("last_error")?,
        admin_note: row.try_get("admin_note")?,
        told: told.map(|t| t.0),
        heard_ts: row.try_get("heard_ts")?,
        submitted_ts: row.try_get("submitted_ts")?,
        status_ts: row.try_get("status_ts")?,
        last_ok_ts: row.try_get("last_ok_ts")?,
        next_fetch_ts: row.try_get("next_fetch_ts")?,
        attempts: row.try_get("attempts")?,
        unreachable_since_ts: row.try_get("unreachable_since_ts")?,
    })
}

/// What an operator tells the owner of a community that they remove: which rule was
/// broken, and a few words (`Told` in contracts/http/admin-governance.yaml).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Told {
    /// The owner only sees that it happened.
    pub fn is_empty(&self) -> bool {
        self.reason.is_none() && self.message.is_none()
    }
}

/// An operator's removal, for the community's own server alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    pub removed_ts: i64,
    pub told: Told,
}

/// Result of a submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitResult {
    /// A worker will pull the community soon.
    Queued,
    /// The caller, who asked for that, pulls it now.
    Claimed(Claimed),
    /// An operator removed this community; it stays out until restored.
    Removed,
    /// The server is on the list of refused servers.
    ServerRejected,
    /// Too many communities of this server are waiting for their first pull.
    TooManyPending,
}

/// What a pull found, as the worker decided it. One per pull.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum FetchUpdate {
    /// A valid listing: index it (`Listed`) or hold it for review (`Review`).
    Good {
        card: Card,
        status: Status,
        review_reason: Option<String>,
        next_fetch_ts: i64,
    },
    /// Delist: the server says it is not listed, or served something invalid.
    Delist { reason: String },
    /// Forget a submission that never got listed.
    Drop,
    /// The server could not be reached.
    Unreachable {
        status: Status,
        attempts: i32,
        unreachable_since_ts: Option<i64>,
        next_fetch_ts: Option<i64>,
        reason: String,
    },
}

/// Hash of the card fields that the keyword filter looks at. An operator's
/// approval of a held listing is tied to it.
pub fn content_hash(card: &Card) -> String {
    let value = serde_json::json!({
        "name": card.name,
        "description": card.description,
        "tags": card.tags,
        "category": card.category,
        "lang": card.lang,
    });
    let bytes = canonical::to_canonical(&value).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Stands for what an operator read (`Revision` in contracts/http/directory.yaml).
fn revision_of(read: &Value) -> String {
    URL_SAFE_NO_PAD.encode(&Sha256::digest(read.to_string())[..16])
}

/// The revision of a list that is changed as a whole, in whatever order it comes.
pub fn list_revision(items: &[String]) -> String {
    let items: BTreeSet<&String> = items.iter().collect();
    revision_of(&serde_json::json!(items))
}

/// Search tokens of a card: all of them, and those of the name alone.
pub fn card_tokens(card: &Card) -> (Vec<String>, Vec<String>) {
    let mut name_tokens = Vec::new();
    text::index_tokens(&card.name, &mut name_tokens);
    let mut tokens = name_tokens.clone();
    if let Some(d) = &card.description {
        text::index_tokens(d, &mut tokens);
    }
    for tag in &card.tags {
        text::index_tokens(tag, &mut tokens);
        tokens.push(text::tag_token(tag));
    }
    tokens.push(text::category_token(&card.category));
    tokens.extend(text::lang_tokens(&card.lang));
    tokens.sort();
    tokens.dedup();
    (tokens, name_tokens)
}

/// The fetches that wait for the worker, in groups that do not hold each other up.
/// Anyone can add to the second and the third: with submissions, and with
/// communities whose server stops answering once they are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// Listed or held communities whose server answered last time.
    Answering,
    /// Those whose server did not.
    Failing,
    /// New submissions, the ones not tried yet first.
    Submitted,
}

/// A claimed fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimed {
    pub server_name: String,
    pub space_id: String,
    pub status: Status,
    pub attempts: i32,
    pub unreachable_since_ts: Option<i64>,
    pub approved_hash: Option<String>,
    /// The community was listed at some point, so the entry is kept (with
    /// its operator decisions) instead of being forgotten.
    pub ever_listed: bool,
    /// The number of the latest pull that was asked for. Of a claimed one it is its own.
    pub pull: i64,
}

fn claimed_from_row(row: &PgRow) -> Result<Claimed, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let last_ok_ts: Option<i64> = row.try_get("last_ok_ts")?;
    Ok(Claimed {
        server_name: row.try_get("server_name")?,
        space_id: row.try_get("space_id")?,
        status: status.parse()?,
        attempts: row.try_get("attempts")?,
        unreachable_since_ts: row.try_get("unreachable_since_ts")?,
        approved_hash: row.try_get("approved_hash")?,
        ever_listed: last_ok_ts.is_some(),
        pull: row.try_get("latest_pull")?,
    })
}

/// A pull that came in: what its result is decided on. Nobody changes the entry or the
/// keywords until the result is written.
pub struct Arrival {
    tx: Transaction<'static, Postgres>,
    /// The entry as it is now: another pull or an operator may have changed it since this
    /// one began.
    pub entry: Claimed,
    pub keywords: Vec<String>,
    /// The number of this pull.
    pull: i64,
    next_fetch_ts: Option<i64>,
}

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
}

impl Store {
    pub async fn connect(url: &str, max_connections: u32) -> Result<Store, sqlx::Error> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(url)
            .await?;
        Ok(Store { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn change<'a>(&self, by: Operator<'a>) -> Result<Change<'a>, sqlx::Error> {
        Ok(Change {
            tx: self.pool.begin().await?,
            by,
            actions: Vec::new(),
        })
    }

    /// Whether the database's own log takes values from the statements of this service.
    /// All of them are bound, so no statement holds one; but PostgreSQL explains errors
    /// with them, in the lines DETAIL and CONTEXT: the key that exists already, or the
    /// piece of JSON it could not store, which can be a reported message.
    /// `log_error_verbosity = terse` leaves these lines out of everything it logs.
    pub async fn logs_values(&self) -> Result<bool, sqlx::Error> {
        let verbosity: String = sqlx::query_scalar("SELECT current_setting('log_error_verbosity')")
            .fetch_one(&self.pool)
            .await?;
        Ok(verbosity != "terse")
    }

    /// Applies the missing migrations and seeds the category list.
    pub async fn migrate(&self, now: i64) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(MIGRATION_LOCK)
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version integer PRIMARY KEY, applied_ts bigint NOT NULL)",
        )
        .execute(&mut *tx)
        .await?;
        let applied: Vec<i32> = sqlx::query_scalar("SELECT version FROM schema_migrations")
            .fetch_all(&mut *tx)
            .await?;
        if let Some(newest) = applied.iter().max()
            && *newest > MIGRATIONS.last().map_or(0, |m| m.0)
        {
            return Err(sqlx::Error::Configuration(
                "the database was migrated by a newer version of the directory".into(),
            ));
        }
        for (version, sql) in MIGRATIONS {
            if applied.contains(version) {
                continue;
            }
            sqlx::raw_sql(*sql).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO schema_migrations (version, applied_ts) VALUES ($1, $2)")
                .bind(version)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            "INSERT INTO categories (singleton, version, body) VALUES (true, 1, $1) ON CONFLICT DO NOTHING",
        )
        .bind(Json(default_categories()))
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }

    /// Records a submission. With `lease_ms` its fetch is claimed for the caller in the
    /// same step, as by [`Store::claim_due`]: a worker that looks for submissions at that
    /// moment cannot take it away.
    pub async fn submit(
        &self,
        server_name: &str,
        space_id: &str,
        now: i64,
        pending_limit: i64,
        lease_ms: Option<i64>,
    ) -> Result<SubmitResult, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        if refused_until_commit(&mut tx, server_name).await? {
            return Ok(SubmitResult::ServerRejected);
        }
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT status FROM entries WHERE server_name = $1 AND space_id = $2 FOR UPDATE",
        )
        .bind(server_name)
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?;
        match existing.as_deref().map(Status::from_str).transpose()? {
            Some(Status::Removed) => return Ok(SubmitResult::Removed),
            Some(Status::RejectedServer) => return Ok(SubmitResult::ServerRejected),
            Some(Status::Delisted) | Some(Status::Unreachable) => {
                // Start over as a new submission.
                sqlx::query(
                    "UPDATE entries SET status = 'pending', status_ts = $3, next_fetch_ts = $3, \
                     attempts = 0, unreachable_since_ts = NULL, last_error = NULL, tokens = '{}', \
                     name_tokens = '{}' WHERE server_name = $1 AND space_id = $2",
                )
                .bind(server_name)
                .bind(space_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
            Some(_) => {
                // Pending, listed or held: pull again soon.
                sqlx::query(
                    "UPDATE entries SET next_fetch_ts = LEAST(COALESCE(next_fetch_ts, $3), $3) \
                     WHERE server_name = $1 AND space_id = $2",
                )
                .bind(server_name)
                .bind(space_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                let pending: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM entries WHERE server_name = $1 AND status = 'pending'",
                )
                .bind(server_name)
                .fetch_one(&mut *tx)
                .await?;
                if pending >= pending_limit {
                    return Ok(SubmitResult::TooManyPending);
                }
                // What pulls find out that are older than the entry is not for it.
                sqlx::query(
                    "INSERT INTO entries (server_name, space_id, status, submitted_ts, status_ts, \
                     next_fetch_ts, shown_pull) \
                     VALUES ($1, $2, 'pending', $3, $3, $3, nextval('pull_numbers'))",
                )
                .bind(server_name)
                .bind(space_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
        }
        let row = sqlx::query(concat!(
            "UPDATE entries SET next_fetch_ts = COALESCE($3, next_fetch_ts), \
             latest_pull = nextval('pull_numbers') \
             WHERE server_name = $1 AND space_id = $2 RETURNING ",
            claimed_columns!()
        ))
        .bind(server_name)
        .bind(space_id)
        .bind(lease_ms.map(|lease_ms| now + lease_ms))
        .fetch_one(&mut *tx)
        .await?;
        let claimed = claimed_from_row(&row)?;
        tx.commit().await?;
        Ok(match lease_ms {
            Some(_) => SubmitResult::Claimed(claimed),
            None => SubmitResult::Queued,
        })
    }

    /// Claims up to `limit` due fetches of one group, the longest due first. A claim
    /// moves the next fetch time `lease_ms` ahead, so a crashed worker's fetches are
    /// retried later.
    pub async fn claim_due(
        &self,
        which: Due,
        now: i64,
        lease_ms: i64,
        limit: i64,
    ) -> Result<Vec<Claimed>, sqlx::Error> {
        let rows = sqlx::query(match which {
            Due::Answering => claim_due!(
                "status <> 'pending' AND unreachable_since_ts IS NULL ORDER BY next_fetch_ts"
            ),
            Due::Failing => claim_due!(
                "status <> 'pending' AND unreachable_since_ts IS NOT NULL ORDER BY next_fetch_ts"
            ),
            Due::Submitted => {
                claim_due!("status = 'pending' ORDER BY attempts, next_fetch_ts")
            }
        })
        .bind(now)
        .bind(lease_ms)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(claimed_from_row).collect()
    }

    /// Puts the due fetches of one server `pace_ms` apart, the longest due first. Those
    /// that are being claimed right now are left to whoever claims them.
    pub async fn spread_due(
        &self,
        server_name: &str,
        now: i64,
        pace_ms: i64,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "WITH due AS ( \
                 SELECT space_id, next_fetch_ts FROM entries \
                 WHERE server_name = $1 AND next_fetch_ts <= $2 FOR UPDATE SKIP LOCKED), \
             places AS ( \
                 SELECT space_id, row_number() OVER (ORDER BY next_fetch_ts, space_id) AS place \
                 FROM due) \
             UPDATE entries SET next_fetch_ts = $2 + places.place * $3 FROM places \
             WHERE entries.server_name = $1 AND entries.space_id = places.space_id",
        )
        .bind(server_name)
        .bind(now)
        .bind(pace_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// A pull has come in. None when it is too late: one that began later has brought an
    /// answer already, an operator removed the community or refused its server meanwhile,
    /// or the entry is gone.
    pub async fn arrive(&self, claimed: &Claimed) -> Result<Option<Arrival>, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock_shared($1)")
            .bind(KEYWORDS_LOCK)
            .execute(&mut *tx)
            .await?;
        let row = sqlx::query(concat!(
            "SELECT ",
            claimed_columns!(),
            ", next_fetch_ts FROM entries \
             WHERE server_name = $1 AND space_id = $2 AND shown_pull < $3 \
             AND status NOT IN ('removed', 'rejected_server') FOR UPDATE"
        ))
        .bind(&claimed.server_name)
        .bind(&claimed.space_id)
        .bind(claimed.pull)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(Arrival {
            entry: claimed_from_row(&row)?,
            keywords: keywords(&mut tx).await?,
            tx,
            pull: claimed.pull,
            next_fetch_ts: row.try_get("next_fetch_ts")?,
        }))
    }

    pub async fn entry(
        &self,
        server_name: &str,
        space_id: &str,
    ) -> Result<Option<Entry>, sqlx::Error> {
        let row = sqlx::query(concat!(
            "SELECT ",
            entry_columns!(),
            " FROM entries WHERE server_name = $1 AND space_id = $2"
        ))
        .bind(server_name)
        .bind(space_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(entry_from_row).transpose()
    }

    /// Whether a report announced by `from_server` is already in the queue.
    pub async fn has_report(
        &self,
        from_server: &str,
        source_report_id: &str,
    ) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM reports WHERE from_server = $1 AND source_report_id = $2)",
        )
        .bind(from_server)
        .bind(source_report_id)
        .fetch_one(&self.pool)
        .await
    }

    /// Puts a fetched report into the queue as open, unless the queue already has it
    /// or its server has been refused since.
    pub async fn insert_report(
        &self,
        report: &NewReport<'_>,
        now: i64,
    ) -> Result<Inserted, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        if refused_until_commit(&mut tx, report.from_server).await? {
            return Ok(Inserted::ServerRejected);
        }
        let done = sqlx::query(
            "INSERT INTO reports (id, from_server, source_report_id, server_name, space_id, report, \
             report_bytes, received_ts, state, state_ts) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'open', $8) ON CONFLICT DO NOTHING",
        )
        .bind(report.id)
        .bind(report.from_server)
        .bind(report.source_report_id)
        .bind(report.server_name)
        .bind(report.space_id)
        .bind(Json(report.report))
        .bind(i64::try_from(report.report.get().len()).unwrap_or(i64::MAX))
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(if done.rows_affected() == 1 {
            Inserted::Kept
        } else {
            Inserted::Known
        })
    }

    /// The queue, newest first, optionally in one state or for one reason: up to `limit`
    /// reports, and no more than fit into `max_bytes`, but at least one. Also whether there
    /// are more.
    pub async fn list_reports(
        &self,
        state: Option<&str>,
        reason: Option<&str>,
        limit: i64,
        max_bytes: i64,
        offset: i64,
    ) -> Result<(Vec<ReportRow>, bool), sqlx::Error> {
        let sizes = sqlx::query(
            "SELECT id, report_bytes FROM reports WHERE ($1::text IS NULL OR state = $1) \
                 AND ($2::text IS NULL OR reason = $2) \
             ORDER BY received_ts DESC, id LIMIT $3 OFFSET $4",
        )
        .bind(state)
        .bind(reason)
        .bind(limit.saturating_add(1))
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        let mut ids: Vec<String> = Vec::new();
        let mut bytes = 0i64;
        for row in &sizes {
            bytes = bytes.saturating_add(row.try_get("report_bytes")?);
            if ids.len() as i64 >= limit || (bytes > max_bytes && !ids.is_empty()) {
                break;
            }
            ids.push(row.try_get("id")?);
        }
        let rows = sqlx::query(concat!(
            "SELECT ",
            report_columns!(),
            " FROM reports WHERE id = ANY($1) ORDER BY received_ts DESC, id"
        ))
        .bind(&ids)
        .fetch_all(&self.pool)
        .await?;
        let rows: Result<Vec<ReportRow>, _> = rows.iter().map(report_from_row).collect();
        Ok((rows?, ids.len() < sizes.len()))
    }

    /// How much waits for an operator.
    pub async fn waiting(&self) -> Result<Queues, sqlx::Error> {
        let row = sqlx::query(
            "SELECT review.count AS review, review.newest AS review_ts, \
                    reports.count AS reports, reports.newest AS reports_ts, minors, minors_ts \
             FROM (SELECT count(*), max(status_ts) AS newest FROM entries \
                   WHERE status = 'review') AS review, \
                  (SELECT count(*), max(received_ts) AS newest, \
                          count(*) FILTER (WHERE reason = 'minors') AS minors, \
                          max(received_ts) FILTER (WHERE reason = 'minors') AS minors_ts \
                   FROM reports WHERE state = 'open') AS reports",
        )
        .fetch_one(&self.pool)
        .await?;
        let of = |count, newest| -> Result<Waiting, sqlx::Error> {
            Ok(Waiting {
                count: row.try_get(count)?,
                newest_ts: row.try_get(newest)?,
            })
        };
        Ok(Queues {
            review: of("review", "review_ts")?,
            reports: of("reports", "reports_ts")?,
            reports_minors: of("minors", "minors_ts")?,
        })
    }

    /// One report of the queue.
    pub async fn report(&self, id: &str) -> Result<Option<ReportRow>, sqlx::Error> {
        let row = sqlx::query(concat!(
            "SELECT ",
            report_columns!(),
            " FROM reports WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(report_from_row).transpose()
    }

    /// An operator marks a report open or resolved, optionally with a note;
    /// None when the queue has no such report. The state's time changes only
    /// with the state.
    pub async fn set_report_state(
        &self,
        id: &str,
        state: &str,
        note: Option<&str>,
        by: Operator<'_>,
    ) -> Result<Option<ReportRow>, ChangeError> {
        let mut change = self.change(by).await?;
        let before: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT state, note FROM reports WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(&mut *change.tx)
                .await?;
        let Some((before, before_note)) = before else {
            return Ok(None);
        };
        change.is_about(&report_revision(&before, before_note.as_deref()))?;
        let row = sqlx::query(concat!(
            "UPDATE reports SET state_ts = CASE WHEN state = $2 THEN state_ts ELSE $3 END, \
             state = $2, note = COALESCE($4, note) WHERE id = $1 RETURNING ",
            report_columns!()
        ))
        .bind(id)
        .bind(state)
        .bind(by.now)
        .bind(note)
        .fetch_one(&mut *change.tx)
        .await?;
        let row = report_from_row(&row)?;
        let action = match (before.as_str(), state) {
            ("open", "resolved") => "report.resolve",
            ("resolved", "open") => "report.reopen",
            _ => "report.note",
        };
        change.record(action, &[id]).await?;
        change.commit().await?;
        Ok(Some(row))
    }

    /// Deletes the reports resolved before `before`; how many there were.
    pub async fn delete_resolved_reports(&self, before: i64) -> Result<u64, sqlx::Error> {
        let done = sqlx::query("DELETE FROM reports WHERE state = 'resolved' AND state_ts < $1")
            .bind(before)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }

    /// What operators did, newest first: all of it, or what one session did, or what was
    /// done to exactly one target. `before` is the ID of an action: only older ones.
    pub async fn admin_actions(
        &self,
        session_id: Option<&str>,
        target: Option<&str>,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Vec<AdminAction>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT id, ts, session_id, action, target FROM admin_actions \
             WHERE ($1::text IS NULL OR session_id = $1) AND ($2::text IS NULL OR target = $2) \
               AND ($3::bigint IS NULL OR id < $3) \
             ORDER BY id DESC LIMIT $4",
        )
        .bind(session_id)
        .bind(target)
        .bind(before)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(AdminAction {
                    id: row.try_get("id")?,
                    ts: row.try_get("ts")?,
                    session_id: row.try_get("session_id")?,
                    action: row.try_get("action")?,
                    target: row.try_get("target")?,
                })
            })
            .collect()
    }

    /// Listed communities whose tokens contain all of `required`, communities
    /// whose name contains all of `name_tokens` first, then by member count.
    ///
    /// Each search is planned by itself. For a statement that is kept, PostgreSQL settles
    /// on one plan after a while, and after a few searches for common words that is one
    /// which sorts everything found: then the first page without a word takes 150 to
    /// 300 ms instead of less than one, with 100,000 communities.
    pub async fn search(
        &self,
        required: &[String],
        name_tokens: &[String],
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Card>, sqlx::Error> {
        let rows: Vec<Json<Card>> = sqlx::query_scalar(
            "SELECT card FROM entries WHERE status = 'listed' AND tokens @> $1::text[] \
             ORDER BY (cardinality($2::text[]) > 0 AND name_tokens @> $2::text[]) DESC, \
                      member_count DESC, updated_ts DESC, server_name, space_id \
             LIMIT $3 OFFSET $4",
        )
        .bind(required)
        .bind(name_tokens)
        .bind(limit)
        .bind(offset)
        .persistent(false)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|c| c.0).collect())
    }

    pub async fn categories(&self) -> Result<(i32, Value), sqlx::Error> {
        let row = sqlx::query("SELECT version, body FROM categories")
            .fetch_one(&self.pool)
            .await?;
        let body: Json<Value> = row.try_get("body")?;
        Ok((row.try_get("version")?, body.0))
    }

    /// Replaces the category list and bumps its version.
    pub async fn set_categories(&self, body: &Value, by: Operator<'_>) -> Result<i32, ChangeError> {
        let mut change = self.change(by).await?;
        let before: i32 = sqlx::query_scalar("SELECT version FROM categories FOR UPDATE")
            .fetch_one(&mut *change.tx)
            .await?;
        change.is_about(&before.to_string())?;
        let version: i32 = sqlx::query_scalar(
            "UPDATE categories SET version = version + 1, body = $1 RETURNING version",
        )
        .bind(Json(body))
        .fetch_one(&mut *change.tx)
        .await?;
        change
            .record("categories.set", &[&version.to_string()])
            .await?;
        change.commit().await?;
        Ok(version)
    }

    pub async fn keywords(&self) -> Result<Vec<String>, sqlx::Error> {
        keywords(&mut *self.pool.acquire().await?).await
    }

    /// Replaces the keywords. Listed communities that now match one move to
    /// review, unless an operator approved exactly their current content.
    pub async fn set_keywords(
        &self,
        keywords: &[String],
        by: Operator<'_>,
    ) -> Result<(), ChangeError> {
        let mut change = self.change(by).await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(KEYWORDS_LOCK)
            .execute(&mut *change.tx)
            .await?;
        let before = self::keywords(&mut change.tx).await?;
        change.is_about(&list_revision(&before))?;
        sqlx::query("DELETE FROM keywords")
            .execute(&mut *change.tx)
            .await?;
        sqlx::query(
            "INSERT INTO keywords (keyword, added_ts) SELECT k, $2 FROM unnest($1::text[]) AS k \
             ON CONFLICT DO NOTHING",
        )
        .bind(keywords)
        .bind(by.now)
        .execute(&mut *change.tx)
        .await?;
        refilter(&mut change.tx, keywords, by.now).await?;
        change
            .record("keywords.set", &[&keywords.len().to_string()])
            .await?;
        Ok(change.commit().await?)
    }

    /// The entries of the refused servers, as [`ids::server_entry`] has them.
    pub async fn rejected_servers(&self) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT entry FROM rejected_servers ORDER BY entry")
            .fetch_all(&self.pool)
            .await
    }

    /// Whether the directory refuses this server.
    pub async fn is_refused(&self, server_name: &str) -> Result<bool, sqlx::Error> {
        let mut connection = self.pool.acquire().await?;
        refused(&mut connection, server_name).await
    }

    /// Replaces the refused servers. Their communities leave the index; communities
    /// of servers that no entry refuses any more are pulled again. One that an
    /// operator removed stays removed through both.
    pub async fn set_rejected_servers(
        &self,
        entries: &[String],
        by: Operator<'_>,
    ) -> Result<(), ChangeError> {
        let mut change = self.change(by).await?;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(REFUSED_LOCK)
            .execute(&mut *change.tx)
            .await?;
        let before: Vec<String> = sqlx::query_scalar("SELECT entry FROM rejected_servers")
            .fetch_all(&mut *change.tx)
            .await?;
        change.is_about(&list_revision(&before))?;
        let before: BTreeSet<String> = before.into_iter().collect();
        let after: BTreeSet<String> = entries.iter().cloned().collect();
        sqlx::query("DELETE FROM rejected_servers WHERE NOT (entry = ANY($1))")
            .bind(entries)
            .execute(&mut *change.tx)
            .await?;
        sqlx::query(
            "INSERT INTO rejected_servers (entry, added_ts) \
             SELECT e, $2 FROM unnest($1::text[]) AS e ON CONFLICT DO NOTHING",
        )
        .bind(entries)
        .bind(by.now)
        .execute(&mut *change.tx)
        .await?;
        let mut refused: Vec<String> =
            sqlx::query_scalar("SELECT DISTINCT server_name FROM entries")
                .fetch_all(&mut *change.tx)
                .await?;
        refused.retain(|name| {
            ids::matching_entries(name)
                .iter()
                .any(|e| after.contains(e))
        });
        sqlx::query(
            "UPDATE entries SET status = 'rejected_server', status_ts = $2, next_fetch_ts = NULL, \
             tokens = '{}', name_tokens = '{}' \
             WHERE server_name = ANY($1) AND status NOT IN ('rejected_server', 'removed')",
        )
        .bind(&refused)
        .bind(by.now)
        .execute(&mut *change.tx)
        .await?;
        sqlx::query(
            "UPDATE entries SET status = 'pending', status_ts = $2, next_fetch_ts = $2, \
             attempts = 0, unreachable_since_ts = NULL, latest_pull = nextval('pull_numbers') \
             WHERE status = 'rejected_server' AND NOT (server_name = ANY($1))",
        )
        .bind(&refused)
        .bind(by.now)
        .execute(&mut *change.tx)
        .await?;
        let added: Vec<&str> = after.difference(&before).map(String::as_str).collect();
        change.record("rejected_server.add", &added).await?;
        let removed: Vec<&str> = before.difference(&after).map(String::as_str).collect();
        change.record("rejected_server.remove", &removed).await?;
        Ok(change.commit().await?)
    }

    /// Operator decision on one community: `listed = false` removes it and
    /// keeps it out; `listed = true` restores a removed community or approves
    /// a held one (for its current content). A note alone leaves the status
    /// and its time as they are, and so does what the owner of a removed community
    /// is `told`, which replaces what they were told before. Once it is restored
    /// nothing is told any more. The entry as it is afterwards, or None when there
    /// is none.
    pub async fn set_listed(
        &self,
        server_name: &str,
        space_id: &str,
        listed: bool,
        note: Option<&str>,
        told: Option<&Told>,
        by: Operator<'_>,
    ) -> Result<Option<Entry>, ChangeError> {
        let mut change = self.change(by).await?;
        let refused = refused_until_commit(&mut change.tx, server_name).await?;
        let row = sqlx::query(concat!(
            "SELECT ",
            entry_columns!(),
            " FROM entries WHERE server_name = $1 AND space_id = $2 FOR UPDATE"
        ))
        .bind(server_name)
        .bind(space_id)
        .fetch_optional(&mut *change.tx)
        .await?;
        let Some(before) = row.as_ref().map(entry_from_row).transpose()? else {
            return Ok(None);
        };
        change.is_about(&before.revision())?;
        if let (false, Some(told)) = (listed, told) {
            sqlx::query(
                "UPDATE entries SET told = $3, heard_ts = NULL \
                 WHERE server_name = $1 AND space_id = $2 AND told IS DISTINCT FROM $3",
            )
            .bind(server_name)
            .bind(space_id)
            .bind((!told.is_empty()).then_some(Json(told)))
            .execute(&mut *change.tx)
            .await?;
        }
        let (action, update) = match (listed, before.status) {
            (false, Status::Removed) => (NOTE, decision!("status", "")),
            (false, _) => (
                "listing.remove",
                decision!(
                    "'removed'",
                    "next_fetch_ts = NULL, tokens = '{}', name_tokens = '{}',"
                ),
            ),
            (true, Status::Review) => (
                "listing.approve",
                decision!(
                    "'listed'",
                    "approved_hash = content_hash, review_reason = NULL,"
                ),
            ),
            // Pulled once its server is let in again.
            (true, Status::Removed) if refused => (
                "listing.restore",
                decision!("'rejected_server'", "told = NULL, heard_ts = NULL,"),
            ),
            (true, Status::Removed) => (
                "listing.restore",
                decision!(
                    "'pending'",
                    "told = NULL, heard_ts = NULL, next_fetch_ts = $3, attempts = 0, \
                     unreachable_since_ts = NULL, latest_pull = nextval('pull_numbers'),"
                ),
            ),
            (true, _) => (NOTE, decision!("status", "")),
        };
        let row = sqlx::query(update)
            .bind(server_name)
            .bind(space_id)
            .bind(by.now)
            .bind(note)
            .fetch_one(&mut *change.tx)
            .await?;
        let entry = entry_from_row(&row)?;
        let target = format!("{server_name} {space_id}");
        if action != NOTE || entry.admin_note != before.admin_note {
            change.record(action, &[&target]).await?;
        }
        if !listed && entry.told != before.told {
            change.record("listing.tell", &[&target]).await?;
        }
        change.commit().await?;
        Ok(Some(entry))
    }

    /// What the community's own server hears about its removal, and that it has heard it.
    /// None when the community is not removed any more.
    pub async fn hear_removal(
        &self,
        server_name: &str,
        space_id: &str,
        now: i64,
    ) -> Result<Option<Removal>, sqlx::Error> {
        let row = sqlx::query(
            "UPDATE entries SET heard_ts = COALESCE(heard_ts, $3) \
             WHERE server_name = $1 AND space_id = $2 AND status = 'removed' \
             RETURNING status_ts, told",
        )
        .bind(server_name)
        .bind(space_id)
        .bind(now)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let told: Option<Json<Told>> = row.try_get("told")?;
        Ok(Some(Removal {
            removed_ts: row.try_get("status_ts")?,
            told: told.map(|told| told.0).unwrap_or_default(),
        }))
    }

    /// Entries for the operator, newest status change first; with `find`, those whose name
    /// contains it, and those whose server or space ID it is.
    pub async fn list_entries(
        &self,
        statuses: &[Status],
        find: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Entry>, sqlx::Error> {
        let statuses: Vec<&str> = statuses.iter().map(|s| s.as_str()).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            entry_columns!(),
            " FROM entries WHERE status = ANY($1) \
               AND ($2::text IS NULL OR server_name = lower($2) OR space_id = $2 \
                    OR strpos(lower(card->>'name'), lower($2)) > 0) \
             ORDER BY status_ts DESC, server_name, space_id LIMIT $3 OFFSET $4"
        ))
        .bind(&statuses)
        .bind(find)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(entry_from_row).collect()
    }
}

impl Arrival {
    /// Whether the community is to be pulled again since this pull began.
    fn is_asked_again(&self) -> bool {
        self.entry.pull != self.pull
    }

    /// When the next pull is due. One that was asked for meanwhile comes no later than it
    /// would have.
    fn next_fetch_ts(&self, next_fetch_ts: Option<i64>) -> Option<i64> {
        let asked = self.next_fetch_ts.filter(|_| self.is_asked_again());
        [asked, next_fetch_ts].into_iter().flatten().min()
    }

    /// Writes the result. The status of the entry from now on, or None once it is
    /// forgotten.
    pub async fn write(
        mut self,
        now: i64,
        update: FetchUpdate,
    ) -> Result<Option<Status>, sqlx::Error> {
        let status = match update {
            FetchUpdate::Good {
                card,
                status,
                review_reason,
                next_fetch_ts,
            } => {
                let (tokens, name_tokens) = card_tokens(&card);
                let hash = content_hash(&card);
                sqlx::query(
                    "UPDATE entries SET status = $3, card = $4, tokens = $5, name_tokens = $6, \
                     member_count = $7, updated_ts = $8, content_hash = $9, review_reason = $10, \
                     last_error = NULL, last_ok_ts = $11, next_fetch_ts = $12, attempts = 0, \
                     unreachable_since_ts = NULL, shown_pull = $13, \
                     status_ts = CASE WHEN status = $3 THEN status_ts ELSE $11 END \
                     WHERE server_name = $1 AND space_id = $2",
                )
                .bind(&self.entry.server_name)
                .bind(&self.entry.space_id)
                .bind(status.as_str())
                .bind(Json(&card))
                .bind(&tokens)
                .bind(&name_tokens)
                .bind(card.member_count)
                .bind(card.updated_ts)
                .bind(&hash)
                .bind(review_reason)
                .bind(now)
                .bind(self.next_fetch_ts(Some(next_fetch_ts)))
                .bind(self.pull)
                .execute(&mut *self.tx)
                .await?;
                Some(status)
            }
            FetchUpdate::Delist { reason } => {
                sqlx::query(
                    "UPDATE entries SET status = 'delisted', status_ts = $3, last_error = $4, \
                     next_fetch_ts = $5, tokens = '{}', name_tokens = '{}', attempts = 0, \
                     unreachable_since_ts = NULL, shown_pull = $6 \
                     WHERE server_name = $1 AND space_id = $2",
                )
                .bind(&self.entry.server_name)
                .bind(&self.entry.space_id)
                .bind(now)
                .bind(reason)
                .bind(self.next_fetch_ts(None))
                .bind(self.pull)
                .execute(&mut *self.tx)
                .await?;
                Some(Status::Delisted)
            }
            // The next one may still find it listed.
            FetchUpdate::Drop if self.is_asked_again() => Some(self.entry.status),
            FetchUpdate::Drop => {
                sqlx::query("DELETE FROM entries WHERE server_name = $1 AND space_id = $2")
                    .bind(&self.entry.server_name)
                    .bind(&self.entry.space_id)
                    .execute(&mut *self.tx)
                    .await?;
                None
            }
            // Says nothing about the listing, so an older answer than this still counts.
            FetchUpdate::Unreachable {
                status,
                attempts,
                unreachable_since_ts,
                next_fetch_ts,
                reason,
            } => {
                let delisting = status == Status::Unreachable;
                sqlx::query(
                    "UPDATE entries SET status = $3, attempts = $4, unreachable_since_ts = $5, \
                     next_fetch_ts = $6, last_error = $7, \
                     status_ts = CASE WHEN status = $3 THEN status_ts ELSE $8 END, \
                     tokens = CASE WHEN $9 THEN '{}'::text[] ELSE tokens END, \
                     name_tokens = CASE WHEN $9 THEN '{}'::text[] ELSE name_tokens END \
                     WHERE server_name = $1 AND space_id = $2",
                )
                .bind(&self.entry.server_name)
                .bind(&self.entry.space_id)
                .bind(status.as_str())
                .bind(attempts)
                .bind(unreachable_since_ts)
                .bind(self.next_fetch_ts(next_fetch_ts))
                .bind(reason)
                .bind(now)
                .bind(delisting)
                .execute(&mut *self.tx)
                .await?;
                Some(status)
            }
        };
        self.tx.commit().await?;
        Ok(status)
    }
}

/// Whether an entry of the list refuses this server.
async fn refused(connection: &mut PgConnection, server_name: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM rejected_servers WHERE entry = ANY($1))")
        .bind(ids::matching_entries(server_name))
        .fetch_one(connection)
        .await
}

/// [`refused`], with an answer that holds until the transaction is over: a change of
/// the list waits for it.
async fn refused_until_commit(
    tx: &mut Transaction<'_, Postgres>,
    server_name: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared($1)")
        .bind(REFUSED_LOCK)
        .execute(&mut **tx)
        .await?;
    refused(tx, server_name).await
}

/// A change that an operator makes. It is kept together with its entries in the
/// directory's own log, or not at all.
struct Change<'a> {
    tx: Transaction<'static, Postgres>,
    by: Operator<'a>,
    actions: Vec<(&'static str, usize)>,
}

impl Change<'_> {
    /// Whether the operator read what is there now, whose revision this is.
    fn is_about(&self, revision: &str) -> Result<(), ChangeError> {
        match self.by.read {
            Some(read) if read != revision => Err(ChangeError::Stale),
            _ => Ok(()),
        }
    }

    /// One entry of the log for each target.
    async fn record(&mut self, action: &'static str, targets: &[&str]) -> Result<(), sqlx::Error> {
        if targets.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO admin_actions (ts, session_id, action, target) \
             SELECT $1, $2, $3, t FROM unnest($4::text[]) AS t",
        )
        .bind(self.by.now)
        .bind(self.by.session_id)
        .bind(action)
        .bind(targets)
        .execute(&mut *self.tx)
        .await?;
        self.actions.push((action, targets.len()));
        Ok(())
    }

    async fn commit(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await?;
        for (action, count) in self.actions {
            tracing::info!(action, count, "admin action");
        }
        Ok(())
    }
}

async fn keywords(connection: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT keyword FROM keywords ORDER BY keyword")
        .fetch_all(connection)
        .await
}

/// Moves listed communities that match a keyword to review.
async fn refilter(
    tx: &mut Transaction<'_, Postgres>,
    keywords: &[String],
    now: i64,
) -> Result<(), sqlx::Error> {
    let filter = text::KeywordFilter::new(keywords);
    let rows = sqlx::query(
        "SELECT server_name, space_id, card, content_hash, approved_hash FROM entries \
         WHERE status = 'listed' FOR UPDATE",
    )
    .fetch_all(&mut **tx)
    .await?;
    for row in rows {
        let card: Option<Json<Card>> = row.try_get("card")?;
        let Some(Json(card)) = card else { continue };
        let content_hash: Option<String> = row.try_get("content_hash")?;
        let approved: Option<String> = row.try_get("approved_hash")?;
        if approved.is_some() && approved == content_hash {
            continue;
        }
        if let Some(keyword) = filter.first_match(&card_texts(&card)) {
            let server_name: String = row.try_get("server_name")?;
            let space_id: String = row.try_get("space_id")?;
            sqlx::query(
                "UPDATE entries SET status = 'review', review_reason = $3, status_ts = $4 \
                 WHERE server_name = $1 AND space_id = $2",
            )
            .bind(&server_name)
            .bind(&space_id)
            .bind(keyword)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}

/// Who makes a change through the admin API, when, and about what.
#[derive(Debug, Clone, Copy)]
pub struct Operator<'a> {
    /// The backend session, as its assertion names it: opaque.
    pub session_id: &'a str,
    pub now: i64,
    /// The revision of what they read: what has another by now is not changed. None
    /// changes it as it is.
    pub read: Option<&'a str>,
}

/// Why a change was not made.
#[derive(Debug, thiserror::Error)]
pub enum ChangeError {
    /// What the operator read is another by now.
    #[error("changed since the operator read it")]
    Stale,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// What became of a fetched report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    Kept,
    /// The queue has it already.
    Known,
    /// The server that announced it is refused.
    ServerRejected,
}

/// A report fetched from the server that announced it.
#[derive(Debug, Clone, Copy)]
pub struct NewReport<'a> {
    /// The directory's own ID of the report.
    pub id: &'a str,
    pub from_server: &'a str,
    /// The report ID on `from_server`.
    pub source_report_id: &'a str,
    /// The reported community.
    pub server_name: &'a str,
    pub space_id: &'a str,
    /// The details as kept: the reporting server's copy without message keys.
    pub report: &'a RawValue,
}

/// One entry of the operators' log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAction {
    /// Higher for a later one.
    pub id: i64,
    pub ts: i64,
    pub session_id: String,
    pub action: String,
    pub target: String,
}

/// How much is in a queue, and when the newest of it came there.
#[derive(Debug, Clone, Copy)]
pub struct Waiting {
    pub count: i64,
    /// None when there is nothing.
    pub newest_ts: Option<i64>,
}

/// What waits for an operator.
#[derive(Debug, Clone, Copy)]
pub struct Queues {
    /// The entries in review.
    pub review: Waiting,
    /// The open reports.
    pub reports: Waiting,
    /// Those of them about harm to minors, which an operator looks at first.
    pub reports_minors: Waiting,
}

/// A report in the queue.
#[derive(Debug, Clone)]
pub struct ReportRow {
    pub id: String,
    pub from_server: String,
    pub source_report_id: String,
    pub server_name: String,
    pub space_id: String,
    /// The details, as the text that the database has: only the backend takes them
    /// apart. As values in memory they could need a hundred times as much.
    pub report: Box<RawValue>,
    pub received_ts: i64,
    pub state: String,
    pub state_ts: i64,
    pub note: Option<String>,
}

impl ReportRow {
    /// What an operator decides about: another one once any of it is different.
    pub fn revision(&self) -> String {
        report_revision(&self.state, self.note.as_deref())
    }
}

fn report_revision(state: &str, note: Option<&str>) -> String {
    revision_of(&serde_json::json!([state, note]))
}

fn report_from_row(row: &PgRow) -> Result<ReportRow, sqlx::Error> {
    Ok(ReportRow {
        id: row.try_get("id")?,
        from_server: row.try_get("from_server")?,
        source_report_id: row.try_get("source_report_id")?,
        server_name: row.try_get("server_name")?,
        space_id: row.try_get("space_id")?,
        report: row.try_get::<Json<Box<RawValue>>, _>("report")?.0,
        received_ts: row.try_get("received_ts")?,
        state: row.try_get("state")?,
        state_ts: row.try_get("state_ts")?,
        note: row.try_get("note")?,
    })
}

/// The texts of a card that the keyword filter reads.
pub fn card_texts(card: &Card) -> Vec<&str> {
    let mut texts = vec![card.name.as_str()];
    if let Some(d) = &card.description {
        texts.push(d.as_str());
    }
    texts.extend(card.tags.iter().map(String::as_str));
    texts
}

/// The first category list. Operators can replace it from the governance
/// backend; the keys are stable, the names may change.
pub fn default_categories() -> Value {
    let list: &[(&str, &str, &str)] = &[
        ("games", "游戏", "Games"),
        ("anime", "动漫", "Anime and comics"),
        ("music", "音乐", "Music"),
        ("film", "影视", "Film and TV"),
        ("books", "读书", "Books"),
        ("tech", "科技", "Technology"),
        ("programming", "编程", "Programming"),
        ("photography", "摄影", "Photography"),
        ("art", "艺术与设计", "Art and design"),
        ("crafts", "手作", "Crafts"),
        ("travel", "旅行", "Travel"),
        ("food", "美食", "Food"),
        ("sports", "运动", "Sports"),
        ("fitness", "健身", "Fitness"),
        ("outdoors", "户外", "Outdoors"),
        ("pets", "宠物", "Pets"),
        ("learning", "学习", "Learning"),
        ("languages", "语言", "Languages"),
        ("careers", "职场", "Careers"),
        ("finance", "财经", "Finance"),
        ("parenting", "亲子", "Parenting"),
        ("health", "健康", "Health"),
        ("cars", "汽车", "Cars"),
        ("local", "同城", "Local"),
        ("charity", "公益", "Charity"),
        ("other", "其他", "Other"),
    ];
    Value::Array(
        list.iter()
            .map(
                |(key, zh, en)| serde_json::json!({"key": key, "names": {"zh-Hans": zh, "en": en}}),
            )
            .collect(),
    )
}
