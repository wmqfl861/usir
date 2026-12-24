// SPDX-License-Identifier: AGPL-3.0-only

//! Two phones that connect directly, on the fakes: the messages go over a
//! homeserver in memory, and the channels take the way that the test says.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::Poll;
use std::time::Duration;

use futures::poll;
use usir_measure::Measurement;
use usir_measure::direct::{self, Network, Side, codes};
use usir_p2p::MatrixSignaling;
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::SeededRng;
use usir_testkit::transport::{FakeConnector, FakeP2p, FakeP2pConfig, FakeRoute};
use usir_types::error::codes::TIMEOUT;
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::SignalingConfig;
use usir_types::transport::codes::CONNECT_FAILED;
use usir_types::transport::{ConnectRequest, Connector};
use usir_types::{Clock, CryptoGateway, MasterKey, MatrixGateway, RoomId, UserId};

/// The app on a phone, logged in to an account made for the test.
struct Phone {
    device: DeviceTarget,
    matrix: Arc<FakeMatrixClient>,
    signaling: Arc<MatrixSignaling>,
    connector: FakeConnector,
    clock: ManualClock,
}

impl Phone {
    async fn new(server: &FakeMatrix, p2p: &FakeP2p, clock: &ManualClock, name: &str) -> Self {
        let matrix = Arc::new(server.logged_in_client(name).await);
        let session = matrix.session().expect("logged in");
        let device = DeviceTarget {
            user_id: session.user_id,
            device_id: session.device_id,
        };
        let signaling = MatrixSignaling::new(matrix.clone(), Arc::new(clock.clone()), SignalingConfig::default());
        let signaling = Arc::new(signaling);
        Self {
            connector: p2p.connector(device.clone(), signaling.clone()),
            device,
            matrix,
            signaling,
            clock: clock.clone(),
        }
    }

    fn side(&self) -> Side<'_> {
        Side {
            matrix: &*self.matrix,
            signaling: &*self.signaling,
            connector: &self.connector,
            clock: &self.clock,
        }
    }

    fn user(&self) -> &UserId {
        &self.device.user_id
    }

    async fn master_key(&self) -> MasterKey {
        let own = self.matrix.own_cross_signing().await.expect("own keys");
        own.master_key.expect("an identity")
    }
}

struct World {
    clock: ManualClock,
    p2p: FakeP2p,
    /// Waits.
    anna: Phone,
    /// Connects to it.
    ben: Phone,
    /// How many channels came up for anna.
    channels: AtomicU32,
}

impl World {
    async fn new() -> Self {
        Self::with_identities([true, true]).await
    }

    /// Whether an identity vouches for the phones of anna and ben.
    async fn with_identities(identities: [bool; 2]) -> Self {
        let clock = ManualClock::default();
        let server = FakeMatrix::with_clock("fake.usir.test", Arc::new(clock.clone()));
        let p2p = FakeP2p::new(Arc::new(clock.clone()), Arc::new(SeededRng::new(1)));
        let [anna, ben] = [
            Phone::new(&server, &p2p, &clock, "anna").await,
            Phone::new(&server, &p2p, &clock, "ben").await,
        ];
        for (phone, has_one) in [&anna, &ben].into_iter().zip(identities) {
            if has_one {
                phone.matrix.bootstrap_cross_signing().await.expect("an identity");
            }
        }
        Self {
            clock,
            p2p,
            anna,
            ben,
            channels: AtomicU32::new(0),
        }
    }

    /// Runs `work`, with both phones syncing. Time passes when nothing else
    /// can happen.
    async fn run<T>(&self, work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);
        loop {
            for _ in 0..20 {
                if let Poll::Ready(done) = poll!(work.as_mut()) {
                    return done;
                }
                for phone in [&self.anna, &self.ben] {
                    phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
                }
                tokio::task::yield_now().await;
            }
            self.clock.advance_to_next().expect("something goes on");
        }
    }

    /// Anna waits, on this network.
    async fn wait(&self, network: &Network) {
        let came_up = || {
            self.channels.fetch_add(1, Ordering::Relaxed);
        };
        direct::answer(self.anna.side(), network, &came_up).await;
    }

    /// Ben connects to anna, `rounds` times: `<round> <step> <ms>`, or the
    /// error instead of the time.
    async fn connect(&self, rounds: u32, results: &mut Vec<String>) -> Result<(), String> {
        let mut record = |round, result: Measurement| {
            let says = result.error.unwrap_or_else(|| result.ms.to_string());
            results.push(format!("{round} {} {says}", result.step));
        };
        let connected = direct::rounds(self.ben.side(), self.anna.user(), rounds, &mut record);
        connected.await.map_err(|error| error.code)
    }

    /// Both, until ben is done.
    async fn measure(&self, rounds: u32) -> Vec<String> {
        let network = guangzhou();
        let mut results = Vec::new();
        self.run(async {
            tokio::select! {
                () = self.wait(&network) => panic!("anna does not wait any more"),
                done = self.connect(rounds, &mut results) => done.expect("anna is there"),
            }
        })
        .await;
        results
    }
}

fn guangzhou() -> Network {
    Network {
        name: "移动-5G-广州".to_owned(),
        in_mainland: true,
    }
}

#[tokio::test]
async fn phones_connect_and_say_how_long_each_part_took() {
    let world = World::new().await;
    world.p2p.set_config(FakeP2pConfig {
        direct_time: Duration::from_millis(400),
        ..FakeP2pConfig::default()
    });
    let results = world.measure(2).await;
    let round = |number| {
        [
            "p2p_answer 0",
            "p2p_candidates 0",
            "p2p_handshake 400",
            "p2p_direct 400",
        ]
        .map(|result| format!("{number} {result}"))
    };
    let (rtt, others): (Vec<_>, Vec<_>) = results.into_iter().partition(|result| result.contains("_rtt "));
    assert_eq!(others, [round(1), round(2)].concat());
    // This one is real time.
    let steps: Vec<_> = rtt
        .iter()
        .map(|result| result.rsplit_once(' ').expect("a time").0)
        .collect();
    assert_eq!(steps, ["1 p2p_direct_rtt", "2 p2p_direct_rtt"]);
    assert!(!rtt.iter().any(|result| result.contains("USIR")), "{rtt:?}");
    assert_eq!(world.channels.load(Ordering::Relaxed), 2);
    // Nothing stays open.
    let links = world.p2p.links_between(&world.anna.device, &world.ben.device);
    assert_eq!(links.len(), 2);
    assert!(!links.iter().any(|link| link.is_open()));
}

#[tokio::test]
async fn the_way_and_a_failure_are_on_record() {
    let world = World::new().await;
    world.p2p.set_config(FakeP2pConfig {
        relay_time: Duration::from_millis(900),
        blocked_time: Duration::from_secs(15),
        ..FakeP2pConfig::default()
    });
    let (anna, ben) = (&world.anna.device, &world.ben.device);
    world.p2p.set_route(anna, ben, FakeRoute::RelayOnly);
    let relayed = world.measure(1).await;
    assert!(relayed.contains(&"1 p2p_relayed 900".to_owned()), "{relayed:?}");
    assert!(relayed.last().expect("results").starts_with("1 p2p_relayed_rtt "));

    // One that fails does not end it.
    world.p2p.set_route(anna, ben, FakeRoute::Blocked);
    let blocked = world.measure(2).await;
    let failures: Vec<_> = blocked.iter().filter(|result| result.contains(" p2p ")).collect();
    assert_eq!(
        failures,
        [&format!("1 p2p {CONNECT_FAILED}"), &format!("2 p2p {CONNECT_FAILED}")]
    );
}

#[tokio::test]
async fn a_phone_says_which_network_it_is_in() {
    let world = World::new().await;
    let begin = world.clock.now();
    let there = world.run(direct::meet(world.ben.side(), world.anna.user())).await;
    assert_eq!(there.expect_err("nobody waits").code, codes::NOBODY_THERE);
    assert_eq!(
        world.clock.now().saturating_duration_since(begin),
        Duration::from_secs(30)
    );
    let nobody = UserId::new("@nobody:fake.usir.test");
    let there = world.run(direct::meet(world.ben.side(), &nobody)).await;
    assert_eq!(there.expect_err("no such account").code, codes::NOBODY_THERE);

    // Anna begins to wait only after ben has asked. The name comes from
    // another phone: only so much of it counts.
    let long = Network {
        name: "网".repeat(100),
        in_mainland: false,
    };
    let there = world
        .run(async {
            let wait = async {
                world.clock.sleep(Duration::from_secs(12)).await;
                world.wait(&long).await;
            };
            tokio::select! {
                () = wait => panic!("anna does not wait any more"),
                there = direct::meet(world.ben.side(), world.anna.user()) => there.expect("anna is there"),
            }
        })
        .await;
    assert_eq!(there.name, "网".repeat(40));
    assert!(!there.in_mainland);
}

/// What is tried while the other phone is gone says nothing about the network.
#[tokio::test]
async fn it_ends_when_the_other_phone_has_gone() {
    let world = World::new().await;
    let network = guangzhou();
    let mut results = Vec::new();
    let outcome = world
        .run(async {
            let wait = async {
                let gone = world.clock.sleep(Duration::from_secs(3));
                tokio::select! {
                    () = world.wait(&network) => {}
                    () = gone => {}
                }
                std::future::pending::<()>().await;
            };
            tokio::select! {
                () = wait => unreachable!("it goes on"),
                outcome = world.connect(20, &mut results) => outcome,
            }
        })
        .await;
    assert_eq!(outcome, Err(codes::NOBODY_THERE.to_owned()));
    assert!(!results.is_empty());
    assert!(!results.iter().any(|result| result.contains(" p2p ")), "{results:?}");
}

/// Whoever connects learns the addresses of this phone.
#[tokio::test]
async fn only_a_phone_that_has_said_hello_may_connect() {
    let world = World::new().await;
    let request = ConnectRequest {
        room_id: RoomId::new("!measure:usir.invalid"),
        peer: world.anna.device.clone(),
        master_key: world.anna.master_key().await,
        relay_only: false,
    };
    let network = guangzhou();
    let answered = world.run(async {
        let attempt = world.ben.connector.connect(request).await.expect("an offer");
        tokio::select! {
            () = world.wait(&network) => panic!("anna does not wait any more"),
            answered = attempt.answered() => answered,
        }
    });
    assert_eq!(answered.await.expect_err("no answer").code, TIMEOUT);
}

#[tokio::test]
async fn a_device_that_nobody_vouches_for_gets_no_answer() {
    let world = World::with_identities([true, false]).await;
    let network = guangzhou();
    let there = world.run(async {
        tokio::select! {
            () = world.wait(&network) => panic!("anna does not wait any more"),
            there = direct::meet(world.ben.side(), world.anna.user()) => there,
        }
    });
    assert_eq!(there.await.expect_err("no answer").code, codes::NOBODY_THERE);
}
