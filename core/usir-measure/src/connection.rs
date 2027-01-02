// SPDX-License-Identifier: AGPL-3.0-only

//! The way from the phone's network to a server, step by step: the steps of
//! `tests/e2e/wp1/mainland_probe.py` that need no account, under the same
//! names, so that the results of phones and computers add up
//! (docs/verification/03, #133).

use std::borrow::Cow;
use std::error::Error;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Limited};
use hyper::Request;
use hyper::client::conn::http1::{self, SendRequest};
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::ServerName;
use rustls_platform_verifier::BuilderVerifierExt;
use serde_json::Value;
use tokio::net::{TcpStream, lookup_host};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use url::{Host, Url};
use usir_types::clock::timeout;
use usir_types::{Clock, Rng, UsirError};

use crate::{Family, Measurement, Record, Word, stun, timed};

/// How long one step may take.
const LIMIT: Duration = Duration::from_secs(10);
/// Where the relay of a server answers, over UDP and TCP.
const RELAY_PORT: u16 = 3478;
/// Far more than the answers of the two requests take.
const LARGEST_ANSWER: usize = 1 << 20;
const USER_AGENT: &str = "usir-measure/1";

/// The server to measure the way to.
pub struct Server {
    name: String,
    port: u16,
    relay_port: u16,
    tls_name: ServerName<'static>,
    tls: TlsConnector,
}

impl Server {
    /// The server at `address`, `https://` and its name. The phone's system
    /// checks the certificate, as for the app's own connections.
    pub fn new(address: &str) -> Result<Self, UsirError> {
        let tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .and_then(|builder| builder.with_platform_verifier())
            .map_err(|error| UsirError::internal(format!("TLS: {error}")))?
            .with_no_client_auth();
        Self::with_tls(address, tls)
    }

    fn with_tls(address: &str, tls: ClientConfig) -> Result<Self, UsirError> {
        let invalid = || UsirError::invalid_input("not the address of a server");
        let url = Url::parse(address).map_err(|_| invalid())?;
        let (Some(Host::Domain(name)), "https") = (url.host(), url.scheme()) else {
            return Err(invalid());
        };
        Ok(Self {
            name: name.to_owned(),
            port: url.port().unwrap_or(443),
            relay_port: RELAY_PORT,
            tls_name: ServerName::try_from(name.to_owned()).map_err(|_| invalid())?,
            tls: TlsConnector::from(Arc::new(tls)),
        })
    }

    async fn addresses(&self) -> Result<Vec<SocketAddr>, Failure> {
        let found = lookup_host((&*self.name, self.port)).await.map_err(|_| Failure::DNS)?;
        let found: Vec<SocketAddr> = found.collect();
        if found.is_empty() { Err(Failure::DNS) } else { Ok(found) }
    }

    /// Where the relay answers at `port`: on the server's own name, over IPv4
    /// if it has that.
    async fn relay(&self, port: u16) -> Result<SocketAddr, Failure> {
        let found = self.addresses().await?;
        let address = found.iter().find(|address| address.is_ipv4()).unwrap_or(&found[0]);
        Ok(SocketAddr::new(address.ip(), port))
    }

    async fn tls(&self, stream: TcpStream) -> Result<TlsStream<TcpStream>, Failure> {
        Ok(self.tls.connect(self.tls_name.clone(), stream).await?)
    }
}

/// Measures `rounds` rounds, each beginning `gap` after the one before began,
/// or at once if that one took longer. `record` gets the number of the round,
/// from 1, with each result.
pub async fn rounds(
    server: &Server,
    rounds: u32,
    gap: Duration,
    clock: &dyn Clock,
    rng: &dyn Rng,
    record: &mut (dyn FnMut(u32, Measurement) + Send),
) {
    for number in 1..=rounds {
        let begin = clock.now();
        round(server, clock, rng, &mut |measurement| record(number, measurement)).await;
        if number < rounds {
            let took = clock.now().saturating_duration_since(begin);
            clock.sleep(gap.saturating_sub(took)).await;
        }
    }
}

/// One round: every step once. A step that fails takes along only the steps
/// that build on it.
async fn round(server: &Server, clock: &dyn Clock, rng: &dyn Rng, record: Record<'_>) {
    let mut steps = Steps { clock, record };
    let addresses = steps.run("dns", None, server.addresses()).await.unwrap_or_default();
    for family in [Family::Ipv4, Family::Ipv6] {
        let wanted = |address: &&SocketAddr| address.is_ipv4() == (family == Family::Ipv4);
        if let Some(address) = addresses.iter().find(wanted) {
            // What stopped it is on record.
            let _ = ask_server(server, *address, family, &mut steps).await;
        }
    }
    let over_udp = async { stun::over_udp(server.relay(server.relay_port).await?, clock, rng).await };
    let _ = steps.run("stun_udp", None, over_udp).await;
    // The relay answers on the port of the web pages, too, without TLS: some
    // networks let nothing else through.
    for (step, port) in [("stun_tcp", server.relay_port), ("stun_tcp_443", server.port)] {
        let over_tcp = async { stun::over_tcp(server.relay(port).await?, rng).await };
        let _ = steps.run(step, None, over_tcp).await;
    }
}

/// A connection to the server, and two requests on it.
async fn ask_server(
    server: &Server,
    address: SocketAddr,
    family: Family,
    steps: &mut Steps<'_>,
) -> Result<(), Failure> {
    let connect = async { Ok(TcpStream::connect(address).await?) };
    let stream = steps.run("tcp", Some(family), connect).await?;
    let stream = steps.run("tls", Some(family), server.tls(stream)).await?;
    let mut requests = open_http(stream).await?;
    for (step, path) in [
        ("versions", "/_matrix/client/versions"),
        ("server_info", "/_usir/client/v1/server_info"),
    ] {
        let ask = ask(&mut requests, &server.name, path);
        steps.run(step, Some(family), ask).await?;
    }
    Ok(())
}

struct Steps<'a> {
    clock: &'a dyn Clock,
    record: Record<'a>,
}

impl Steps<'_> {
    /// Runs and records a step, which fails when it takes too long.
    async fn run<T>(
        &mut self,
        step: &'static str,
        family: Option<Family>,
        action: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        let limited = async {
            timeout(self.clock, LIMIT, action)
                .await
                .unwrap_or(Err(Failure::TIMEOUT))
        };
        timed(self.clock, self.record, step, family, limited).await
    }
}

// -- HTTP -------------------------------------------------------------------------

/// Requests on `stream` until the sender is dropped, as the app keeps a
/// connection for the next request.
async fn open_http(stream: TlsStream<TcpStream>) -> Result<SendRequest<Empty<Bytes>>, Failure> {
    let (requests, connection) = http1::handshake(TokioIo::new(stream)).await?;
    // Its errors come with the answer that they keep from coming.
    tokio::spawn(connection);
    Ok(requests)
}

/// Asks for `path`; the answer is JSON.
async fn ask(requests: &mut SendRequest<Empty<Bytes>>, host: &str, path: &str) -> Result<(), Failure> {
    let request = Request::get(path)
        .header("host", host)
        .header("accept", "application/json")
        .header("user-agent", USER_AGENT)
        .body(Empty::new())
        .map_err(|_| Failure::OTHER)?;
    let answer = requests.send_request(request).await?;
    let status = answer.status().as_u16();
    let body = Limited::new(answer.into_body(), LARGEST_ANSWER).collect().await;
    let body = body.map_err(|error| Failure::of(&*error))?.to_bytes();
    if status >= 400 {
        return Err(Failure(format!("http_{status}").into()));
    }
    // A page of something in between, for example to log in to the Wi-Fi.
    serde_json::from_slice::<Value>(&body).map_err(|_| Failure::ANSWER)?;
    Ok(())
}

// -- failures ---------------------------------------------------------------------

/// What went wrong, in one of a few words: the messages of errors may hold
/// addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Failure(Cow<'static, str>);

impl Failure {
    /// The name was not found, or the question for it got no answer.
    const DNS: Self = Self(Cow::Borrowed("dns"));
    /// It took too long.
    pub(crate) const TIMEOUT: Self = Self(Cow::Borrowed("timeout"));
    /// Something answered, but not as the server does.
    pub(crate) const ANSWER: Self = Self(Cow::Borrowed("answer"));
    const OTHER: Self = Self(Cow::Borrowed("other"));

    /// The word for `error`, or for what caused it.
    fn of(error: &(dyn Error + 'static)) -> Self {
        let mut next = Some(error);
        while let Some(error) = next {
            if let Some(error) = error.downcast_ref::<io::Error>() {
                return Self::of_io(error);
            }
            if let Some(error) = error.downcast_ref::<hyper::Error>()
                && (error.is_incomplete_message() || error.is_closed() || error.is_canceled())
            {
                return Self("closed".into());
            }
            next = error.source();
        }
        Self::OTHER
    }

    fn of_io(error: &io::Error) -> Self {
        use io::ErrorKind::*;
        if let Some(error) = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()) {
            return match error {
                rustls::Error::InvalidCertificate(_) => Self("certificate".into()),
                _ => Self("tls".into()),
            };
        }
        match error.kind() {
            ConnectionRefused => Self("refused".into()),
            ConnectionReset | BrokenPipe => Self("reset".into()),
            ConnectionAborted | NotConnected | UnexpectedEof => Self("closed".into()),
            TimedOut => Self::TIMEOUT,
            NetworkUnreachable | HostUnreachable | AddrNotAvailable => Self("unreachable".into()),
            _ => Self::OTHER,
        }
    }
}

impl Word for Failure {
    fn word(&self) -> String {
        self.0.clone().into_owned()
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::of_io(&error)
    }
}

impl From<hyper::Error> for Failure {
    fn from(error: hyper::Error) -> Self {
        Self::of(&error)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
    use rustls::pki_types::PrivatePkcs8KeyDer;
    use rustls::{RootCertStore, ServerConfig};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpSocket, UdpSocket};
    use tokio_rustls::TlsAcceptor;
    use usir_testkit::platform::SeededRng;
    use usir_types::Timestamp;

    use super::*;

    /// Real time, except that waits are over sooner.
    struct Hurry;

    #[async_trait::async_trait]
    #[allow(clippy::disallowed_methods, reason = "a clock")]
    impl Clock for Hurry {
        fn now(&self) -> Timestamp {
            Timestamp::from_millis(1_766_448_000_000)
        }

        async fn sleep(&self, duration: Duration) {
            tokio::time::sleep(duration / 20).await;
        }
    }

    /// A port of this computer, over TCP and UDP. It refuses connections until
    /// the first one listens. None of the other tests that run meanwhile gets it
    /// as long as both live.
    async fn port() -> (TcpSocket, UdpSocket) {
        loop {
            let tcp = TcpSocket::new_v4().unwrap();
            tcp.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
            // Over UDP, somebody else may have it.
            if let Ok(udp) = UdpSocket::bind(tcp.local_addr().unwrap()).await {
                return (tcp, udp);
            }
        }
    }

    /// A server on this computer for the name `localhost`, which nothing
    /// reaches until it is told to answer.
    struct Stand {
        server: Server,
        http: Option<TcpSocket>,
        acceptor: TlsAcceptor,
    }

    /// The certificate is for `name`, from an authority that the client
    /// trusts.
    async fn stand(name: &str) -> Stand {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut authority = CertificateParams::default();
        authority.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let authority = CertifiedIssuer::self_signed(authority, KeyPair::generate().unwrap()).unwrap();
        let key = KeyPair::generate().unwrap();
        let certificate = CertificateParams::new([name.to_owned()]).unwrap();
        let certificate = certificate.signed_by(&key, &authority).unwrap();
        let mut roots = RootCertStore::empty();
        roots.add(authority.der().clone()).unwrap();

        let client = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate.der().clone()],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        let (http, _udp) = port().await;
        let address = format!("https://localhost:{}", http.local_addr().unwrap().port());
        Stand {
            server: Server::with_tls(&address, client).unwrap(),
            http: Some(http),
            acceptor: TlsAcceptor::from(Arc::new(config)),
        }
    }

    impl Stand {
        /// Gives `answers`, one after another, to the requests on one
        /// connection, and closes it. The next connection reaches the relay.
        fn answer(&mut self, answers: &'static [&'static str]) {
            let http = self.http.take().unwrap().listen(8).unwrap();
            let acceptor = self.acceptor.clone();
            tokio::spawn(async move {
                let (stream, _) = http.accept().await.unwrap();
                if let Ok(mut stream) = acceptor.accept(stream).await {
                    for answer in answers {
                        let mut request = Vec::new();
                        while !request.ends_with(b"\r\n\r\n") {
                            request.push(stream.read_u8().await.unwrap());
                        }
                        stream.write_all(answer.as_bytes()).await.unwrap();
                    }
                    stream.shutdown().await.unwrap();
                }
                relay_over_tcp(&http).await;
            });
        }

        /// A relay that answers over both.
        async fn relay(&mut self) {
            let (tcp, udp) = port().await;
            self.server.relay_port = tcp.local_addr().unwrap().port();
            let tcp = tcp.listen(8).unwrap();
            tokio::spawn(async move {
                let mut request = [0; 20];
                // The first packet gets lost.
                udp.recv(&mut request).await.unwrap();
                let (_, from) = udp.recv_from(&mut request).await.unwrap();
                udp.send_to(&address_for(&request), from).await.unwrap();
                relay_over_tcp(&tcp).await;
            });
        }

        /// The steps of one round, with what went wrong in each.
        async fn measure(&self) -> Vec<(&'static str, Option<Family>, Option<String>)> {
            let mut steps = Vec::new();
            round(&self.server, &Hurry, &SeededRng::new(1), &mut |step| {
                assert!(step.ms > 0.0 && step.ms < 20_000.0);
                steps.push((step.step, step.family, step.error));
            })
            .await;
            steps
        }
    }

    /// What a relay answers to `request`.
    fn address_for(request: &[u8; 20]) -> Vec<u8> {
        let address: &[u8] = &[0, 0x20, 0, 8, 0, 1, 2, 3, 4, 5, 6, 7];
        [&[1, 1, 0, 12], &request[4..], address].concat()
    }

    async fn relay_over_tcp(listener: &TcpListener) {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 20];
        stream.read_exact(&mut request).await.unwrap();
        stream.write_all(&address_for(&request)).await.unwrap();
    }

    const JSON: &str = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";
    const V4: Option<Family> = Some(Family::Ipv4);

    fn ok(step: &'static str, family: Option<Family>) -> (&'static str, Option<Family>, Option<String>) {
        (step, family, None)
    }

    fn failed(
        step: &'static str,
        family: Option<Family>,
        error: &str,
    ) -> (&'static str, Option<Family>, Option<String>) {
        (step, family, Some(error.to_owned()))
    }

    /// Without the attempts over IPv6, which `localhost` may have as well and
    /// where nothing listens.
    fn over_ipv4(
        steps: Vec<(&'static str, Option<Family>, Option<String>)>,
    ) -> Vec<(&'static str, Option<Family>, Option<String>)> {
        let steps = steps.into_iter();
        steps.filter(|(_, family, _)| *family != Some(Family::Ipv6)).collect()
    }

    #[tokio::test]
    async fn every_step_of_a_round() {
        let mut stand = stand("localhost").await;
        stand.answer(&[JSON, JSON]);
        stand.relay().await;
        assert_eq!(
            over_ipv4(stand.measure().await),
            [
                ok("dns", None),
                ok("tcp", V4),
                ok("tls", V4),
                ok("versions", V4),
                ok("server_info", V4),
                ok("stun_udp", None),
                ok("stun_tcp", None),
                ok("stun_tcp_443", None),
            ]
        );
    }

    #[tokio::test]
    async fn a_certificate_for_another_name_ends_the_connection() {
        let mut stand = stand("example.org").await;
        stand.answer(&[JSON, JSON]);
        stand.relay().await;
        assert_eq!(
            over_ipv4(stand.measure().await),
            [
                ok("dns", None),
                ok("tcp", V4),
                failed("tls", V4, "certificate"),
                ok("stun_udp", None),
                ok("stun_tcp", None),
                ok("stun_tcp_443", None),
            ]
        );
    }

    #[tokio::test]
    async fn answers_that_are_not_the_servers() {
        let page = "HTTP/1.1 200 OK\r\ncontent-length: 6\r\n\r\n<html>";
        let unavailable = "HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n";
        let cut_off = "HTTP/1.1 200 OK\r\ncontent-length: 200\r\n\r\n{";
        for (answers, error) in [
            (vec![page], "answer"),
            (vec![unavailable], "http_502"),
            (vec![cut_off], "closed"),
            (vec![], "closed"),
        ] {
            let mut stand = stand("localhost").await;
            stand.answer(answers.leak());
            let steps = over_ipv4(stand.measure().await);
            assert_eq!(steps[3..steps.len() - 3], [failed("versions", V4, error)]);
        }
    }

    #[tokio::test]
    async fn a_server_that_nothing_reaches() {
        let mut stand = stand("localhost").await;
        // Nothing listens there either, and none of the packets gets an answer.
        let (tcp, _udp) = port().await;
        stand.server.relay_port = tcp.local_addr().unwrap().port();
        assert_eq!(
            over_ipv4(stand.measure().await),
            [
                ok("dns", None),
                failed("tcp", V4, "refused"),
                failed("stun_udp", None, "timeout"),
                failed("stun_tcp", None, "refused"),
                failed("stun_tcp_443", None, "refused"),
            ]
        );
    }

    /// A name that does not exist. No name server is asked, and none can take too long to say
    /// so: a part of a name has at most 63 letters.
    fn nobody() -> String {
        "a".repeat(64) + ".invalid"
    }

    #[tokio::test]
    async fn a_name_that_does_not_exist() {
        let mut stand = stand("localhost").await;
        stand.server.name = nobody();
        assert_eq!(
            stand.measure().await,
            [
                failed("dns", None, "dns"),
                failed("stun_udp", None, "dns"),
                failed("stun_tcp", None, "dns"),
                failed("stun_tcp_443", None, "dns"),
            ]
        );
    }

    #[tokio::test]
    async fn rounds_are_numbered() {
        let mut stand = stand("localhost").await;
        stand.server.name = nobody();
        let mut numbers = Vec::new();
        let rng = SeededRng::new(1);
        rounds(
            &stand.server,
            2,
            Duration::from_secs(1),
            &Hurry,
            &rng,
            &mut |round, _| {
                numbers.push(round);
            },
        )
        .await;
        assert_eq!(numbers, [1, 1, 1, 1, 2, 2, 2, 2]);
    }

    #[test]
    fn only_https_addresses_with_a_name() {
        assert!(Server::new("https://test.example.org").is_ok());
        for bad in [
            "http://test.example.org",
            "https://192.0.2.1",
            "https://[2001:db8::1]:8448",
            "test.example.org",
            "",
        ] {
            assert!(Server::new(bad).is_err(), "{bad}");
        }
    }
}
