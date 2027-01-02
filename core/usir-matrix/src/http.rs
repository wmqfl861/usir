// SPDX-License-Identifier: AGPL-3.0-only

//! What the requests go with. matrix-sdk takes a client of ours for its own,
//! which does two things:
//!
//! - It finds out that a connection is dead. When a phone changes to another
//!   network, or a network forgets a connection that was quiet for a while,
//!   nothing says so. A sync would wait a minute for its answer, and over
//!   HTTP/2, where all requests share a connection, the next ones would go the
//!   same way. This client asks a server that has said nothing for a while
//!   whether it is still there, and closes the connection when no answer
//!   comes. The SDK's own does that too since 0.21, but also while nobody
//!   waits for an answer. Over HTTP/1.1 the system does so (`SO_KEEPALIVE`,
//!   which reqwest sets).
//! - It says when the answer to a sync begins to come ([`Waiting`]), which
//!   `Client::sync_once` does not. Until then a sync can be given up without
//!   any loss. Afterwards only what has come of the answer is lost, as long as
//!   the SDK has not begun to take it in: that it does when all of it is
//!   there, and from then on the sync has to go on. The server gives most of a
//!   sync only once, and the SDK writes down that it has it before anybody
//!   else has seen it.
//!
//! Files go with others ([`Files`]).

use std::error::Error;
use std::iter;
use std::pin::pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::future::{Either, select};
use matrix_sdk::reqwest::{self, redirect, retry, tls};
use tokio::sync::watch;
use usir_types::{Result, UsirError};

use crate::taking_in;

/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a connection over which an answer is due may be quiet before the
/// server is asked whether it is still there, and how long it has to say so.
const ASK_AFTER: Duration = Duration::from_secs(15);
const SAY_WITHIN: Duration = Duration::from_secs(10);

/// How long it has while a file goes there. The question waits behind what has
/// been written of the file, which is as much as the server takes in before it
/// has looked at any: with ours 1 MiB, for which a slow network needs more
/// than a minute.
const SAY_WITHIN_AN_UPLOAD: Duration = Duration::from_secs(90);

/// How long a connection stays open for the next request. Longer than a sync
/// waits for news, or each would need a new one.
const IDLE_TIMEOUT: Duration = Duration::from_secs(45);

/// The client for matrix-sdk. It tells `waiting` of the answers to syncs.
pub(crate) fn client(waiting: Arc<Waiting>) -> Result<reqwest::Client> {
    builder(waiting, ASK_AFTER, SAY_WITHIN)
        .build()
        .map_err(|_| UsirError::internal("http: no client"))
}

/// What files go with. The connections are their own, so that nothing else
/// waits behind the bytes of a file.
pub(crate) struct Files {
    /// `None` when the next file is to have new connections.
    clients: Mutex<Option<ForFiles>>,
    builder: fn(Duration) -> reqwest::ClientBuilder,
}

/// The clients for the two ways. A request may take as long as it does.
#[derive(Clone)]
pub(crate) struct ForFiles {
    pub(crate) uploads: reqwest::Client,
    /// Finds out sooner that a connection is dead.
    pub(crate) downloads: reqwest::Client,
}

impl Files {
    pub(crate) fn new() -> Result<Self> {
        Self::with(of_files)
    }

    fn with(builder: fn(Duration) -> reqwest::ClientBuilder) -> Result<Self> {
        let files = Self {
            clients: Mutex::default(),
            builder,
        };
        files.clients()?;
        Ok(files)
    }

    /// The clients for the next file.
    pub(crate) fn clients(&self) -> Result<ForFiles> {
        let mut clients = self.clients.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(clients) = &*clients {
            return Ok(clients.clone());
        }
        let client = |say_within| {
            let client = (self.builder)(say_within).build();
            client.map_err(|_| UsirError::internal("http: no client for files"))
        };
        let new = ForFiles {
            uploads: client(SAY_WITHIN_AN_UPLOAD)?,
            downloads: client(SAY_WITHIN)?,
        };
        Ok(clients.insert(new).clone())
    }

    /// The next file has new connections. Those from before may lead nowhere,
    /// and it takes a while until that is found out.
    pub(crate) fn leave(&self) {
        *self.clients.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Runs `upload` to its end. Whoever drops this before gives the upload
    /// up, because the server says nothing or the phone has another network.
    /// Its connection may well be dead then, and still take more than a
    /// minute to find that out, so that the next file has to have another.
    pub(crate) async fn run<T>(&self, upload: impl Future<Output = T>) -> T {
        struct GivenUp<'a>(Option<&'a Files>);

        impl Drop for GivenUp<'_> {
            fn drop(&mut self) {
                if let Some(files) = self.0 {
                    files.leave();
                }
            }
        }

        let mut given_up = GivenUp(Some(self));
        let done = upload.await;
        given_up.0 = None;
        done
    }
}

fn of_files(say_within: Duration) -> reqwest::ClientBuilder {
    builder(Arc::default(), ASK_AFTER, say_within)
        // What unpacks an answer does not say how long it is.
        .no_gzip()
        // The homeserver has them itself.
        .redirect(redirect::Policy::none())
}

/// What keeps others out of the connection is as in the SDK's own client
/// (`HttpSettings::make_client`): at least TLS 1.2, certificates always
/// checked, redirects as reqwest follows them. This one does not come from
/// that one, so compare the two whenever matrix-sdk is upgraded.
fn builder(waiting: Arc<Waiting>, ask_after: Duration, say_within: Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent("usir")
        .min_tls_version(tls::Version::TLS_1_2)
        .connect_timeout(CONNECT_TIMEOUT)
        .pool_idle_timeout(IDLE_TIMEOUT)
        .http2_keep_alive_interval(ask_after)
        .http2_keep_alive_timeout(say_within)
        .retry(watch(waiting))
}

/// Tells `waiting` of the answers to syncs. What reqwest calls a policy for
/// retries is the only thing that it shows every answer to as soon as it
/// begins to come. About retries this one says the same as reqwest's own:
/// what the server says it has not touched goes once more.
fn watch(waiting: Arc<Waiting>) -> retry::Builder {
    /// Every host is the homeserver: the SDK asks no other one.
    struct Homeserver;

    impl PartialEq<&str> for Homeserver {
        fn eq(&self, _: &&str) -> bool {
            true
        }
    }

    retry::for_host(Homeserver).no_budget().classify_fn(move |attempt| {
        if attempt.status().is_some() {
            let is_sync = attempt.uri().path().ends_with("/sync");
            let is_watched = taking_in::answer_comes(is_sync);
            if is_sync {
                // Nobody says it later when the SDK is left to itself.
                waiting.is_at(if is_watched { Stage::Answered } else { Stage::TakenIn });
            }
        }
        if attempt.error().is_some_and(is_untouched) {
            attempt.retryable()
        } else {
            attempt.success()
        }
    })
}

/// Whether the request failed because the server closed the connection, or
/// refused the request, without having looked at it (RFC 9113, 6.8 and 8.7).
fn is_untouched(error: &(dyn Error + 'static)) -> bool {
    let causes = iter::successors(Some(error), |&error| error.source());
    let mut causes = causes.filter_map(|cause| cause.downcast_ref::<h2::Error>());
    causes.any(|error| {
        error.is_remote()
            && match error.reason() {
                Some(h2::Reason::NO_ERROR) => error.is_go_away(),
                Some(h2::Reason::REFUSED_STREAM) => error.is_reset(),
                _ => false,
            }
    })
}

/// How far a sync is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Nothing of the answer has come.
    #[default]
    Asked,
    /// It comes, and the rest of it may never do.
    Answered,
    /// All of it is there, and the SDK takes it in.
    TakenIn,
}

/// The sync that waits for the server, if one does.
#[derive(Default)]
pub(crate) struct Waiting {
    stage: Mutex<Stage>,
    calls: watch::Sender<Calls>,
}

/// How often it was to end so far.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Calls {
    /// In whichever way.
    all: u64,
    /// Also when a part of the answer was there.
    with_a_part: u64,
}

impl Waiting {
    /// A sync begins, one at a time. From here on it can be given up.
    pub(crate) fn begin(&self) -> Attempt<'_> {
        let calls = self.calls.subscribe();
        let before = *calls.borrow();
        Attempt {
            waiting: self,
            before,
            calls,
        }
    }

    /// Gives the sync up that waits; once the answer has begun to come only
    /// if this is to be so `with_a_part` of it.
    pub(crate) fn give_up(&self, with_a_part: bool) {
        self.calls.send_modify(|calls| {
            calls.all += 1;
            calls.with_a_part += u64::from(with_a_part);
        });
    }

    /// Runs `sync`, a part of the one that has begun, to its end, or until
    /// `end` comes before its answer: `None`.
    pub(crate) async fn run_until<T>(&self, end: impl Future<Output = ()>, sync: impl Future<Output = T>) -> Option<T> {
        // The end first: when it has come already, nothing is asked at all.
        match select(pin!(end), pin!(sync)).await {
            Either::Right((done, _)) => Some(done),
            // Nobody else polls the sync: when it has not seen the answer by
            // now, it has done nothing with it.
            Either::Left(((), _)) if self.stage() == Stage::Asked => None,
            Either::Left(((), sync)) => Some(sync.await),
        }
    }

    /// The sync is this far now.
    pub(crate) fn is_at(&self, stage: Stage) {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner) = stage;
    }

    fn stage(&self) -> Stage {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A sync that [`Waiting`] knows of.
pub(crate) struct Attempt<'a> {
    waiting: &'a Waiting,
    /// How it was when this began.
    before: Calls,
    calls: watch::Receiver<Calls>,
}

impl Attempt<'_> {
    /// Runs `sync` to its end, or until it is given up: `None`.
    pub(crate) async fn run<T>(mut self, sync: impl Future<Output = T>) -> Option<T> {
        self.waiting.is_at(Stage::Asked);
        let mut sync = pin!(sync);
        loop {
            // As above: the other one first, and nobody else polls the sync.
            match select(pin!(self.calls.changed()), &mut sync).await {
                Either::Right((done, _)) => return Some(done),
                Either::Left(_) => {}
            }
            if self.is_given_up() {
                return None;
            }
        }
    }

    /// Whether it is to end, as far as it is now.
    fn is_given_up(&mut self) -> bool {
        let calls = *self.calls.borrow_and_update();
        match self.waiting.stage() {
            Stage::Asked => calls != self.before,
            Stage::Answered => calls.with_a_part != self.before.with_a_part,
            Stage::TakenIn => false,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::future::pending;

    use bytes::Bytes;
    use matrix_sdk::ruma::exports::http::Response;
    use tokio::net::{TcpListener, TcpStream};
    use tokio::task::JoinSet;

    use super::*;

    const MOMENT: Duration = Duration::from_millis(100);

    pub(crate) type Connection = h2::server::Connection<TcpStream, Bytes>;

    /// How many bytes the server takes in before it has looked at any. This is
    /// what Go does, and so Caddy, which stands in front of our servers.
    const WINDOW: u32 = 1 << 20;

    /// A homeserver that speaks HTTP/2 without TLS, until this is dropped.
    pub(crate) struct Homeserver {
        pub(crate) url: String,
        _connections: JoinSet<()>,
    }

    impl Homeserver {
        /// Does `serve` with every connection, which it counts.
        pub(crate) async fn new<F>(serve: impl Fn(usize, Connection) -> F + Clone + Send + 'static) -> Self
        where
            F: Future<Output = ()> + Send + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let mut settings = h2::server::Builder::new();
            settings
                .initial_window_size(WINDOW)
                .initial_connection_window_size(WINDOW);
            let mut connections = JoinSet::new();
            connections.spawn(async move {
                let mut connections = JoinSet::new();
                for number in 0..=usize::MAX {
                    let (socket, _) = listener.accept().await.unwrap();
                    let connection = settings.handshake(socket).await.unwrap();
                    connections.spawn(serve(number, connection));
                }
            });
            Self {
                url,
                _connections: connections,
            }
        }
    }

    /// Answers every request until the client closes the connection.
    async fn answer_all(mut connection: Connection) {
        while let Some(Ok((_, mut respond))) = connection.accept().await {
            respond.send_response(Response::new(()), true).unwrap();
        }
    }

    fn client() -> reqwest::Client {
        let builder = builder(Arc::default(), MOMENT, MOMENT);
        builder.http2_prior_knowledge().build().unwrap()
    }

    /// To be used with such a server.
    pub(crate) fn files() -> Files {
        Files::with(|say_within| of_files(say_within).http2_prior_knowledge()).unwrap()
    }

    async fn ask(client: &reqwest::Client, server: &Homeserver) -> reqwest::Result<u16> {
        let answer = client.get(&server.url).send().await?;
        Ok(answer.status().as_u16())
    }

    /// reqwest names what is not as it is by default.
    #[test]
    fn nobody_gets_into_the_connection() {
        let own = format!("{:?}", builder(Arc::default(), ASK_AFTER, SAY_WITHIN));
        let of_files = format!("{:?}", of_files(SAY_WITHIN_AN_UPLOAD));
        assert!(!own.contains("redirect_policy"), "{own}");
        for settings in [own, of_files] {
            assert!(settings.contains("tls_version_min: Version(Tls1_2)"), "{settings}");
            for looser in ["danger", "tls_version_max", "proxies"] {
                assert!(!settings.contains(looser), "{settings}");
            }
        }
    }

    #[tokio::test]
    async fn a_dead_connection_is_closed_and_not_used_again() {
        let server = Homeserver::new(|number, mut connection| async move {
            if number > 0 {
                return answer_all(connection).await;
            }
            // One answer, and from then on not even a word that it is there.
            let (_, mut respond) = connection.accept().await.unwrap().unwrap();
            respond.send_response(Response::new(()), true).unwrap();
            let _ = connection.accept().await;
            pending().await
        })
        .await;
        let client = client();
        assert_eq!(ask(&client, &server).await.unwrap(), 200);
        assert!(ask(&client, &server).await.is_err());
        assert_eq!(ask(&client, &server).await.unwrap(), 200);
    }

    #[tokio::test]
    async fn what_the_server_has_not_touched_goes_once_more() {
        for (reason, untouched) in [(h2::Reason::REFUSED_STREAM, true), (h2::Reason::INTERNAL_ERROR, false)] {
            let server = Homeserver::new(move |_, mut connection| async move {
                let (_, mut respond) = connection.accept().await.unwrap().unwrap();
                respond.send_reset(reason);
                answer_all(connection).await;
            })
            .await;
            let client = client();
            assert_eq!(ask(&client, &server).await.is_ok(), untouched, "{reason}");
            assert_eq!(ask(&client, &server).await.unwrap(), 200);
        }
    }
}
