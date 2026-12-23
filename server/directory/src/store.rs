// SPDX-License-Identifier: AGPL-3.0-only

//! PostgreSQL storage.

use std::str::FromStr;

use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgPool, PgPoolOptions, PgRow};
use sqlx::types::Json;
use sqlx::{Postgres, Row, Transaction};

use crate::canonical;
use crate::card::Card;
use crate::text;

/// Migrations, applied in order. Never edit one that has been released; add a
/// new one instead.
const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/0001_init.sql")),
    (2, include_str!("../migrations/0002_reports.sql")),
    (3, include_str!("../migrations/0003_admin.sql")),
];

/// Advisory lock key that serialises migrations between processes.
const MIGRATION_LOCK: i64 = 0x7573_6972_6469_7231; // "usirdir1"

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
    pub submitted_ts: i64,
    pub status_ts: i64,
    pub last_ok_ts: Option<i64>,
    pub next_fetch_ts: Option<i64>,
    pub attempts: i32,
    pub unreachable_since_ts: Option<i64>,
}

/// Columns read into an [`Entry`]. A macro so that queries stay `'static`
/// literals, which sqlx accepts without an injection audit.
macro_rules! entry_columns {
    () => {
        "server_name, space_id, status, card, content_hash, approved_hash, review_reason, \
         last_error, admin_note, submitted_ts, status_ts, last_ok_ts, next_fetch_ts, attempts, \
         unreachable_since_ts"
    };
}

/// Columns read into a [`ReportRow`].
macro_rules! report_columns {
    () => {
        "id, from_server, source_report_id, server_name, space_id, report, received_ts, state, \
         state_ts, note"
    };
}

/// Condition of the updates that write the result of a pull: communities that
/// an operator removed, or whose server was refused, while the pull ran are
/// left alone.
macro_rules! fetch_guard {
    () => {
        "server_name = $1 AND space_id = $2 AND status NOT IN ('removed', 'rejected_server')"
    };
}

fn entry_from_row(row: &PgRow) -> Result<Entry, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let card: Option<Json<Card>> = row.try_get("card")?;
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
        submitted_ts: row.try_get("submitted_ts")?,
        status_ts: row.try_get("status_ts")?,
        last_ok_ts: row.try_get("last_ok_ts")?,
        next_fetch_ts: row.try_get("next_fetch_ts")?,
        attempts: row.try_get("attempts")?,
        unreachable_since_ts: row.try_get("unreachable_since_ts")?,
    })
}

/// Result of a submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitResult {
    /// The community will be pulled soon.
    Queued,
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

/// A claimed fetch.
#[derive(Debug, Clone)]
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
    })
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

    /// Records a submission.
    pub async fn submit(
        &self,
        server_name: &str,
        space_id: &str,
        now: i64,
        pending_limit: i64,
    ) -> Result<SubmitResult, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let rejected: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM rejected_servers WHERE server_name = $1)",
        )
        .bind(server_name)
        .fetch_one(&mut *tx)
        .await?;
        if rejected {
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
                sqlx::query(
                    "INSERT INTO entries (server_name, space_id, status, submitted_ts, status_ts, \
                     next_fetch_ts) VALUES ($1, $2, 'pending', $3, $3, $3)",
                )
                .bind(server_name)
                .bind(space_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
        Ok(SubmitResult::Queued)
    }

    /// Claims up to `limit` due fetches. A claim moves the next fetch time
    /// `lease_ms` ahead, so a crashed worker's fetches are retried later.
    pub async fn claim_due(
        &self,
        now: i64,
        lease_ms: i64,
        limit: i64,
    ) -> Result<Vec<Claimed>, sqlx::Error> {
        let rows = sqlx::query(
            "UPDATE entries SET next_fetch_ts = $1 + $2 \
             WHERE (server_name, space_id) IN ( \
                 SELECT server_name, space_id FROM entries \
                 WHERE next_fetch_ts IS NOT NULL AND next_fetch_ts <= $1 \
                 ORDER BY next_fetch_ts LIMIT $3 FOR UPDATE SKIP LOCKED) \
             RETURNING server_name, space_id, status, attempts, unreachable_since_ts, approved_hash, \
                 last_ok_ts",
        )
        .bind(now)
        .bind(lease_ms)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(claimed_from_row).collect()
    }

    /// Claims one community if its fetch is due, as [`Store::claim_due`]
    /// does. `None` when it is not due or another worker holds it.
    pub async fn claim_one(
        &self,
        server_name: &str,
        space_id: &str,
        now: i64,
        lease_ms: i64,
    ) -> Result<Option<Claimed>, sqlx::Error> {
        let row = sqlx::query(
            "UPDATE entries SET next_fetch_ts = $3 + $4 \
             WHERE (server_name, space_id) IN ( \
                 SELECT server_name, space_id FROM entries \
                 WHERE server_name = $1 AND space_id = $2 \
                   AND next_fetch_ts IS NOT NULL AND next_fetch_ts <= $3 \
                 FOR UPDATE SKIP LOCKED) \
             RETURNING server_name, space_id, status, attempts, unreachable_since_ts, approved_hash, \
                 last_ok_ts",
        )
        .bind(server_name)
        .bind(space_id)
        .bind(now)
        .bind(lease_ms)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(claimed_from_row).transpose()
    }

    /// Writes the result of a pull. Communities that an operator removed, or
    /// whose server was refused, while the pull ran are left alone.
    pub async fn apply(
        &self,
        server_name: &str,
        space_id: &str,
        now: i64,
        update: FetchUpdate,
    ) -> Result<(), sqlx::Error> {
        match update {
            FetchUpdate::Good {
                card,
                status,
                review_reason,
                next_fetch_ts,
            } => {
                let (tokens, name_tokens) = card_tokens(&card);
                let hash = content_hash(&card);
                sqlx::query(concat!(
                    "UPDATE entries SET status = $3, card = $4, tokens = $5, name_tokens = $6, \
                     member_count = $7, updated_ts = $8, content_hash = $9, review_reason = $10, \
                     last_error = NULL, last_ok_ts = $11, next_fetch_ts = $12, attempts = 0, \
                     unreachable_since_ts = NULL, \
                     status_ts = CASE WHEN status = $3 THEN status_ts ELSE $11 END WHERE ",
                    fetch_guard!()
                ))
                .bind(server_name)
                .bind(space_id)
                .bind(status.as_str())
                .bind(Json(&card))
                .bind(&tokens)
                .bind(&name_tokens)
                .bind(card.member_count)
                .bind(card.updated_ts)
                .bind(&hash)
                .bind(review_reason)
                .bind(now)
                .bind(next_fetch_ts)
                .execute(&self.pool)
                .await?;
            }
            FetchUpdate::Delist { reason } => {
                sqlx::query(concat!(
                    "UPDATE entries SET status = 'delisted', status_ts = $3, last_error = $4, \
                     next_fetch_ts = NULL, tokens = '{}', name_tokens = '{}', attempts = 0, \
                     unreachable_since_ts = NULL WHERE ",
                    fetch_guard!()
                ))
                .bind(server_name)
                .bind(space_id)
                .bind(now)
                .bind(reason)
                .execute(&self.pool)
                .await?;
            }
            FetchUpdate::Drop => {
                sqlx::query(concat!(
                    "DELETE FROM entries WHERE ",
                    fetch_guard!(),
                    " AND status = 'pending'"
                ))
                .bind(server_name)
                .bind(space_id)
                .execute(&self.pool)
                .await?;
            }
            FetchUpdate::Unreachable {
                status,
                attempts,
                unreachable_since_ts,
                next_fetch_ts,
                reason,
            } => {
                let delisting = status == Status::Unreachable;
                sqlx::query(concat!(
                    "UPDATE entries SET status = $3, attempts = $4, unreachable_since_ts = $5, \
                     next_fetch_ts = $6, last_error = $7, \
                     status_ts = CASE WHEN status = $3 THEN status_ts ELSE $8 END, \
                     tokens = CASE WHEN $9 THEN '{}'::text[] ELSE tokens END, \
                     name_tokens = CASE WHEN $9 THEN '{}'::text[] ELSE name_tokens END WHERE ",
                    fetch_guard!()
                ))
                .bind(server_name)
                .bind(space_id)
                .bind(status.as_str())
                .bind(attempts)
                .bind(unreachable_since_ts)
                .bind(next_fetch_ts)
                .bind(reason)
                .bind(now)
                .bind(delisting)
                .execute(&self.pool)
                .await?;
            }
        }
        Ok(())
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

    /// Puts a fetched report into the queue as open; `false` when the queue
    /// already has it.
    pub async fn insert_report(
        &self,
        report: &NewReport<'_>,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let done = sqlx::query(
            "INSERT INTO reports (id, from_server, source_report_id, server_name, space_id, report, \
             received_ts, state, state_ts) VALUES ($1, $2, $3, $4, $5, $6, $7, 'open', $7) \
             ON CONFLICT DO NOTHING",
        )
        .bind(report.id)
        .bind(report.from_server)
        .bind(report.source_report_id)
        .bind(report.server_name)
        .bind(report.space_id)
        .bind(Json(report.report))
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// The queue, newest first, optionally in one state.
    pub async fn list_reports(
        &self,
        state: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ReportRow>, sqlx::Error> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            report_columns!(),
            " FROM reports WHERE ($1::text IS NULL OR state = $1) \
             ORDER BY received_ts DESC, id LIMIT $2 OFFSET $3"
        ))
        .bind(state)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(report_from_row).collect()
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
        now: i64,
    ) -> Result<Option<ReportRow>, sqlx::Error> {
        let row = sqlx::query(concat!(
            "UPDATE reports SET state_ts = CASE WHEN state = $2 THEN state_ts ELSE $3 END, \
             state = $2, note = COALESCE($4, note) WHERE id = $1 RETURNING ",
            report_columns!()
        ))
        .bind(id)
        .bind(state)
        .bind(now)
        .bind(note)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(report_from_row).transpose()
    }

    /// Deletes the reports resolved before `before`; how many there were.
    pub async fn delete_resolved_reports(&self, before: i64) -> Result<u64, sqlx::Error> {
        let done = sqlx::query("DELETE FROM reports WHERE state = 'resolved' AND state_ts < $1")
            .bind(before)
            .execute(&self.pool)
            .await?;
        Ok(done.rows_affected())
    }

    /// Records what an operator did, for the directory's own log.
    pub async fn record_admin_action(
        &self,
        session_id: &str,
        action: &str,
        target: &str,
        now: i64,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO admin_actions (ts, session_id, action, target) VALUES ($1, $2, $3, $4)",
        )
        .bind(now)
        .bind(session_id)
        .bind(action)
        .bind(target)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The latest operator actions, newest first.
    pub async fn admin_actions(&self, limit: i64) -> Result<Vec<AdminAction>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT ts, session_id, action, target FROM admin_actions \
             ORDER BY ts DESC, id DESC LIMIT $1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(AdminAction {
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
    pub async fn set_categories(&self, body: &Value) -> Result<i32, sqlx::Error> {
        sqlx::query_scalar(
            "UPDATE categories SET version = version + 1, body = $1 RETURNING version",
        )
        .bind(Json(body))
        .fetch_one(&self.pool)
        .await
    }

    pub async fn keywords(&self) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT keyword FROM keywords ORDER BY keyword")
            .fetch_all(&self.pool)
            .await
    }

    /// Replaces the keywords. Listed communities that now match one move to
    /// review, unless an operator approved exactly their current content.
    pub async fn set_keywords(&self, keywords: &[String], now: i64) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM keywords")
            .execute(&mut *tx)
            .await?;
        for k in keywords {
            sqlx::query(
                "INSERT INTO keywords (keyword, added_ts) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(k)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        refilter(&mut tx, keywords, now).await?;
        tx.commit().await
    }

    pub async fn rejected_servers(&self) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar("SELECT server_name FROM rejected_servers ORDER BY server_name")
            .fetch_all(&self.pool)
            .await
    }

    /// Replaces the refused servers. Their communities leave the index;
    /// communities of servers taken off the list are pulled again.
    pub async fn set_rejected_servers(
        &self,
        servers: &[String],
        now: i64,
    ) -> Result<(), sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM rejected_servers WHERE NOT (server_name = ANY($1))")
            .bind(servers)
            .execute(&mut *tx)
            .await?;
        for s in servers {
            sqlx::query("INSERT INTO rejected_servers (server_name, added_ts) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                .bind(s)
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            "UPDATE entries SET status = 'rejected_server', status_ts = $2, next_fetch_ts = NULL, \
             tokens = '{}', name_tokens = '{}' \
             WHERE server_name = ANY($1) AND status <> 'rejected_server'",
        )
        .bind(servers)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE entries SET status = 'pending', status_ts = $2, next_fetch_ts = $2, attempts = 0 \
             WHERE status = 'rejected_server' AND NOT (server_name = ANY($1))",
        )
        .bind(servers)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }

    /// Operator decision on one community: `listed = false` removes it and
    /// keeps it out; `listed = true` restores a removed community or approves
    /// a held one (for its current content). A note alone leaves the status
    /// and its time as they are.
    pub async fn set_listed(
        &self,
        server_name: &str,
        space_id: &str,
        listed: bool,
        note: Option<&str>,
        now: i64,
    ) -> Result<bool, sqlx::Error> {
        let result = if listed {
            sqlx::query(
                "UPDATE entries SET \
                    status = CASE WHEN status = 'review' THEN 'listed' \
                                  WHEN status = 'removed' THEN 'pending' ELSE status END, \
                    approved_hash = CASE WHEN status = 'review' THEN content_hash ELSE approved_hash END, \
                    review_reason = CASE WHEN status = 'review' THEN NULL ELSE review_reason END, \
                    next_fetch_ts = CASE WHEN status = 'removed' THEN $3 ELSE next_fetch_ts END, \
                    status_ts = CASE WHEN status IN ('review', 'removed') THEN $3 ELSE status_ts END, \
                    admin_note = COALESCE($4, admin_note) \
                 WHERE server_name = $1 AND space_id = $2 AND status <> 'rejected_server'",
            )
        } else {
            sqlx::query(
                "UPDATE entries SET status = 'removed', next_fetch_ts = NULL, \
                    status_ts = CASE WHEN status = 'removed' THEN status_ts ELSE $3 END, \
                    tokens = '{}', name_tokens = '{}', admin_note = COALESCE($4, admin_note) \
                 WHERE server_name = $1 AND space_id = $2",
            )
        }
        .bind(server_name)
        .bind(space_id)
        .bind(now)
        .bind(note)
        .execute(&self.pool)
        .await?;
        if listed {
            // An approved listing gets its tokens back from the stored card.
            if let Some(entry) = self.entry(server_name, space_id).await?
                && entry.status == Status::Listed
                && let Some(card) = entry.card
            {
                let (tokens, name_tokens) = card_tokens(&card);
                sqlx::query(
                    "UPDATE entries SET tokens = $3, name_tokens = $4 WHERE server_name = $1 AND space_id = $2",
                )
                .bind(server_name)
                .bind(space_id)
                .bind(&tokens)
                .bind(&name_tokens)
                .execute(&self.pool)
                .await?;
            }
        }
        Ok(result.rows_affected() > 0)
    }

    /// Entries for the operator, newest status change first.
    pub async fn list_entries(
        &self,
        statuses: &[Status],
        limit: i64,
        offset: i64,
    ) -> Result<Vec<Entry>, sqlx::Error> {
        let statuses: Vec<&str> = statuses.iter().map(|s| s.as_str()).collect();
        let rows = sqlx::query(concat!(
            "SELECT ",
            entry_columns!(),
            " FROM entries WHERE status = ANY($1) \
             ORDER BY status_ts DESC, server_name, space_id LIMIT $2 OFFSET $3"
        ))
        .bind(&statuses)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(entry_from_row).collect()
    }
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

/// The texts of a card that the keyword filter reads.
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
    pub report: &'a Value,
}

/// One entry of the operators' log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAction {
    pub ts: i64,
    pub session_id: String,
    pub action: String,
    pub target: String,
}

/// A report in the queue.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportRow {
    pub id: String,
    pub from_server: String,
    pub source_report_id: String,
    pub server_name: String,
    pub space_id: String,
    pub report: Value,
    pub received_ts: i64,
    pub state: String,
    pub state_ts: i64,
    pub note: Option<String>,
}

fn report_from_row(row: &PgRow) -> Result<ReportRow, sqlx::Error> {
    Ok(ReportRow {
        id: row.try_get("id")?,
        from_server: row.try_get("from_server")?,
        source_report_id: row.try_get("source_report_id")?,
        server_name: row.try_get("server_name")?,
        space_id: row.try_get("space_id")?,
        report: row.try_get::<Json<Value>, _>("report")?.0,
        received_ts: row.try_get("received_ts")?,
        state: row.try_get("state")?,
        state_ts: row.try_get("state_ts")?,
        note: row.try_get("note")?,
    })
}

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
