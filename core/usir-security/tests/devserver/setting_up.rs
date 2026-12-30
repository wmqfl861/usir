// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone does on its own after the login ([`DeviceIdentity::set_up`]),
//! over a connection that breaks. The rules are tested on stand-ins
//! (`src/provider/tests/setting_up.rs`), where each step is one request. Here
//! a step is many, and what the real client and the real server have between
//! two of them only they know.

use std::collections::BTreeSet;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::thread;

use super::chat::Chat;
use super::from_server::Left;
use super::*;

/// The least that the first phone of a new key identity writes.
const WRITES: [&str; 10] = [
    "POST /_matrix/client/v3/keys/device_signing/upload",
    "POST /_matrix/client/v3/keys/signatures/upload",
    "PUT /_matrix/client/v3/user/*/account_data/m.secret_storage.key.*",
    "PUT /_matrix/client/v3/user/*/account_data/m.cross_signing.master",
    "PUT /_matrix/client/v3/user/*/account_data/m.secret_storage.default_key",
    "POST /_matrix/client/v3/room_keys/version",
    "PUT /_matrix/client/v3/user/*/account_data/m.megolm_backup.v1",
    "PUT /_matrix/client/v3/user/*/account_data/org.usir.record_key",
    "PUT /_matrix/client/v3/user/*/account_data/org.usir.recovery",
    "PUT /_matrix/client/v3/profile/*/org.usir.identity",
];

/// And what the next one does, which has only the mnemonic.
const TAKES: [&str; 5] = [
    "GET /_matrix/client/v3/user/*/account_data/m.cross_signing.master",
    "POST /_matrix/client/v3/keys/signatures/upload",
    "GET /_matrix/client/v3/user/*/account_data/org.usir.record_key",
    "GET /_matrix/client/v3/user/*/account_data/org.usir.recovery",
    "GET /_matrix/client/v3/room_keys/keys/*",
];

#[test]
fn requests_that_do_not_get_through_leave_nothing_out() {
    usir_testkit::block_on(over_a_road_that_breaks(false));
}

#[test]
fn answers_that_do_not_come_back_leave_nothing_out() {
    usir_testkit::block_on(over_a_road_that_breaks(true));
}

/// A key identity registers and comes back on another phone with its mnemonic
/// alone, and on both the connection breaks once at every kind of request.
/// `heard` says whether the server still gets that request.
async fn over_a_road_that_breaks(heard: bool) {
    let world = World::new();
    let server = world.server_name(&world.first).await;
    let road = Road::to(&world.first, heard);
    let old = world.phone_by(&road.url, &world.first).await;
    let created = old.identity.create_key_identity(&server, MnemonicLanguage::English);
    let created = created.await.expect("create a key identity");
    old.log_in(&world.key_login(&old, true).await).await;
    old.sync().await;
    let old = road.is_set_up(old, &WRITES).await;
    let mut chat = Chat::begin(&world, &old).await;
    let left = Left::by(old, &chat).await;

    let road = Road::to(&world.first, heard);
    let new = world.phone_by(&road.url, &world.first).await;
    let restored = new.identity.restore_key_identity(created.mnemonic.expose(), &server);
    assert_eq!(restored.await.expect("restore from the mnemonic").user_id, left.user);
    new.log_in(&world.key_login(&new, false).await).await;
    new.post(&format!("{AUTH}/takeover/complete"), &json!({ "v": 1 })).await;
    let first_sync = left.first_sync(&new, &chat).await;
    let new = road.is_set_up(new, &TAKES).await;
    left.is_back(&new, first_sync, &mut chat).await;
}

/// A way to the development server that breaks where a test wants it to.
pub(super) struct Road {
    pub(super) url: String,
    state: Arc<State>,
}

struct State {
    server: String,
    /// Whether the server still hears what the road breaks at.
    heard: bool,
    traffic: Mutex<Traffic>,
}

#[derive(Default)]
struct Traffic {
    /// It breaks at every request of a kind that is not in `known`.
    breaks: bool,
    /// It breaks at every request of this kind.
    breaks_at: Option<String>,
    known: BTreeSet<String>,
    /// What it broke at last.
    broke_at: Option<String>,
    /// All that it ever broke at. When it breaks twice at a time, only one of
    /// them gets to `known`, and an answer that is lost need not be asked for
    /// again.
    broken: BTreeSet<String>,
}

impl Road {
    /// `heard` says whether the server still gets the requests at which it
    /// breaks.
    pub(super) fn to(server: &DevServer, heard: bool) -> Self {
        let server = server.homeserver_url().strip_prefix("http://").expect("plain HTTP");
        let state = Arc::new(State {
            server: server.trim_end_matches('/').to_owned(),
            heard,
            traffic: Mutex::default(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            for phone in listener.incoming().map_while(io::Result::ok) {
                let state = Arc::clone(&shared);
                thread::spawn(move || state.pass_on(phone));
            }
        });
        Self { url, state }
    }

    /// `phone` sets itself up over the road ([`Self::is_done`]).
    async fn is_set_up(&self, phone: Phone, least: &[&str]) -> Phone {
        let set_up = async |phone: &Phone| phone.identity.set_up().await;
        self.is_done(phone, set_up, least).await
    }

    /// `phone` does `this`, again and again, until the road has broken once at
    /// every kind of request that it waits for, `least` among them. Every other
    /// time the app was closed in between. Gives the phone.
    pub(super) async fn is_done(
        &self,
        mut phone: Phone,
        this: impl AsyncFn(&Phone) -> Result<SetUp>,
        least: &[&str],
    ) -> Phone {
        for turn in 1.. {
            self.tell(true);
            let done = this(&phone).await;
            let broke_at = self.tell(false);
            match done {
                Ok(done) => {
                    // What broke this time nobody waits for: the client asks
                    // for it in the background, and other devices find the
                    // record key by themselves.
                    assert_eq!(done, SetUp::Ready, "{broke_at:?}");
                    break;
                }
                Err(error) => {
                    let broke_at = broke_at.unwrap_or_else(|| panic!("nothing broke: {error:?}"));
                    assert!(error.is_retryable(), "{broke_at}: {error:?}");
                    self.state.traffic.lock().expect("the traffic").known.insert(broke_at);
                }
            }
            if turn % 2 == 0 {
                phone = phone.restarted().await;
                phone.sync().await;
            }
        }
        assert_eq!(this(&phone).await.expect("nothing breaks"), SetUp::Ready);
        let broken = &self.state.traffic.lock().expect("the traffic").broken;
        assert!(least.iter().all(|kind| broken.contains(*kind)), "{broken:#?}");
        phone
    }

    /// The road breaks at every request of this `kind`, until it is mended.
    pub(super) fn breaks_at(&self, kind: &str) {
        self.state.traffic.lock().expect("the traffic").breaks_at = Some(kind.to_owned());
    }

    /// It breaks no more. It has done so before.
    pub(super) fn mend(&self) {
        let mut traffic = self.state.traffic.lock().expect("the traffic");
        let kind = traffic.breaks_at.take();
        assert!(
            kind.is_some() && traffic.broke_at.take() == kind,
            "it did not break at {kind:?}"
        );
    }

    /// Whether the road breaks from now on. Gives what it broke at last.
    fn tell(&self, breaks: bool) -> Option<String> {
        let mut traffic = self.state.traffic.lock().expect("the traffic");
        traffic.breaks = breaks;
        traffic.broke_at.take()
    }
}

impl State {
    /// Answers the one request of the connection of `phone`, unless the road
    /// breaks there.
    fn pass_on(&self, mut phone: TcpStream) -> io::Result<()> {
        let mut request = BufReader::new(phone.try_clone()?);
        let mut head = String::new();
        request.read_line(&mut head)?;
        let breaks = self.breaks_at(&head);
        head.push_str("Connection: close\r\n");
        let mut length = 0;
        loop {
            let mut header = String::new();
            if request.read_line(&mut header)? == 0 {
                return Ok(());
            }
            let lower = header.to_ascii_lowercase();
            if let Some(value) = lower.strip_prefix("content-length:") {
                length = value.trim().parse().expect("a length");
            }
            if !lower.starts_with("connection:") {
                head.push_str(&header);
            }
            if header == "\r\n" {
                break;
            }
        }
        let mut body = vec![0; length];
        request.read_exact(&mut body)?;
        if breaks && !self.heard {
            return Ok(());
        }
        let mut server = TcpStream::connect(&self.server)?;
        server.write_all(head.as_bytes())?;
        server.write_all(&body)?;
        if breaks {
            io::copy(&mut server, &mut io::sink())?;
        } else {
            io::copy(&mut server, &mut phone)?;
        }
        Ok(())
    }

    /// Whether the road breaks at the request with the first line `line`.
    fn breaks_at(&self, line: &str) -> bool {
        let mut traffic = self.traffic.lock().expect("the traffic");
        let kind = kind(line);
        let breaks = traffic.breaks && !traffic.known.contains(&kind) || traffic.breaks_at.as_ref() == Some(&kind);
        if breaks {
            traffic.broken.insert(kind.clone());
            traffic.broke_at = Some(kind);
        }
        breaks
    }
}

/// The method and the path of a request, without what is another one each
/// time.
fn kind(line: &str) -> String {
    let mut words = line.split(' ');
    let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let path = path.split('?').next().unwrap_or_default();
    let segments = path.split('/').map(|segment| {
        let is_new = |c: char| c.is_ascii_digit() || matches!(c, '@' | '!' | '%');
        match segment.strip_prefix("m.secret_storage.key.") {
            Some(_) => "m.secret_storage.key.*",
            None if segment.starts_with(is_new) => "*",
            None => segment,
        }
    });
    format!("{method} {}", segments.collect::<Vec<_>>().join("/"))
}
