// SPDX-License-Identifier: AGPL-3.0-only

//! One webrtc-rs peer connection with the two data channels of C5, and what
//! is read from and written into connection descriptions and candidates.

use std::net::{IpAddr, SocketAddr};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait_crate::async_trait;
use rtc::peer_connection::configuration::setting_engine::{IceSpedMode, SctpSnapMode};
use rtc_ice::mdns::MulticastDnsMode;
use tokio::sync::{Notify, mpsc};
use usir_types::signaling::MAX_CANDIDATE_CHARS;
use usir_types::transport::local_address_allowed;
use usir_types::{ConnectionKind, Result};
use webrtc::data_channel::{DataChannel, RTCDataChannelInit};
use webrtc::peer_connection::{
    PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfiguration, RTCConfigurationBuilder,
    RTCIceCandidate, RTCIceCandidateInit, RTCIceCandidateType, RTCIceConnectionState, RTCIceGatheringState,
    RTCIceServer, RTCIceTransportPolicy, RTCPeerConnectionIceEvent, RTCPeerConnectionState, RTCSessionDescription,
    SettingEngine, SettingEngineBuilder,
};
use webrtc::runtime::default_runtime;

use super::{IceServer, Settings, connect_failed};
use crate::session::Fingerprint;

/// The streams of the data channel for the messages and of that for files.
/// Negotiated out of band: both sides open them themselves, without the
/// in-band open message.
const CHANNEL_ID: u16 = 0;
const FILES_ID: u16 = 1;

/// The label of the data channels. Never sent, since they are negotiated out
/// of band.
const CHANNEL_LABEL: &str = "usir";

/// How many bytes may wait in the send buffer of a data channel,
/// unacknowledged by the peer, before `send` waits: 1 MiB, the size of SCTP's
/// receive window, so a fast sender does not fill memory.
const SEND_BUFFER_LIMIT: usize = 1 << 20;

/// ICE calls a path disconnected after 5 seconds without an answer to its
/// checks, and failed 10 seconds later. A channel whose path failed is
/// closed; the delivery protocol sets up a new one.
const ICE_DISCONNECTED_TIMEOUT: Duration = Duration::from_secs(5);
const ICE_FAILED_TIMEOUT: Duration = Duration::from_secs(10);
const ICE_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(2);

/// How long the side that offered (ICE's controlling side) waits for a
/// direct path before it takes a working relayed one: 1 second instead of
/// webrtc-rs's 2, within the 3-second budget of the plan. No wait when
/// only relays may be used.
const RELAY_ACCEPTANCE_WAIT: Duration = Duration::from_secs(1);

/// What a peer connection reports, in order.
#[derive(Debug)]
pub(super) enum PeerEvent {
    /// A local candidate: the line as in SDP without `a=`, and whether it is
    /// a relay candidate.
    Candidate { line: String, relay: bool },
    /// Every local candidate was reported.
    GatheringComplete,
    /// The connection's state changed.
    State(RTCPeerConnectionState),
}

struct Handler {
    events: mpsc::UnboundedSender<PeerEvent>,
    ice_changed: Arc<Notify>,
}

#[async_trait]
impl PeerConnectionEventHandler for Handler {
    async fn on_ice_candidate(&self, event: RTCPeerConnectionIceEvent) {
        let relay = event.candidate.typ == RTCIceCandidateType::Relay;
        if let Ok(init) = event.candidate.to_json() {
            let _ = self.events.send(PeerEvent::Candidate {
                line: init.candidate,
                relay,
            });
        }
    }

    async fn on_ice_connection_state_change(&self, _: RTCIceConnectionState) {
        self.ice_changed.notify_waiters();
    }

    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            let _ = self.events.send(PeerEvent::GatheringComplete);
        }
    }

    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        let _ = self.events.send(PeerEvent::State(state));
    }
}

/// A peer connection and its data channels. Closed when dropped.
pub(super) struct Peer {
    connection: Arc<dyn PeerConnection>,
    channel: Arc<dyn DataChannel>,
    files: Arc<dyn DataChannel>,
    /// Wakes whoever waits for a path.
    ice_changed: Arc<Notify>,
    closed: AtomicBool,
}

impl Peer {
    /// A new peer connection on the interfaces of `settings`, with its data
    /// channels. It gathers nothing before [`Peer::start_offered`] or
    /// [`Peer::start_answered`], which say with what. `relay_only`: no direct
    /// path is worth waiting for.
    pub(super) async fn new(
        settings: &Settings,
        relay_only: bool,
    ) -> Result<(Arc<Self>, mpsc::UnboundedReceiver<PeerEvent>)> {
        let runtime = default_runtime().ok_or_else(|| connect_failed("no runtime for webrtc"))?;
        let (events, receiver) = mpsc::unbounded_channel();
        let ice_changed = Arc::new(Notify::new());
        let handler: Arc<dyn PeerConnectionEventHandler> = Arc::new(Handler {
            events,
            ice_changed: ice_changed.clone(),
        });
        let build = |udp_addrs: Vec<SocketAddr>| {
            PeerConnectionBuilder::new()
                .with_configuration(configuration(Vec::new(), false))
                .with_setting_engine(setting_engine(settings.loopback, relay_only))
                .with_handler(handler.clone())
                .with_runtime(runtime.clone())
                .with_udp_addrs(udp_addrs)
                .with_data_channel_send_buffer_limit(SEND_BUFFER_LIMIT)
                .build()
        };
        let unusable = || connect_failed("the peer connection could not be made");
        let connection = match build(settings.udp_addrs.clone()).await {
            Ok(connection) => connection,
            // A phone without IPv6 cannot bind the IPv6 wildcard: IPv4 alone.
            Err(_) if settings.udp_addrs.iter().any(SocketAddr::is_ipv6) => {
                let ipv4: Vec<SocketAddr> = settings.udp_addrs.iter().copied().filter(SocketAddr::is_ipv4).collect();
                if ipv4.is_empty() {
                    return Err(unusable());
                }
                build(ipv4).await.map_err(|_| unusable())?
            }
            Err(_) => return Err(unusable()),
        };
        let connection: Arc<dyn PeerConnection> = Arc::new(connection);
        let open = async |id| {
            let init = RTCDataChannelInit {
                negotiated: Some(id),
                ..Default::default()
            };
            connection.create_data_channel(CHANNEL_LABEL, Some(init)).await
        };
        let (Ok(channel), Ok(files)) = (open(CHANNEL_ID).await, open(FILES_ID).await) else {
            let _ = connection.close().await;
            return Err(connect_failed("the data channels could not be made"));
        };
        let peer = Self {
            connection,
            channel,
            files,
            ice_changed,
            closed: AtomicBool::new(false),
        };
        Ok((Arc::new(peer), receiver))
    }

    /// Creates the offer, without applying it yet: the side that offers
    /// gathers only once it has the answer ([`Peer::start_offered`]). The
    /// description has no candidates.
    pub(super) async fn offer(&self) -> Result<String> {
        let offer = self
            .connection
            .create_offer(None)
            .await
            .map_err(|_| connect_failed("the offer could not be made"))?;
        Ok(without_candidates(&offer.sdp))
    }

    /// Applies the peer's offer and creates the answer, without applying
    /// that one yet ([`Peer::start_answered`]). The description has no
    /// candidates.
    pub(super) async fn answer(&self, offer: &str) -> Result<String> {
        let unusable = || connect_failed("the offer cannot be used");
        let offer = RTCSessionDescription::offer(without_candidates(offer)).map_err(|_| unusable())?;
        self.connection
            .set_remote_description(offer)
            .await
            .map_err(|_| unusable())?;
        let answer = self
            .connection
            .create_answer(None)
            .await
            .map_err(|_| connect_failed("the answer could not be made"))?;
        Ok(without_candidates(&answer.sdp))
    }

    /// Applies the offer made earlier and the peer's answer, which starts
    /// gathering with `servers`: relay candidates only if `relay_only` (the
    /// peer may have asked for it in the answer).
    pub(super) async fn start_offered(
        &self,
        offer: &str,
        answer: &str,
        servers: Vec<IceServer>,
        relay_only: bool,
    ) -> Result<()> {
        let unusable = || connect_failed("the offer could not be applied");
        let offer = RTCSessionDescription::offer(offer.to_owned()).map_err(|_| unusable())?;
        self.start(offer, servers, relay_only).await.map_err(|_| unusable())?;
        let unusable = || connect_failed("the answer cannot be used");
        let answer = RTCSessionDescription::answer(without_candidates(answer)).map_err(|_| unusable())?;
        self.connection
            .set_remote_description(answer)
            .await
            .map_err(|_| unusable())
    }

    /// Applies the answer made earlier, which starts gathering with
    /// `servers`: relay candidates only if `relay_only`.
    pub(super) async fn start_answered(&self, answer: &str, servers: Vec<IceServer>, relay_only: bool) -> Result<()> {
        let unusable = || connect_failed("the answer could not be applied");
        let answer = RTCSessionDescription::answer(answer.to_owned()).map_err(|_| unusable())?;
        self.start(answer, servers, relay_only).await.map_err(|_| unusable())
    }

    async fn start(
        &self,
        local: RTCSessionDescription,
        servers: Vec<IceServer>,
        relay_only: bool,
    ) -> std::result::Result<(), webrtc::error::Error> {
        // Takes effect when gathering starts, which the description does.
        self.connection
            .set_configuration(configuration(servers, relay_only))
            .await?;
        self.connection.set_local_description(local).await
    }

    /// Adds a candidate of the peer, already checked with
    /// [`remote_candidate_allowed`], with the rank that it has for this side.
    /// Returns whether ICE took it.
    pub(super) async fn add_remote_candidate(&self, line: &str) -> bool {
        let init = RTCIceCandidateInit {
            candidate: ranked(line),
            sdp_mid: Some("0".to_owned()),
            sdp_mline_index: Some(0),
            ..Default::default()
        };
        self.connection.add_ice_candidate(init).await.is_ok()
    }

    /// The path ICE selected: relayed if either end of the selected pair is
    /// a relay candidate. Waits for ICE to select one, which can be after the
    /// data channels opened: the handshakes go along with the checks, and a
    /// direct path has its time to come before a relayed one is selected.
    pub(super) async fn connection_kind(&self) -> ConnectionKind {
        loop {
            let mut changed = pin!(self.ice_changed.notified());
            changed.as_mut().enable();
            if let Some(kind) = self.selected_kind().await {
                return kind;
            }
            changed.await;
        }
    }

    /// [`Peer::connection_kind`], or `None` while nothing is selected.
    ///
    /// Read from the ICE transport, not from the statistics: in webrtc-rs
    /// 0.21.4 a candidate pair's statistics name its candidates by their
    /// bare ids, but the candidates' own entries carry a prefix, so they are
    /// never found.
    async fn selected_kind(&self) -> Option<ConnectionKind> {
        let ice = self.connection.sctp().await?.transport().ice_transport();
        let pair = ice.get_selected_candidate_pair().await.ok()??;
        let signaled = ice.get_remote_candidates().await.unwrap_or_default();
        Some(kind_of(pair.local(), pair.remote(), &signaled))
    }

    /// The data channel for the messages.
    pub(super) fn channel(&self) -> &Arc<dyn DataChannel> {
        &self.channel
    }

    /// The one for files.
    pub(super) fn files(&self) -> &Arc<dyn DataChannel> {
        &self.files
    }

    /// Closes the data channels and the connection, which frees its sockets
    /// and relay allocations. The peer sees the channel close.
    pub(super) async fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.channel.close().await;
        let _ = self.connection.close().await;
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        // A connection dropped without `close` keeps its driver, sockets and
        // relay allocations; close it in the background.
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let (channel, connection) = (self.channel.clone(), self.connection.clone());
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = channel.close().await;
                let _ = connection.close().await;
            });
        }
    }
}

fn setting_engine(loopback: bool, relay_only: bool) -> SettingEngine {
    let relay_wait = if relay_only {
        Duration::ZERO
    } else {
        RELAY_ACCEPTANCE_WAIT
    };
    SettingEngineBuilder::new()
        .with_multicast_dns_mode(MulticastDnsMode::Disabled)
        .with_include_loopback_candidate(loopback)
        .with_ice_timeouts(
            Some(ICE_DISCONNECTED_TIMEOUT),
            Some(ICE_FAILED_TIMEOUT),
            Some(ICE_KEEPALIVE_INTERVAL),
        )
        .with_relay_acceptance_min_wait(Some(relay_wait))
        // The handshake of DTLS goes along with the checks of ICE, and that of
        // SCTP with the descriptions. That saves round trips, and packets: one
        // that is lost takes a second or more to come again. With a peer that
        // does not say that it can do this, one comes after the other.
        .with_ice_sped(IceSpedMode::Negotiated)
        .with_sctp_snap(SctpSnapMode::Enabled)
        // What waits on the channel for files does not hold up a message.
        .with_sctp_weighted_fair_queueing(true)
        // Nothing comes after the last message that would tell of its loss, so
        // it goes again by time, and not only after the second that SCTP waits
        // at least.
        .with_sctp_rack_tlp(true)
        .build()
}

fn configuration(servers: Vec<IceServer>, relay_only: bool) -> RTCConfiguration {
    let policy = if relay_only {
        RTCIceTransportPolicy::Relay
    } else {
        RTCIceTransportPolicy::All
    };
    let servers = servers.into_iter().map(|server| RTCIceServer {
        urls: server.urls,
        username: server.username,
        credential: server.credential,
    });
    RTCConfigurationBuilder::new()
        .with_ice_servers(servers.collect())
        .with_ice_transport_policy(policy)
        .build()
}

/// The servers webrtc-rs can parse; a peer connection with any other fails
/// to build. TURN servers need a user name and a password.
pub(super) fn usable_servers(servers: Vec<IceServer>) -> Vec<IceServer> {
    servers
        .into_iter()
        .filter(|server| {
            !server.urls.is_empty()
                && RTCIceServer {
                    urls: server.urls.clone(),
                    username: server.username.clone(),
                    credential: server.credential.clone(),
                }
                .urls()
                .is_ok()
        })
        .collect()
}

/// Whether any of `servers` is a TURN server webrtc-rs uses: `turn:` over
/// UDP or TCP. It skips `turns:`.
pub(super) fn has_relay(servers: &[IceServer]) -> bool {
    servers.iter().any(|server| {
        server
            .urls
            .iter()
            .any(|url| url.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("turn:")))
    })
}

/// The path of a selected pair of candidates, `local` of this device and
/// `remote` of the peer: relayed if either end is a relay candidate.
///
/// ICE learns a candidate from a check that arrives before the peer's
/// candidate came by signaling (peer reflexive). When the signaled one
/// arrives later, webrtc-rs adds it as another candidate, since the types
/// differ, and a pair already selected keeps the learned one; a peer's
/// relay then looks like a direct address. So a peer reflexive remote end
/// with the address and port of one of the peer's relay candidates in
/// `signaled` is a relay too.
pub(super) fn kind_of(
    local: &RTCIceCandidate,
    remote: &RTCIceCandidate,
    signaled: &[RTCIceCandidate],
) -> ConnectionKind {
    let is_relay = |candidate: &RTCIceCandidate| candidate.typ == RTCIceCandidateType::Relay;
    let remote_is_relay = is_relay(remote)
        || (remote.typ == RTCIceCandidateType::Prflx
            && signaled.iter().any(|candidate| {
                is_relay(candidate) && candidate.address == remote.address && candidate.port == remote.port
            }));
    if is_relay(local) || remote_is_relay {
        ConnectionKind::Relayed
    } else {
        ConnectionKind::Direct
    }
}

/// A candidate line of this device without the address it was gathered
/// from. A relay candidate names the host or reflexive address of this
/// device as its related address, which a peer that may see relay
/// addresses only must not learn. The related address becomes `0.0.0.0` or
/// `::`, port 9, as webrtc-rs and JSEP do when gathering relays only.
pub(super) fn hiding_related_address(line: &str) -> String {
    let mut fields: Vec<&str> = line.split(' ').collect();
    let unspecified = if fields.get(4).is_some_and(|address| address.contains(':')) {
        "::"
    } else {
        "0.0.0.0"
    };
    for i in 1..fields.len() {
        match fields[i - 1] {
            "raddr" => fields[i] = unspecified,
            "rport" => fields[i] = "9",
            _ => {}
        }
    }
    fields.join(" ")
}

/// A candidate line of the peer with the priority that its type has for this
/// side, whatever the peer says.
///
/// The first check from a relay of the peer can be here before the signal
/// that names the relay. ICE takes that for a peer reflexive address then,
/// and RFC 8445 puts those before the server reflexive ones: the channel
/// would go through the relay though the phones reach each other. So an
/// address that the peer knows from a server comes before one that nobody
/// has named yet. Only the side that offered selects a path, and the other
/// one follows, so the two need not agree on this.
pub(super) fn ranked(line: &str) -> String {
    let mut fields: Vec<&str> = line.split_ascii_whitespace().collect();
    let preference: u32 = match fields.get(7) {
        Some(&"host") => 126,
        Some(&"srflx") => 120,
        Some(&"prflx") => 110,
        _ => 0,
    };
    let given = fields.get(3).and_then(|priority| priority.parse::<u32>().ok());
    let priority = given.map(|given| (preference << 24 | given & 0x00FF_FFFF).to_string());
    if let Some(priority) = &priority {
        fields[3] = priority;
    }
    fields.join(" ")
}

/// The description without candidate lines: candidates travel in their own
/// signals, and only after the peer agreed.
pub(super) fn without_candidates(sdp: &str) -> String {
    sdp.split_inclusive('\n')
        .filter(|line| {
            let line = line.trim_end_matches(['\r', '\n']);
            !line.starts_with("a=candidate:") && line != "a=end-of-candidates"
        })
        .collect()
}

/// The certificate fingerprint of a description: it must have exactly one
/// `a=fingerprint` attribute, with SHA-256, at session or media level.
pub(super) fn fingerprint(sdp: &str) -> Option<Fingerprint> {
    let mut found = None;
    for line in sdp.lines() {
        if let Some(value) = line.strip_prefix("a=fingerprint:") {
            if found.is_some() {
                return None;
            }
            found = Some(Fingerprint::from_sdp(value)?);
        }
    }
    found
}

/// Whether a candidate line from the peer may be used: a UDP candidate of
/// component 1 of a known type, whose address is an IP address
/// [`local_address_allowed`] accepts (unicast, no zone, port not 0, not
/// loopback or link-local IPv6). Host names (multicast DNS) and TCP
/// candidates are not used. `loopback` also allows loopback addresses, for
/// tests.
pub(super) fn remote_candidate_allowed(line: &str, loopback: bool) -> bool {
    if line.len() > MAX_CANDIDATE_CHARS {
        return false;
    }
    let Some(rest) = line.strip_prefix("candidate:") else {
        return false;
    };
    let fields: Vec<&str> = rest.split_ascii_whitespace().take(8).collect();
    let [_foundation, component, transport, _priority, address, port, typ, kind] = fields[..] else {
        return false;
    };
    if component != "1"
        || !transport.eq_ignore_ascii_case("udp")
        || typ != "typ"
        || !matches!(kind, "host" | "srflx" | "prflx" | "relay")
    {
        return false;
    }
    let (Ok(ip), Ok(port)) = (address.parse::<IpAddr>(), port.parse::<u16>()) else {
        return false;
    };
    let address = SocketAddr::new(ip, port);
    local_address_allowed(&address) || (loopback && ip.is_loopback() && port != 0)
}
