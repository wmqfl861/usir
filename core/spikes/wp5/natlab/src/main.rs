// SPDX-License-Identifier: AGPL-3.0-only

//! Verification 02, the part in container networks: the real
//! `WebRtcConnector` on two phones in network namespaces, behind the NATs
//! that `lab.sh` builds, with the STUN and TURN of two servers (coturn) and
//! a signaling relay on the "internet". See README.md.
//!
//! ```text
//! natlab relay  LISTEN_ADDR
//! natlab answer NAME RELAY_ADDR ICE_JSON
//! natlab offer  NAME PEER RELAY_ADDR ICE_JSON CASE TRIALS OUT_FILE
//! natlab chats  CASE PLAN_JSON OUT_FILE
//! ```
//!
//! Signaling goes over TCP through the relay as the C4 contents of the
//! signals, stamped and checked for freshness as `MatrixSignaling` does;
//! the relay stands in for the two Matrix servers. Every trial is a new
//! offer from the same connector, as the direct-chat engine makes them. With
//! `FILE_KB` in the environment it also sends that much on the channel for
//! files.

mod chats;
mod files;

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::BoxStream;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc};
use usir_p2p::webrtc::{IceServer, StaticIceServers, WebRtcConnector};
use usir_testkit::platform::SeededRng;
use usir_types::matrix::{DeviceTarget, ToDeviceReport};
use usir_types::signaling::{IncomingSignal, SentSignal, Signal, SignalBody, SignalingConfig};
use usir_types::transport::{ConnectRequest, Connector};
use usir_types::{Clock, DeviceId, DeviceKey, MasterKey, Result, RoomId, Signaling, Timestamp, Transport, UserId};

/// Longer than an attempt lives (30 s).
const ATTEMPT_WAIT: Duration = Duration::from_secs(35);
/// How long the first frame over a new channel may take, there and back.
const ECHO_WAIT: Duration = Duration::from_secs(20);
/// How long a file may take, and what comes after its last piece.
const FILE_WAIT: Duration = Duration::from_secs(300);
const FILE_END: &[u8] = b"end";

/// The log lines of the libraries (webrtc-rs logs through `log`) on stderr,
/// at the level that `NATLAB_LOG` names (`debug`, `trace`); off without it.
struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                % 100_000;
            eprintln!("{millis:05} {} {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

fn init_log() {
    let level = match std::env::var("NATLAB_LOG").as_deref() {
        Ok("trace") => log::LevelFilter::Trace,
        Ok("debug") => log::LevelFilter::Debug,
        Ok("info") => log::LevelFilter::Info,
        Ok("warn") => log::LevelFilter::Warn,
        _ => return,
    };
    if log::set_logger(&StderrLog).is_ok() {
        log::set_max_level(level);
    }
}

/// The real clock.
struct RealClock;

#[async_trait]
impl Clock for RealClock {
    fn now(&self) -> Timestamp {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Timestamp::from_millis(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
    }

    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }
}

fn device(name: &str) -> DeviceTarget {
    DeviceTarget {
        user_id: UserId::new(format!("@{name}:lab.usir.test")),
        device_id: DeviceId::new("PHONE"),
    }
}

fn name_of(target: &DeviceTarget) -> String {
    format!("{}|{}", target.user_id.as_str(), target.device_id.as_str())
}

/// The lab's phones have no cross-signing: its signaling checks no key.
fn no_key() -> MasterKey {
    MasterKey::new("lab")
}

/// Signals over a TCP connection to the relay, one JSON object per line.
struct TcpSignaling {
    me: DeviceTarget,
    config: SignalingConfig,
    clock: Arc<dyn Clock>,
    out: mpsc::UnboundedSender<String>,
    incoming: broadcast::Sender<IncomingSignal>,
}

impl TcpSignaling {
    async fn connect(relay: &str, me: DeviceTarget, clock: Arc<dyn Clock>) -> Arc<Self> {
        let stream = TcpStream::connect(relay).await.expect("connect to the signaling relay");
        stream.set_nodelay(true).expect("nodelay");
        let (read, mut write) = stream.into_split();
        let hello = json!({ "hello": name_of(&me) });
        write
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .expect("hello to the relay");
        let (out, mut lines_out) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(line) = lines_out.recv().await {
                if write.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let (incoming, _) = broadcast::channel(4096);
        let sender = incoming.clone();
        let config = SignalingConfig::default();
        let reader_clock = clock.clone();
        let reader_config = config.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let (Some(user), Some(device), Some(event_type)) = (
                    message["from_user"].as_str(),
                    message["from_device"].as_str(),
                    message["type"].as_str(),
                ) else {
                    continue;
                };
                let Ok(Some(signal)) = Signal::from_content(event_type, &message["content"]) else {
                    continue;
                };
                let Some(signal) = signal.arrived(reader_clock.now(), &reader_config) else {
                    continue;
                };
                let _ = sender.send(IncomingSignal {
                    sender: UserId::new(user),
                    sender_device: DeviceId::new(device),
                    sender_key: DeviceKey::new("lab"),
                    sender_master_key: Some(no_key()),
                    signal,
                });
            }
        });
        Arc::new(Self {
            me,
            config,
            clock,
            out,
            incoming,
        })
    }
}

#[async_trait]
impl Signaling for TcpSignaling {
    async fn send(
        &self,
        targets: &[DeviceTarget],
        _signed_by: &MasterKey,
        room: &RoomId,
        body: SignalBody,
    ) -> Result<SentSignal> {
        let signal = Signal::stamp(room.clone(), self.clock.now(), &self.config, body);
        for target in targets {
            let line = json!({
                "to": name_of(target),
                "from_user": self.me.user_id.as_str(),
                "from_device": self.me.device_id.as_str(),
                "type": signal.event_type(),
                "content": signal.to_content(),
            });
            let _ = self.out.send(format!("{line}\n"));
        }
        Ok(SentSignal {
            signal,
            report: ToDeviceReport::default(),
        })
    }

    fn subscribe(&self) -> BoxStream<'static, IncomingSignal> {
        futures::stream::unfold(self.incoming.subscribe(), |mut receiver| async move {
            loop {
                match receiver.recv().await {
                    Ok(signal) => return Some((signal, receiver)),
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        })
        .boxed()
    }
}

/// `[{"urls": [...], "username": "...", "credential": "..."}]`
fn ice_servers(text: &str) -> Vec<IceServer> {
    let servers: Value = serde_json::from_str(text).expect("the ICE servers as JSON");
    servers
        .as_array()
        .expect("a list of ICE servers")
        .iter()
        .map(|server| IceServer {
            urls: server["urls"]
                .as_array()
                .expect("urls")
                .iter()
                .map(|url| url.as_str().expect("a URL").to_owned())
                .collect(),
            username: server["username"].as_str().unwrap_or_default().to_owned(),
            credential: server["credential"].as_str().unwrap_or_default().to_owned(),
        })
        .collect()
}

fn connector(me: DeviceTarget, signaling: Arc<TcpSignaling>, ice: &str, clock: Arc<dyn Clock>) -> WebRtcConnector {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
        ^ u64::from(std::process::id());
    WebRtcConnector::new(
        me,
        signaling,
        Arc::new(StaticIceServers(ice_servers(ice))),
        clock,
        Arc::new(SeededRng::new(seed)),
    )
}

/// Passes each line to the connection its `to` names.
async fn relay(listen: &str) {
    let listener = TcpListener::bind(listen).await.expect("listen");
    let peers: Arc<Mutex<HashMap<String, mpsc::UnboundedSender<String>>>> = Arc::default();
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        let peers = peers.clone();
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let Ok(Some(hello)) = lines.next_line().await else {
                return;
            };
            let Some(name) = serde_json::from_str::<Value>(&hello)
                .ok()
                .and_then(|v| v["hello"].as_str().map(str::to_owned))
            else {
                return;
            };
            let (sender, mut queue) = mpsc::unbounded_channel::<String>();
            peers.lock().unwrap().insert(name, sender);
            tokio::spawn(async move {
                while let Some(line) = queue.recv().await {
                    if write.write_all(line.as_bytes()).await.is_err() {
                        break;
                    }
                }
            });
            while let Ok(Some(line)) = lines.next_line().await {
                let Some(to) = serde_json::from_str::<Value>(&line)
                    .ok()
                    .and_then(|v| v["to"].as_str().map(str::to_owned))
                else {
                    continue;
                };
                let target = peers.lock().unwrap().get(&to).cloned();
                if let Some(target) = target {
                    let _ = target.send(format!("{line}\n"));
                }
            }
        });
    }
}

/// Answers every offer and echoes every frame of the channels, with the path
/// of the channel as this side sees it at the end.
async fn answer(name: &str, relay: &str, ice: &str) {
    let clock: Arc<dyn Clock> = Arc::new(RealClock);
    let me = device(name);
    let signaling = TcpSignaling::connect(relay, me.clone(), clock.clone()).await;
    let mut inbox = signaling.subscribe();
    let connector = Arc::new(connector(me, signaling, ice, clock));
    eprintln!("answering as {name}");
    while let Some(incoming) = inbox.next().await {
        if !matches!(incoming.signal.body, SignalBody::Offer(_)) {
            continue;
        }
        let attempt = match connector.accept(&incoming, &no_key(), false).await {
            Ok(attempt) => attempt,
            Err(err) => {
                eprintln!("accept: {}: {}", err.code, err.message);
                continue;
            }
        };
        tokio::spawn(async move {
            match attempt.connected().await {
                Ok(transport) => {
                    if let Some(files) = transport.files() {
                        tokio::spawn(take_files(files));
                    }
                    while let Ok(Some(mut frame)) = transport.recv().await {
                        frame.extend_from_slice(format!("{:?}", transport.connection_kind()).as_bytes());
                        if transport.send(frame).await.is_err() {
                            break;
                        }
                    }
                }
                Err(err) => eprintln!("answered attempt failed: {}: {}", err.code, err.message),
            }
        });
    }
}

/// Takes what comes on the channel for files, and says so at each end of one.
async fn take_files(files: Arc<dyn Transport>) {
    while let Ok(Some(frame)) = files.recv().await {
        if frame == FILE_END && files.send(frame).await.is_err() {
            return;
        }
    }
}

/// Sends `kilobytes` on the channel for files. `None` unless the peer says
/// within [`FILE_WAIT`] that it has all of them.
async fn send_file(transport: &dyn Transport, kilobytes: usize) -> Option<u64> {
    let files = transport.files()?;
    let before = Instant::now();
    let sent = async {
        for _ in 0..kilobytes.div_ceil(16) {
            files.send(vec![0; 16 << 10]).await.ok()?;
        }
        files.send(FILE_END.to_vec()).await.ok()?;
        files.recv().await.ok()?
    };
    tokio::time::timeout(FILE_WAIT, sent).await.ok()??;
    Some(before.elapsed().as_millis() as u64)
}

fn millis_since(start: Timestamp, at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |at| {
        json!(at.saturating_duration_since(start).as_millis() as u64)
    })
}

/// Offers `trials` times, one after the other, and writes one JSON line per
/// trial to `out`.
async fn offer(name: &str, peer: &str, relay: &str, ice: &str, case: &str, trials: usize, out: &str) {
    let clock: Arc<dyn Clock> = Arc::new(RealClock);
    let me = device(name);
    let signaling = TcpSignaling::connect(relay, me.clone(), clock.clone()).await;
    let connector = connector(me, signaling, ice, clock.clone());
    let mut results = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
        .expect("open the results file");
    let file_kb = std::env::var("FILE_KB").map_or(0, |kb| kb.parse().expect("FILE_KB is a number"));
    for trial in 0..trials {
        let mut file = None;
        let request = ConnectRequest {
            room_id: RoomId::new("!lab:lab.usir.test"),
            peer: device(peer),
            master_key: no_key(),
            relay_only: false,
        };
        let attempt = connector.connect(request).await.expect("the offer goes out");
        let outcome = tokio::time::timeout(ATTEMPT_WAIT, attempt.connected()).await;
        let timings = attempt.timings();
        let (error, echo, their_kind) = match outcome {
            Ok(Ok(transport)) => {
                let before = Instant::now();
                let sent = transport.send(b"ping".to_vec()).await.is_ok();
                let echoed = tokio::time::timeout(ECHO_WAIT, transport.recv()).await;
                let echoed = echoed.ok().and_then(Result::ok).flatten().filter(|_| sent);
                let kind =
                    echoed.and_then(|frame| String::from_utf8(frame).ok()?.strip_prefix("ping").map(str::to_owned));
                let took = before.elapsed().as_millis() as u64;
                if file_kb > 0 {
                    file = send_file(&*transport, file_kb).await;
                }
                transport.close().await;
                (Value::Null, kind.is_some().then_some(took), kind)
            }
            Ok(Err(err)) => (json!(format!("{}: {}", err.code, err.message)), None, None),
            Err(_) => (json!("timeout"), None, None),
        };
        let start = timings.started;
        let record = json!({
            "case": case,
            "trial": trial,
            "kind": timings.kind.map(|kind| format!("{kind:?}")),
            "their_kind": their_kind,
            "answered_ms": millis_since(start, timings.answered),
            "gathered_ms": millis_since(start, timings.gathered),
            "connected_ms": millis_since(start, timings.connected),
            "echo": echo.is_some(),
            "echo_ms": echo,
            "file_ms": file,
            "error": error,
        });
        println!("{record}");
        writeln!(results, "{record}").expect("write the result");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[tokio::main]
async fn main() {
    init_log();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| {
        args.get(i)
            .map(String::as_str)
            .expect("missing argument; see the comment at the top")
    };
    match arg(0) {
        "relay" => relay(arg(1)).await,
        "answer" => answer(arg(1), arg(2), arg(3)).await,
        "offer" => {
            let trials = arg(6).parse().expect("TRIALS is a number");
            offer(arg(1), arg(2), arg(3), arg(4), arg(5), trials, arg(7)).await;
        }
        "chats" => chats::run(arg(1), arg(2), arg(3)).await,
        other => panic!("unknown command {other}"),
    }
}
