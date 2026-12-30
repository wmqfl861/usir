// SPDX-License-Identifier: AGPL-3.0-only

//! The sync loop with the real parts: what a phone hears without asking, and
//! a way to the server that breaks. What it does when is tested with fakes
//! (`src/online/tests.rs`).

use std::net::SocketAddr;

use futures::{FutureExt, StreamExt};
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use usir_core::account::{Account, Login, Phase, Reason};
use usir_core::online::Connection;
use usir_core::{Host, Online};
use usir_testkit::block_on;
use usir_testkit::server_api::conformance::{log_in_with_key, sign_up_with_key};
use usir_types::clock::timeout;
use usir_types::matrix::{PLAIN_TO_DEVICE_TYPES, SyncItem};
use usir_types::{LifecycleState, NetworkState};

use super::account::{Phone, stands};
use super::apps::STEP;
use super::*;

/// An app that is open.
pub(super) struct App {
    pub(super) account: Account,
    pub(super) host: Host,
    pub(super) online: Online,
}

impl App {
    pub(super) async fn open(phone: &Phone) -> Self {
        let account = phone.open().await;
        let host = Host::new(LifecycleState::Foreground, NetworkState::Wifi);
        let online = Online::start(&account, &host, Arc::new(SystemClock), Arc::new(OsRng));
        Self { account, host, online }
    }

    /// The user closes the app. When this returns nothing in it works any
    /// more, and nobody gets an answer from it.
    pub(super) async fn close(self) {
        let mut connection = self.online.connection();
        drop(self);
        let ends = async { while connection.changed().await.is_ok() {} };
        let waited = timeout(&SystemClock, STEP, ends).await;
        assert!(waited.is_ok(), "the closed app goes on");
    }

    pub(super) async fn shows(&self, connection: Connection) {
        let what = format!("it does not show {connection:?}");
        becomes(&what, self.online.connection(), |now| *now == connection).await;
    }
}

/// Waits longer than one sync takes that has nothing to tell.
pub(super) async fn becomes<T>(what: &str, mut states: watch::Receiver<T>, so: impl Fn(&T) -> bool) {
    let waited = timeout(
        &SystemClock,
        Duration::from_secs(45),
        states.wait_for(|state| so(state)),
    )
    .await;
    assert!(matches!(waited, Ok(Ok(_))), "{what}");
}

/// Another account, which has something for a device now and then.
struct Sender {
    access_token: String,
    sent: std::cell::Cell<u32>,
}

impl Sender {
    async fn new(server: &SynapseHarness) -> Self {
        let login = server.dev.login().await.unwrap();
        let device = server.new_device(&server.address.url).await;
        let session = device.matrix.login_with_token(&login.login_token, &login.device_id);
        Self {
            access_token: session.await.unwrap().access_token,
            sent: std::cell::Cell::new(0),
        }
    }

    async fn send(&self, server: &SynapseHarness, to: &Login) {
        let (kind, number) = (PLAIN_TO_DEVICE_TYPES[0], self.sent.get());
        self.sent.set(number + 1);
        let path = format!("/_matrix/client/v3/sendToDevice/{kind}/{number}");
        let user = to.device.matrix.session().unwrap().user_id;
        let body = json!({ "messages": { user.as_str(): { to.device_id.as_str(): { "v": 1 } } } });
        let sent = server.dev.put_json(&path, &self.access_token, &body).await;
        sent.unwrap();
    }
}

/// The way to the server, which can be cut.
struct Way {
    address: SocketAddr,
    open: watch::Sender<bool>,
}

impl Way {
    async fn to(url: &str) -> Self {
        let server = url.strip_prefix("http://").expect("no TLS here").to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let way = Self {
            address: listener.local_addr().unwrap(),
            open: watch::Sender::new(true),
        };
        let open = way.open.clone();
        tokio::spawn(async move {
            while let Ok((mut phone, _)) = listener.accept().await {
                let (mut open, server) = (open.subscribe(), server.clone());
                tokio::spawn(async move {
                    let forward = async {
                        let mut server = TcpStream::connect(server).await?;
                        copy_bidirectional(&mut phone, &mut server).await
                    };
                    tokio::select! {
                        _ = open.wait_for(|open| !open) => {}
                        _ = forward => {}
                    }
                });
            }
        });
        way
    }
}

#[test]
fn a_phone_hears_what_happens() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let key = server.new_key();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let old = App::open(&old_phone).await;
        old.shows(Connection::Idle).await;
        old_phone
            .enter(&old.account, &sign_up_with_key(&*server, &*key).await)
            .await;
        old.shows(Connection::Connected).await;

        let login = old.account.state().login.unwrap();
        let mut news = login.device.matrix.subscribe().filter(|item| {
            let is_news = matches!(item, SyncItem::ToDevice(_));
            async move { is_news }.boxed()
        });
        let sender = Sender::new(&server).await;
        for _ in 0..2 {
            sender.send(&server, &login).await;
            let heard = timeout(&SystemClock, Duration::from_secs(10), news.next()).await;
            heard.expect("the news come without a question");
        }

        // In the background it hears nothing, and everything afterwards.
        old.host.set_lifecycle(LifecycleState::Background);
        old.shows(Connection::Connecting).await;
        sender.send(&server, &login).await;
        SystemClock.sleep(Duration::from_secs(1)).await;
        assert!(news.next().now_or_never().is_none());
        old.host.set_lifecycle(LifecycleState::Foreground);
        let heard = timeout(&SystemClock, Duration::from_secs(10), news.next()).await;
        heard.expect("what came meanwhile");
        old.shows(Connection::Connected).await;

        // Another phone takes the account over.
        let new = App::open(&new_phone).await;
        new_phone
            .enter(&new.account, &log_in_with_key(&*server, &*key).await)
            .await;
        new.shows(Connection::Connected).await;
        let device = new.account.state().login.unwrap().device_id;
        becomes("the old phone does not notice", old.account.states(), |state| {
            state.new_phone.as_ref().is_some_and(|phone| phone.device_id == device)
        })
        .await;
        new.account.complete_takeover().await.unwrap();
        becomes("the old phone goes on", old.account.states(), |state| {
            stands(state) == (Phase::ReadOnly, Some(Reason::DeviceGone))
        })
        .await;
        old.shows(Connection::Idle).await;
        new.shows(Connection::Connected).await;
    });
}

#[test]
fn a_way_that_breaks_is_found_again() {
    block_on(async {
        let mut server = SynapseHarness::new().await;
        let way = Way::to(&server.address.url).await;
        server.address.url = format!("http://{}", way.address);
        let server = Arc::new(server);
        let phone = Phone::new(&server);
        let app = App::open(&phone).await;
        let granted = sign_up_with_key(&*server, &*server.new_key()).await;
        phone.enter(&app.account, &granted).await;
        for _ in 0..2 {
            app.shows(Connection::Connected).await;
            way.open.send_replace(false);
            app.shows(Connection::ServerUnreachable).await;
            way.open.send_replace(true);
        }
        app.shows(Connection::Connected).await;
        assert_eq!(stands(&app.account.state()), (Phase::SignedIn, None));
    });
}
