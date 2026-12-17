// SPDX-License-Identifier: AGPL-3.0-only

//! The two development servers, their databases, and small helpers.

use std::future::Future;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// One development homeserver of `tools/dev/env.sh up`.
#[derive(Debug)]
pub struct Server {
    pub label: &'static str,
    pub url: &'static str,
    pub name: &'static str,
    pub db: &'static str,
    pub container: &'static str,
}

pub static HS1: Server = Server {
    label: "hs1",
    url: "http://127.0.0.1:8008",
    name: "hs1.usir.test",
    db: "usir-dev-hs1-db-1",
    container: "usir-dev-hs1-1",
};

pub static HS2: Server = Server {
    label: "hs2",
    url: "http://127.0.0.1:8009",
    name: "hs2.usir.test",
    db: "usir-dev-hs2-db-1",
    container: "usir-dev-hs2-1",
};

/// Runs one SQL statement in the server's database; rows as `a|b` lines.
pub fn sql(server: &Server, statement: &str) -> Result<String> {
    let out = Command::new("docker")
        .args([
            "exec", server.db, "psql", "-U", "synapse", "-d", "synapse", "-At", "-c", statement,
        ])
        .output()
        .context("run psql")?;
    if !out.status.success() {
        bail!(
            "psql on {}: {}",
            server.label,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Stores tunables of the U社 module (None: back to the default) and
/// restarts the server so that it reads them.
pub async fn set_tunables(server: &Server, values: &[(&str, Option<serde_json::Value>)]) -> Result<()> {
    let now = now_ms();
    for (name, value) in values {
        match value {
            None => sql(
                server,
                &format!("DELETE FROM usir_common_tunables WHERE name = '{name}'"),
            )?,
            Some(value) => {
                let encoded = value.to_string().replace('\'', "''");
                sql(
                    server,
                    &format!(
                        "INSERT INTO usir_common_tunables (name, value, updated_ts) VALUES ('{name}', '{encoded}', {now}) \
                         ON CONFLICT (name) DO UPDATE SET value = excluded.value, updated_ts = excluded.updated_ts"
                    ),
                )?
            }
        };
    }
    restart(server).await
}

/// Restarts the homeserver's container and waits until it answers again.
pub async fn restart(server: &Server) -> Result<()> {
    let out = Command::new("docker").args(["restart", server.container]).output()?;
    if !out.status.success() {
        bail!(
            "restart {}: {}",
            server.label,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let http = matrix_sdk::reqwest::Client::new();
    let url = format!("{}/_matrix/client/versions", server.url);
    wait_for(&format!("{} back up", server.label), Duration::from_secs(300), || {
        let http = http.clone();
        let url = url.clone();
        async move {
            Ok(match http.get(&url).send().await {
                Ok(r) if r.status().is_success() => Some(()),
                _ => None,
            })
        }
    })
    .await
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Percent-encodes one path segment.
pub fn enc(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len() * 3);
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Polls `probe` every 250 ms until it gives a value.
pub async fn wait_for<T, F, Fut>(what: &str, timeout: Duration, mut probe: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Option<T>>>,
{
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = probe().await? {
            return Ok(value);
        }
        if Instant::now() >= deadline {
            bail!("timed out after {timeout:?} waiting for {what}");
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

pub fn secs(d: Duration) -> f64 {
    (d.as_secs_f64() * 1000.0).round() / 1000.0
}
