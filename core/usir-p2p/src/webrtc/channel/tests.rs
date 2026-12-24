// SPDX-License-Identifier: AGPL-3.0-only

//! The two data channels over a way that is as slow as the network of a
//! phone can be. The tests in `webrtc/tests.rs` go over the loopback
//! interface, where nothing waits for long.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use super::super::tests::{loopback_settings, within};
use super::*;

/// 2 Mbit/s.
const RATE: u32 = 250_000;

/// Takes the packets from one peer on this machine to the other, [`RATE`]
/// bytes a second of those that `a` sends. What there is no room for in its
/// socket is lost, as in a router.
struct SlowWay {
    /// Where `a` finds `b`, and `b` finds `a`.
    ends: [SocketAddr; 2],
    over: Arc<AtomicBool>,
}

impl SlowWay {
    fn between(a: SocketAddr, b: SocketAddr) -> Self {
        let over = Arc::new(AtomicBool::new(false));
        let sockets = [(); 2].map(|()| {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            socket.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
            Arc::new(socket)
        });
        let ends = [&sockets[0], &sockets[1]].map(|socket| socket.local_addr().unwrap());
        for (from, to, peer, rate) in [(0, 1, b, Some(RATE)), (1, 0, a, None)] {
            let (from, to, over) = (sockets[from].clone(), sockets[to].clone(), over.clone());
            std::thread::spawn(move || {
                let mut packet = [0; 2048];
                while !over.load(Ordering::SeqCst) {
                    let Ok(len) = from.recv(&mut packet) else {
                        continue;
                    };
                    if let Some(rate) = rate {
                        std::thread::sleep(Duration::from_secs(1) * len as u32 / rate);
                    }
                    let _ = to.send_to(&packet[..len], peer);
                }
            });
        }
        Self { ends, over }
    }
}

impl Drop for SlowWay {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
    }
}

/// The first candidate that a peer gathers, and its address.
async fn candidate(events: &mut mpsc::UnboundedReceiver<PeerEvent>) -> (String, SocketAddr) {
    loop {
        if let PeerEvent::Candidate { line, .. } = within(10, events.recv()).await.unwrap() {
            let fields: Vec<&str> = line.split(' ').collect();
            let address = SocketAddr::new(fields[4].parse().unwrap(), fields[5].parse().unwrap());
            return (line, address);
        }
    }
}

/// The channels of two peers that know of each other only the ends of a slow
/// way.
async fn over_a_slow_way() -> (RawChannel, RawChannel, SlowWay) {
    let settings = loopback_settings();
    let (a, mut a_events) = Peer::new(&settings, false).await.unwrap();
    let (b, mut b_events) = Peer::new(&settings, false).await.unwrap();
    let offer = a.offer().await.unwrap();
    let answer = b.answer(&offer).await.unwrap();
    a.start_offered(&offer, &answer, Vec::new(), false).await.unwrap();
    b.start_answered(&answer, Vec::new(), false).await.unwrap();
    let ((a_line, a_at), (b_line, b_at)) = (candidate(&mut a_events).await, candidate(&mut b_events).await);
    let way = SlowWay::between(a_at, b_at);
    let port = |address: SocketAddr| format!(" {} ", address.port());
    for (peer, line, was, is) in [(&a, b_line, b_at, way.ends[0]), (&b, a_line, a_at, way.ends[1])] {
        assert!(peer.add_remote_candidate(&line.replace(&port(was), &port(is))).await);
    }
    let [a, b] = [a, b].map(|peer| RawChannel::new(peer, ConnectionKind::Direct));
    assert!(within(10, a.opened()).await && within(10, b.opened()).await);
    (a, b, way)
}

/// The file would take four seconds, and it all waits in the send buffer
/// when the message comes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_does_not_wait_for_a_file() {
    const CHUNKS: usize = 64;
    let (a, b, _way) = over_a_slow_way().await;
    let (a_files, b_files) = (a.files().unwrap(), b.files().unwrap());
    for _ in 0..CHUNKS {
        within(5, a_files.send(vec![0; 16 << 10])).await.unwrap();
    }
    within(5, a.send(b"a message".to_vec())).await.unwrap();
    let came = Arc::new(AtomicUsize::new(0));
    let counted = came.clone();
    let file = tokio::spawn(async move {
        while let Ok(Some(_)) = b_files.recv().await {
            counted.fetch_add(1, Ordering::SeqCst);
        }
    });
    assert_eq!(within(10, b.recv()).await.unwrap().unwrap(), b"a message");
    let before = came.load(Ordering::SeqCst);
    assert!(before < CHUNKS / 2, "{before} of {CHUNKS} chunks came first");
    a.close().await;
    within(10, file).await.unwrap();
}
