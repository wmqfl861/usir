// SPDX-License-Identifier: AGPL-3.0-only

//! The search for a way to the relay, with relays on the loopback interface
//! that answer Binding requests or do not. The sockets are real; the time is
//! on a `ManualClock` that only the tests move.

use std::future::Future;
use std::pin::pin;
use std::sync::Mutex as SyncMutex;
use std::sync::atomic::AtomicUsize;
use std::task::Poll;

use futures::future::join_all;
use tokio::net::{TcpListener, TcpSocket};
use tokio::task::JoinHandle;
use usir_testkit::clock::ManualClock;
use usir_testkit::platform::{ManualConnectivity, SeededRng};
use usir_types::Timestamp;
use usir_types::error_codes::{USIR_RELAY_QUOTA_EXCEEDED, USIR_RELAY_UNAVAILABLE};
use usir_types::server_api::ServerAddress;
use usir_types::transport::codes;

use super::super::peer::usable_servers;
use super::*;

const MOMENT: Duration = Duration::from_millis(1);
const HOUR: Duration = Duration::from_secs(3600);

/// Lets the other tasks and the sockets run until `done` holds.
async fn until(mut done: impl FnMut() -> bool) {
    for _ in 0..100_000 {
        if done() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the condition never held");
}

/// Lets them run for a while.
async fn a_while() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

/// Runs `future` to its end, moving the clock on whenever nothing else
/// happens.
async fn driving<T>(clock: &ManualClock, future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    loop {
        for _ in 0..200 {
            if let Poll::Ready(output) = futures::poll!(future.as_mut()) {
                return output;
            }
            tokio::task::yield_now().await;
        }
        clock.advance_to_next();
    }
}

/// One address of a relay.
struct Door {
    address: SocketAddr,
    udp: bool,
    asked: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Door {
    /// An address over UDP that leaves the first `deaf` requests unanswered.
    async fn udp(deaf: usize) -> Self {
        let answer = move |before, request: &[u8]| (before >= deaf).then(|| answer_to(request));
        Self::over_udp(Ipv4Addr::LOCALHOST.into(), answer).await.unwrap()
    }

    /// An address over UDP; `answer` gets how many requests came before, and
    /// the request.
    async fn over_udp(
        ip: IpAddr,
        answer: impl Fn(usize, &[u8]) -> Option<Vec<u8>> + Send + 'static,
    ) -> io::Result<Self> {
        let socket = UdpSocket::bind((ip, 0)).await?;
        let address = socket.local_addr()?;
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let task = tokio::spawn(async move {
            let mut request = [0; 1500];
            while let Ok((len, from)) = socket.recv_from(&mut request).await {
                if let Some(answer) = answer(count.fetch_add(1, Ordering::SeqCst), &request[..len]) {
                    let _ = socket.send_to(&answer, from).await;
                }
            }
        });
        Ok(Self {
            address,
            udp: true,
            asked,
            task,
        })
    }

    /// An address over TCP that takes connections, and answers if `answers`.
    async fn tcp(answers: bool) -> Self {
        Self::over_tcp(move |request| if answers { answer_to(request) } else { Vec::new() }).await
    }

    async fn over_tcp(answer: impl Fn(&[u8]) -> Vec<u8> + Send + 'static) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let task = tokio::spawn(async move {
            let mut open = Vec::new();
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; HEADER_LEN];
                if stream.read_exact(&mut request).await.is_ok() {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.write_all(&answer(&request)).await;
                }
                open.push(stream);
            }
        });
        Self {
            address,
            udp: false,
            asked,
            task,
        }
    }

    fn url(&self) -> String {
        let transport = if self.udp { "udp" } else { "tcp" };
        format!("turn:{}?transport={transport}", self.address)
    }

    fn stun(&self) -> String {
        format!("stun:{}", self.address)
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What a relay answers to a Binding request: where it came from.
fn answer_to(request: &[u8]) -> Vec<u8> {
    let mut answer = vec![0x01, 0x01, 0x00, 0x0c];
    answer.extend_from_slice(&request[4..HEADER_LEN]);
    answer.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0xba, 0xa4, 0x43]);
    answer
}

/// An address over UDP that refuses, as long as the socket lives: it is there
/// for somebody else only.
async fn refusing_udp() -> (String, UdpSocket) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    socket.connect((Ipv4Addr::LOCALHOST, 9)).await.unwrap();
    (format!("turn:{}?transport=udp", socket.local_addr().unwrap()), socket)
}

/// An address over TCP that refuses, as long as the socket lives: nobody
/// listens on it.
fn refusing_tcp() -> (String, TcpSocket) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
    (format!("turn:{}?transport=tcp", socket.local_addr().unwrap()), socket)
}

/// The account's server.
struct Server {
    address: ServerAddress,
    uris: SyncMutex<Vec<String>>,
    refuses: SyncMutex<Option<UsirError>>,
    silent: AtomicBool,
    asked: AtomicUsize,
}

impl Server {
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn refuse(&self, error: Option<UsirError>) {
        *self.refuses.lock().unwrap() = error;
    }
}

#[async_trait]
impl ServerApi for Server {
    fn address(&self) -> &ServerAddress {
        &self.address
    }

    fn server_time(&self) -> Option<Timestamp> {
        None
    }

    async fn relay_credentials(&self) -> Result<RelayCredentials> {
        let number = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        if self.silent.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if let Some(error) = self.refuses.lock().unwrap().clone() {
            return Err(error);
        }
        Ok(RelayCredentials {
            uris: self.uris.lock().unwrap().clone(),
            username: format!("name {number}"),
            password: format!("password {number}"),
            valid_for: HOUR,
            max_file_bytes: 1,
        })
    }
}

/// The clock of a phone whose user keeps setting it back.
struct SetBack(ManualClock);

#[async_trait]
impl Clock for SetBack {
    fn now(&self) -> Timestamp {
        Timestamp::UNIX_EPOCH
    }

    fn uptime(&self) -> Duration {
        self.0.uptime()
    }

    async fn sleep(&self, duration: Duration) {
        self.0.sleep(duration).await;
    }
}

struct Phone {
    server: Arc<Server>,
    network: ManualConnectivity,
    /// The time that passes.
    clock: ManualClock,
    relay: Arc<OwnRelay>,
}

impl Phone {
    /// A phone whose server names these addresses.
    fn new(uris: impl IntoIterator<Item = String>) -> Self {
        let server = Arc::new(Server {
            address: ServerAddress {
                name: "hs1.usir.test".to_owned(),
                url: "https://hs1.usir.test".to_owned(),
            },
            uris: SyncMutex::new(uris.into_iter().collect()),
            refuses: SyncMutex::default(),
            silent: AtomicBool::new(false),
            asked: AtomicUsize::new(0),
        });
        let (network, clock) = (ManualConnectivity::default(), ManualClock::default());
        let relay = OwnRelay::new(
            server.clone(),
            &network,
            Arc::new(SetBack(clock.clone())),
            Arc::new(SeededRng::new(1)),
        );
        Self {
            server,
            network,
            clock,
            relay: Arc::new(relay),
        }
    }

    /// Asks for the servers in the background.
    fn asking(&self) -> JoinHandle<Result<Vec<IceServer>>> {
        let relay = self.relay.clone();
        tokio::spawn(async move { relay.ice_servers().await })
    }

    /// The servers for an attempt, found while the clock stands still.
    async fn servers(&self) -> Result<Vec<IceServer>> {
        let asking = self.asking();
        until(|| asking.is_finished()).await;
        asking.await.unwrap()
    }
}

/// Each address, and the name that goes with it.
fn urls(servers: &[IceServer]) -> Vec<(&str, &str)> {
    let mut urls = Vec::new();
    for server in servers {
        urls.extend(server.urls.iter().map(|url| (url.as_str(), server.username.as_str())));
    }
    urls
}

#[tokio::test]
async fn where_udp_works_the_relay_gets_one_packet() {
    let (udp, tcp) = (Door::udp(0).await, Door::tcp(true).await);
    let phone = Phone::new([udp.url(), tcp.url()]);
    let servers = phone.servers().await.unwrap();
    assert_eq!(urls(&servers), [(&*udp.url(), "name 1"), (&*udp.stun(), "")]);
    assert_eq!(servers[0].credential, "password 1");
    assert_eq!((udp.asked(), tcp.asked()), (1, 0));
    assert_eq!(usable_servers(servers.clone()), servers);
}

#[tokio::test]
async fn where_udp_does_not_work_the_next_ones_are_asked() {
    let (udp, blocked, web) = (
        Door::udp(usize::MAX).await,
        Door::tcp(false).await,
        Door::tcp(true).await,
    );
    let phone = Phone::new([udp.url(), blocked.url(), web.url()]);
    let asking = phone.asking();
    // What sleeps: the patience, the head start, and when to send again.
    until(|| udp.asked() == 1 && phone.clock.pending_sleeps() == 3).await;
    phone.clock.advance(HEAD_START - MOMENT);
    a_while().await;
    assert_eq!((blocked.asked(), web.asked()), (0, 0));
    phone.clock.advance(MOMENT);
    until(|| blocked.asked() == 1 && phone.clock.pending_sleeps() == 3).await;
    a_while().await;
    assert_eq!(web.asked(), 0);
    phone.clock.advance(HEAD_START);
    let servers = asking.await.unwrap().unwrap();
    // Nothing to find the public address with: that takes UDP.
    assert_eq!(urls(&servers), [(&*web.url(), "name 1")]);
    assert_eq!(usable_servers(servers.clone()), servers);

    // The next time in the same network nobody waits for UDP.
    phone.clock.advance(FOUND_COUNTS);
    let servers = phone.servers().await.unwrap();
    assert_eq!(urls(&servers), [(&*web.url(), "name 1")]);
    assert_eq!(web.asked(), 2);

    // In another network it gets its head start again.
    phone.network.set(NetworkState::Cellular);
    let asked = udp.asked();
    let asking = phone.asking();
    until(|| udp.asked() > asked && phone.clock.pending_sleeps() == 3).await;
    a_while().await;
    assert_eq!(web.asked(), 2);
    asking.abort();
}

#[tokio::test]
async fn an_address_that_refuses_makes_room_for_the_next_at_once() {
    let ((udp, _udp), (tcp, _tcp)) = (refusing_udp().await, refusing_tcp());
    let web = Door::tcp(true).await;
    let phone = Phone::new([udp, tcp, web.url()]);
    assert_eq!(urls(&phone.servers().await.unwrap()), [(&*web.url(), "name 1")]);
}

#[tokio::test]
async fn a_packet_that_was_lost_goes_out_again() {
    let (udp, tcp) = (Door::udp(1).await, Door::tcp(false).await);
    let phone = Phone::new([udp.url(), tcp.url()]);
    let asking = phone.asking();
    until(|| udp.asked() == 1 && phone.clock.pending_sleeps() == 3).await;
    phone.clock.advance(SEND_AGAIN);
    let servers = asking.await.unwrap().unwrap();
    assert_eq!(urls(&servers), [(&*udp.url(), "name 1"), (&*udp.stun(), "")]);
    assert_eq!(udp.asked(), 2);
}

#[tokio::test]
async fn only_an_answer_to_the_request_counts() {
    // Something else than STUN, a request, an answer to something else, an
    // answer cut short; then an error, which comes from the relay as well.
    let udp = Door::over_udp(Ipv4Addr::LOCALHOST.into(), |before, request| {
        let mut answer = answer_to(request);
        match before {
            0 => answer = b"HTTP/1.1 400 Bad Request".to_vec(),
            1 => answer[..2].copy_from_slice(&[0x00, 0x01]),
            2 => answer[19] ^= 1,
            3 => answer.truncate(19),
            _ => answer[1] = 0x11,
        }
        Some(answer)
    })
    .await
    .unwrap();
    let phone = Phone::new([udp.url()]);
    let asking = phone.asking();
    let mut wait = SEND_AGAIN;
    for asked in 1..=4 {
        until(|| udp.asked() == asked && phone.clock.pending_sleeps() == 2).await;
        a_while().await;
        assert!(!asking.is_finished(), "after answer {asked}");
        phone.clock.advance(wait);
        wait *= 2;
    }
    // The next one would come too late.
    assert_eq!(asking.await.unwrap().unwrap_err().code, codes::CONNECT_FAILED);
    let servers = phone.servers().await.unwrap();
    assert_eq!(urls(&servers), [(&*udp.url(), "name 1"), (&*udp.stun(), "")]);

    // Over TCP there may be a web server, at the port of one.
    let web = Door::over_tcp(|_| b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec()).await;
    let phone = Phone::new([web.url()]);
    assert_eq!(phone.servers().await.unwrap_err().code, codes::CONNECT_FAILED);
    assert_eq!(web.asked(), 1);
}

#[tokio::test]
async fn a_relay_that_does_not_answer_is_no_relay() {
    let (udp, tcp) = (Door::udp(usize::MAX).await, Door::tcp(false).await);
    let phone = Phone::new([udp.url(), tcp.url()]);
    let start = phone.clock.now();
    let nothing = driving(&phone.clock, phone.relay.ice_servers()).await;
    assert_eq!(nothing.unwrap_err().code, codes::CONNECT_FAILED);
    assert_eq!(phone.clock.now().saturating_duration_since(start), PATIENCE);
    assert_eq!(udp.asked(), 4, "at once, and after 250, 750 and 1750 ms");

    // All of them refuse, webrtc-rs can use none, the server names none.
    let ((udp, _udp), (tcp, _tcp)) = (refusing_udp().await, refusing_tcp());
    let unusable = ["turns:127.0.0.1:5349?transport=tcp", "stun:127.0.0.1"].map(str::to_owned);
    for uris in [vec![udp, tcp], unusable.to_vec(), Vec::new()] {
        let phone = Phone::new(uris);
        assert_eq!(phone.servers().await.unwrap_err().code, codes::CONNECT_FAILED);
    }
}

#[tokio::test]
async fn a_server_can_name_only_so_many_addresses() {
    let (refusing, _held): (Vec<_>, Vec<_>) = (0..MAX_ADDRESSES).map(|_| refusing_tcp()).unzip();
    let web = Door::tcp(true).await;
    let named = |refusing: &[String]| refusing.iter().cloned().chain([web.url()]).collect::<Vec<_>>();
    let phone = Phone::new(named(&refusing[1..]));
    assert_eq!(urls(&phone.servers().await.unwrap()), [(&*web.url(), "name 1")]);
    let phone = Phone::new(named(&refusing));
    assert_eq!(phone.servers().await.unwrap_err().code, codes::CONNECT_FAILED);
    assert_eq!(web.asked(), 1);

    // Names with two addresses each make no more of them.
    let ips = ["192.0.2.1", "2001:db8::1"].map(|ip| ip.parse::<IpAddr>().unwrap());
    let names = (0..MAX_ADDRESSES).map(|n| format!("turn:relay{n}.example"));
    let names: Vec<_> = names.map(|uri| Named::of(&uri).unwrap()).collect();
    let known = names.iter().map(|name| (name.host.as_str(), ips.to_vec())).collect();
    let asked = to_ask(&names, &known);
    assert_eq!(asked.len(), MAX_ADDRESSES);
    assert!(asked[..2].iter().map(|address| address.ip.ip()).eq(ips));
}

#[tokio::test]
async fn chats_that_reach_out_together_share_one_look() {
    let udp = Door::udp(0).await;
    let phone = Phone::new([udp.url()]);
    let all = join_all((0..8).map(|_| phone.relay.ice_servers())).await;
    assert!(all.iter().all(|servers| servers == &all[0] && servers.is_ok()));
    assert_eq!((phone.server.asked(), udp.asked()), (1, 1));

    // What was found counts for a minute, unless the network changes.
    phone.clock.advance(FOUND_COUNTS - MOMENT);
    phone.servers().await.unwrap();
    assert_eq!(udp.asked(), 1);
    phone.clock.advance(MOMENT);
    phone.servers().await.unwrap();
    assert_eq!(udp.asked(), 2);
    phone.network.set(NetworkState::Cellular);
    phone.servers().await.unwrap();
    assert_eq!((phone.server.asked(), udp.asked()), (1, 3));

    // When the server says nothing, nobody waits longer than the first.
    let phone = Phone::new([udp.url()]);
    phone.server.silent.store(true, Ordering::SeqCst);
    let start = phone.clock.now();
    let all = join_all((0..8).map(|_| phone.relay.ice_servers()));
    let all = driving(&phone.clock, all).await;
    assert!(all.iter().all(|servers| servers == &all[0] && servers.is_err()));
    assert_eq!(phone.server.asked(), 1);
    assert_eq!(phone.clock.now().saturating_duration_since(start), PATIENCE);
}

#[tokio::test]
async fn new_credentials_come_before_the_old_ones_run_out() {
    let udp = Door::udp(0).await;
    let phone = Phone::new([udp.url()]);
    let name = |servers: Result<Vec<IceServer>>| servers.unwrap()[0].username.clone();
    assert_eq!(name(phone.servers().await), "name 1");
    phone.clock.advance(HOUR - ATTEMPT_LIFETIME - MOMENT);
    assert_eq!(name(phone.servers().await), "name 1");
    phone.clock.advance(MOMENT);
    assert_eq!(name(phone.servers().await), "name 2");

    // The addresses may have changed with them.
    let other = Door::udp(0).await;
    *phone.server.uris.lock().unwrap() = vec![other.url()];
    phone.clock.advance(HOUR - ATTEMPT_LIFETIME - MOMENT);
    assert_eq!(name(phone.servers().await), "name 2");
    phone.clock.advance(MOMENT);
    let servers = phone.servers().await.unwrap();
    assert_eq!(urls(&servers), [(&*other.url(), "name 3"), (&*other.stun(), "")]);
}

#[tokio::test]
async fn who_used_up_the_relay_for_today_still_learns_the_own_address() {
    let udp = Door::udp(0).await;
    let phone = Phone::new([udp.url()]);
    phone.servers().await.unwrap();
    let used_up = |wait: Duration| {
        let wait = u64::try_from(wait.as_millis()).unwrap();
        UsirError::new(ErrorKind::RateLimited, USIR_RELAY_QUOTA_EXCEEDED, "").with_retry_after_ms(wait)
    };
    phone.server.refuse(Some(used_up(7 * HOUR)));
    phone.clock.advance(HOUR);
    assert_eq!(urls(&phone.servers().await.unwrap()), [(&*udp.stun(), "")]);
    phone.clock.advance(7 * HOUR - MOMENT);
    assert_eq!(urls(&phone.servers().await.unwrap()), [(&*udp.stun(), "")]);
    assert_eq!(phone.server.asked(), 2, "not before the server said");
    phone.server.refuse(None);
    phone.clock.advance(MOMENT);
    let servers = phone.servers().await.unwrap();
    assert_eq!(urls(&servers), [(&*udp.url(), "name 3"), (&*udp.stun(), "")]);

    // A phone that never learned the addresses has nobody to ask.
    let phone = Phone::new([udp.url()]);
    phone.server.refuse(Some(used_up(HOUR)));
    let refused = phone.servers().await.unwrap_err();
    assert_eq!(refused.code, USIR_RELAY_QUOTA_EXCEEDED);
}

#[tokio::test]
async fn a_server_without_a_relay_is_left_alone_for_a_while() {
    let udp = Door::udp(0).await;
    let phone = Phone::new([udp.url()]);
    phone.servers().await.unwrap();
    let gone = UsirError::new(ErrorKind::NotFound, USIR_RELAY_UNAVAILABLE, "");
    phone.server.refuse(Some(gone.clone()));
    phone.clock.advance(HOUR);
    assert_eq!(phone.servers().await.unwrap_err(), gone);
    phone.clock.advance(NO_RELAY_COUNTS - MOMENT);
    assert_eq!(phone.servers().await.unwrap_err(), gone);
    assert_eq!((phone.server.asked(), udp.asked()), (2, 1));

    // The operator set one up.
    phone.server.refuse(None);
    phone.clock.advance(MOMENT);
    assert_eq!(phone.servers().await.unwrap().len(), 2);

    // Other errors are no reason to wait.
    let phone = Phone::new([udp.url()]);
    let unwell = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "");
    phone.server.refuse(Some(unwell.clone()));
    assert_eq!(phone.servers().await.unwrap_err(), unwell);
    phone.server.refuse(None);
    assert_eq!(phone.servers().await.unwrap().len(), 2);
}

#[tokio::test]
async fn what_did_not_work_is_looked_at_again() {
    let udp = Door::udp(0).await;
    let phone = Phone::new([udp.url()]);
    phone.servers().await.unwrap();
    // Credentials as new as these are not the reason.
    phone.clock.advance(DOUBT_AFTER - MOMENT);
    phone.relay.did_not_work();
    phone.servers().await.unwrap();
    assert_eq!((phone.server.asked(), udp.asked()), (1, 2));
    phone.servers().await.unwrap();
    assert_eq!((phone.server.asked(), udp.asked()), (1, 2), "once is enough");
    phone.clock.advance(MOMENT);
    phone.relay.did_not_work();
    let servers = phone.servers().await.unwrap();
    assert_eq!(servers[0].username, "name 2");
    assert_eq!((phone.server.asked(), udp.asked()), (2, 3));
}

#[tokio::test]
async fn a_look_that_was_given_up_is_in_nobodys_way() {
    let udp = Door::udp(0).await;
    let phone = Phone::new([udp.url()]);
    phone.server.silent.store(true, Ordering::SeqCst);
    let asking = phone.asking();
    until(|| phone.server.asked() == 1).await;
    asking.abort();
    phone.server.silent.store(false, Ordering::SeqCst);
    assert_eq!(phone.servers().await.unwrap().len(), 2);
}

#[tokio::test]
async fn names_and_addresses_of_ipv6_work_too() {
    let v4 = Door::udp(0).await;
    let phone = Phone::new([format!("turn:localhost:{}", v4.address.port())]);
    let servers = phone.servers().await.unwrap();
    assert_eq!(urls(&servers), [(&*v4.url(), "name 1"), (&*v4.stun(), "")]);

    let answer = |_, request: &[u8]| Some(answer_to(request));
    // Not every machine that runs the tests has IPv6.
    if let Ok(v6) = Door::over_udp(Ipv6Addr::LOCALHOST.into(), answer).await {
        let phone = Phone::new([v6.url()]);
        let servers = phone.servers().await.unwrap();
        assert_eq!(urls(&servers), [(&*v6.url(), "name 1"), (&*v6.stun(), "")]);
        assert_eq!(usable_servers(servers.clone()), servers);
    }

    let ips = ["2001:db8::1", "192.0.2.1", "2001:db8::2", "192.0.2.2"].map(|ip| ip.parse::<IpAddr>().unwrap());
    assert!(one_of_each(&ips).eq([ips[1], ips[0]]));
    assert!(one_of_each(&ips[2..3]).eq([ips[2]]));

    let named = |host: &str, port, udp| {
        let host = host.to_owned();
        Some(Named { host, port, udp })
    };
    for (uri, expected) in [
        ("turn:a.example", named("a.example", 3478, true)),
        ("turn:a.example:443?transport=tcp", named("a.example", 443, false)),
        (
            "turn:[2001:db8::1]:3478?transport=udp",
            named("2001:db8::1", 3478, true),
        ),
        ("turns:a.example:5349?transport=tcp", None),
        ("stun:a.example", None),
        ("turn:a.example?transport=sctp", None),
        ("a.example:3478", None),
        ("", None),
    ] {
        assert_eq!(Named::of(uri), expected, "{uri}");
    }
}
