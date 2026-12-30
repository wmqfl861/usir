// SPDX-License-Identifier: AGPL-3.0-only

//! A request to a server and its answer.
//!
//! What a server answers can be anything: it is read up to a limit, and what
//! it says ends up in no error message.

use std::error::Error as _;
use std::io;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use reqwest::header::{CONTENT_TYPE, DATE, LOCATION};
use reqwest::{Client, ClientBuilder, Method, Url, redirect};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use usir_types::error::codes;
use usir_types::tls::is_about_the_date;
use usir_types::{Clock, ErrorKind, Result, Timestamp, UsirError};

use crate::install_tls_provider;

/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a request and its answer may take. A server sends a mail or a
/// text message before it answers, which can take it a while.
const TIMEOUT: Duration = Duration::from_secs(60);

/// How long a connection stays open for the next request. A phone changes
/// between networks, and a request on a connection of the last one would
/// wait for an answer that cannot come.
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);

/// How long a connection over which an answer is due may be quiet before the
/// server is asked whether it is still there, and how long it has to say so:
/// as for the requests of matrix-sdk (`usir-matrix`, http.rs). It says so
/// also while it works on the answer.
const ASK_AFTER: Duration = Duration::from_secs(15);
const SAY_WITHIN: Duration = Duration::from_secs(10);

/// The most bytes of an answer that are read, but for a request that says
/// more. The longest of the others are what a server says about itself, with
/// up to 64 KiB of announcements, and a page of the directory, with 20
/// descriptions of up to 1000 characters.
pub(super) const MAX_ANSWER_BYTES: usize = 256 * 1024;

/// The same for a page of what a server keeps about an account: up to 1 MiB
/// of its messages, or every room and every setting that it has.
pub(super) const MAX_OWN_DATA_BYTES: usize = 16 * 1024 * 1024;

/// Makes requests; one for the whole app.
#[derive(Clone)]
pub(super) struct Http {
    client: Client,
    pub(super) clock: Arc<dyn Clock>,
}

impl Http {
    /// `clock` says what time it is when a server does not.
    pub(super) fn new(clock: Arc<dyn Clock>) -> Result<Self> {
        install_tls_provider();
        Self::with(builder(ASK_AFTER, SAY_WITHIN), clock)
    }

    fn with(client: ClientBuilder, clock: Arc<dyn Clock>) -> Result<Self> {
        Ok(Self {
            client: client.build().map_err(|_| UsirError::internal("http: no client"))?,
            clock,
        })
    }

    /// Sends one request and reads the answer. `step` names it in errors.
    /// Fails with `Network` when there is no answer.
    pub(super) async fn send(&self, step: &'static str, request: Request<'_>) -> Result<Answer> {
        let mut builder = self.client.request(request.method, request.url);
        if let Some(token) = request.access_token {
            builder = builder.bearer_auth(token);
        }
        if let Some(body) = request.body {
            builder = builder.header(CONTENT_TYPE, "application/json").body(body.to_string());
        }
        let mut response = builder.send().await.map_err(|e| no_answer(step, &e))?;
        let (received, uptime) = (self.clock.now(), self.clock.uptime());
        let header = |name| response.headers().get(name)?.to_str().ok();
        let (date, location) = (header(DATE).and_then(http_date), header(LOCATION).map(str::to_owned));
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| no_answer(step, &e))? {
            if body.len() + chunk.len() > request.max_answer_bytes {
                // No answer of C3: nothing of it can be read.
                body.clear();
                break;
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Answer {
            step,
            status: response.status().as_u16(),
            date,
            received,
            uptime,
            location,
            body,
        })
    }
}

fn builder(ask_after: Duration, say_within: Duration) -> ClientBuilder {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .pool_idle_timeout(IDLE_TIMEOUT)
        .http2_keep_alive_interval(ask_after)
        .http2_keep_alive_timeout(say_within)
        // A server that sends the requests elsewhere is not as C3 says;
        // looking up where a server is follows by hand.
        .redirect(redirect::Policy::none())
}

/// A request.
pub(super) struct Request<'a> {
    pub(super) method: Method,
    pub(super) url: Url,
    pub(super) access_token: Option<&'a str>,
    pub(super) body: Option<Value>,
    /// The most bytes of the answer that are read.
    pub(super) max_answer_bytes: usize,
}

impl Request<'_> {
    /// Asks for what is at `url`.
    pub(super) fn get(url: Url) -> Self {
        Self {
            method: Method::GET,
            url,
            access_token: None,
            body: None,
            max_answer_bytes: MAX_ANSWER_BYTES,
        }
    }
}

/// The clock of a server, as an answer of it had it.
#[derive(Clone, Copy)]
pub(super) struct ServerClock {
    /// What it showed.
    date: Timestamp,
    /// How long this phone had been running then.
    uptime: Duration,
}

impl ServerClock {
    /// What it shows now. That does not depend on what the user did to the
    /// `clock` of this phone since.
    pub(super) fn now(&self, clock: &dyn Clock) -> Timestamp {
        self.date.saturating_add(clock.uptime().saturating_sub(self.uptime))
    }
}

/// What a server answered.
pub(super) struct Answer {
    step: &'static str,
    pub(super) status: u16,
    /// The time on the server, if it said so.
    pub(super) date: Option<Timestamp>,
    /// The time here when the answer began to come, and how long this phone
    /// had been running then.
    received: Timestamp,
    uptime: Duration,
    /// Where to ask instead.
    pub(super) location: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    /// The clock of the server, if it said what time it is.
    pub(super) fn server_clock(&self) -> Option<ServerClock> {
        Some(ServerClock {
            date: self.date?,
            uptime: self.uptime,
        })
    }

    /// How long something counts that ends at `end`, by the server's clock.
    pub(super) fn time_until(&self, end: i64) -> Duration {
        let now = self.date.unwrap_or(self.received);
        Timestamp::from_millis(end).saturating_duration_since(now)
    }

    /// How long ago something was that happened at `then`, by the server's
    /// clock.
    pub(super) fn time_since(&self, then: i64) -> Duration {
        let now = self.date.unwrap_or(self.received);
        now.saturating_duration_since(Timestamp::from_millis(then))
    }

    /// The JSON of the answer, whatever its status is.
    pub(super) fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    /// What the server answered, or its refusal.
    pub(super) fn read<T: DeserializeOwned>(&self) -> Result<T> {
        if self.status != 200 {
            return Err(self.refusal());
        }
        // The text of the error can have a part of the answer in it.
        serde_json::from_slice(&self.body).map_err(|_| self.not_as_agreed("other fields"))
    }

    /// The error of an answer that is not a success.
    fn refusal(&self) -> UsirError {
        match self.status {
            400..=599 => {
                let fields = match self.json() {
                    Some(Value::Object(fields)) => fields,
                    _ => Map::new(),
                };
                UsirError::from_answer(self.step, self.status, &fields)
            }
            status => self.not_as_agreed(&format!("HTTP {status}")),
        }
    }

    /// See [`not_as_agreed`].
    pub(super) fn not_as_agreed(&self, what: &str) -> UsirError {
        not_as_agreed(self.step, what)
    }
}

/// The error of an answer that is not as C3 says: this server is not well,
/// or somebody else answers in its place.
pub(super) fn not_as_agreed(step: &str, what: &str) -> UsirError {
    let message = format!("{step}: not an answer of this interface ({what})");
    UsirError::new(ErrorKind::Unavailable, codes::M_UNKNOWN, message)
}

/// The error of a request without an answer. The text of `error` has the
/// address in it, so only what kind of error it was goes on.
fn no_answer(step: &str, error: &reqwest::Error) -> UsirError {
    if error.is_builder() {
        return UsirError::internal(format!("{step}: not a request"));
    }
    if is_about_the_date(error) {
        return UsirError::certificate_date(format!("{step}: the server's certificate is not good at this time"));
    }
    let what = match (error.is_timeout(), error.is_connect()) {
        (true, _) => "no answer in time",
        (_, true) => "no connection",
        _ => "the connection was lost",
    };
    let mut cause = error.source();
    while let Some(inner) = cause {
        if let Some(io) = inner.downcast_ref::<io::Error>() {
            return UsirError::network(format!("{step}: {what} ({})", io.kind()));
        }
        cause = inner.source();
    }
    UsirError::network(format!("{step}: {what}"))
}

/// The time in an HTTP date.
fn http_date(text: &str) -> Option<Timestamp> {
    let since_epoch = httpdate::parse_http_date(text).ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(Timestamp::from_millis(i64::try_from(since_epoch.as_millis()).ok()?))
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use usir_testkit::clock::ManualClock;
    use usir_types::clock::timeout;

    use super::*;
    use crate::SystemClock;

    /// Whoever taps on something with a connection of the last network would
    /// wait for [`TIMEOUT`] otherwise.
    #[tokio::test]
    async fn a_connection_over_which_nothing_comes_is_given_up() {
        // The system takes the connection, and nobody ever says a word.
        let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let moment = Duration::from_millis(100);
        let client = builder(moment, moment).http2_prior_knowledge();
        let http = Http::with(client, Arc::new(ManualClock::default())).unwrap();
        let request = http.send("ask", Request::get(url.parse().unwrap()));
        let answer = timeout(&SystemClock, TIMEOUT / 4, request).await;
        let error = answer.expect("it is given up long before").err().unwrap();
        assert_eq!(error.kind, ErrorKind::Network);
    }
}
