// SPDX-License-Identifier: AGPL-3.0-only

//! `usir-directory [--config PATH] [--health | --probe SERVER]`: runs the directory, or
//! with `--health` asks the running one whether it is healthy. `--probe` asks a server
//! what the first pull of a community asks it, without the database. The configuration
//! path can also come from USIR_DIRECTORY_CONFIG.

use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;
use url::Url;

use usir_directory::api::{self, AppState};
use usir_directory::clock::{Clock, SystemClock};
use usir_directory::config::Config;
use usir_directory::discovery::{Discovery, HttpsWellKnown};
use usir_directory::fetch::{ListingFetcher, ServerCheck};
use usir_directory::ids;
use usir_directory::net::{HickoryDns, HttpFetcher};
use usir_directory::reports::{self, Inbox, ReportFetcher};
use usir_directory::store::Store;
use usir_directory::worker::Worker;

const DEFAULT_CONFIG: &str = "/etc/usir-directory/config.toml";
const USAGE: &str = "usage: usir-directory [--config PATH] [--health | --probe SERVER]";
const HEALTH_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Mode {
    Serve,
    Health,
    Probe(String),
}

fn parse_args() -> Result<(PathBuf, Mode), String> {
    let mut args = std::env::args().skip(1);
    let mut path = std::env::var_os("USIR_DIRECTORY_CONFIG").map(PathBuf::from);
    let mut mode = Mode::Serve;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" | "-c" => path = Some(args.next().ok_or("--config needs a path")?.into()),
            "--health" => mode = Mode::Health,
            "--probe" => mode = Mode::Probe(args.next().ok_or("--probe needs a server name")?),
            "--version" => {
                println!("usir-directory {}", usir_directory::VERSION);
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok((path.unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG)), mode))
}

/// Where `--health` connects: the listen address, with an unspecified IP
/// (`0.0.0.0` in a container) replaced by the loopback address.
fn health_address(listen: SocketAddr) -> SocketAddr {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, listen.port())
}

/// `--health`, for container health checks (the runtime image has no shell and
/// no curl): GET /health on the service's own address, healthy on a 200, which
/// the service gives while it reaches its database.
async fn check_health(addr: SocketAddr) -> Result<(), String> {
    let exchange = async {
        let mut stream = TcpStream::connect(addr).await?;
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut status = [0u8; 12];
        stream.read_exact(&mut status).await?;
        Ok::<_, std::io::Error>(status)
    };
    match tokio::time::timeout(HEALTH_TIMEOUT, exchange).await {
        Ok(Ok(status)) if &status == b"HTTP/1.1 200" => Ok(()),
        Ok(Ok(status)) => Err(format!(
            "unhealthy: {}",
            String::from_utf8_lossy(&status[9..]).trim()
        )),
        Ok(Err(e)) => Err(format!("cannot reach {addr}: {e}")),
        Err(_) => Err(format!("no answer from {addr} within {HEALTH_TIMEOUT:?}")),
    }
}

/// How the directory finds servers and reaches them.
fn discovery(
    config: &Config,
    clock: &Arc<dyn Clock>,
) -> Result<Arc<Discovery>, Box<dyn std::error::Error>> {
    let dns = Arc::new(HickoryDns::from_system()?);
    let fetcher = HttpFetcher::new(&config.fetch, dns)?;
    let mut static_hosts = BTreeMap::new();
    for (name, base) in &config.fetch.static_hosts {
        static_hosts.insert(name.clone(), Url::parse(base)?);
    }
    let well_known = Arc::new(HttpsWellKnown(fetcher.clone()));
    let discovery = Discovery::new(fetcher, well_known, static_hosts, Arc::clone(clock))
        .with_own_server(config.fetch.own_server.clone());
    Ok(Arc::new(discovery))
}

/// `--probe`, for the installer's self-check and for finding out why the communities of
/// a server do not get in: whether this directory reaches the server and takes it for a
/// U社 server. The answer is what a first pull would get.
async fn probe(config: &Config, server_name: &str) -> Result<(), String> {
    if !ids::is_server_name(server_name) {
        return Err(format!("{server_name} is not a server name"));
    }
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let discovery = discovery(config, &clock).map_err(|e| e.to_string())?;
    let fetcher = ListingFetcher::new(discovery, clock);
    let limit = Duration::from_millis(config.recheck.pull_timeout_ms.unsigned_abs());
    match tokio::time::timeout(limit, fetcher.check(server_name)).await {
        Ok(ServerCheck::ServesListings) => Ok(()),
        Ok(ServerCheck::NotUsirServer) => Err(format!(
            "{server_name} answers, but not as a U社 server that serves listings"
        )),
        Ok(ServerCheck::Unreachable(reason)) => {
            Err(format!("{server_name} cannot be reached: {reason}"))
        }
        Err(_) => Err(format!("{server_name} cannot be reached: timeout")),
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

async fn run(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = Store::connect(&config.database.url, config.database.max_connections).await?;
    store.migrate(clock.now_ms()).await?;
    if store.logs_values().await? {
        tracing::warn!(
            "the database's own log can take names and reported messages: \
             set log_error_verbosity to terse there"
        );
    }

    let discovery = discovery(&config, &clock)?;
    let pickups = Arc::new(ReportFetcher::new(
        Arc::clone(&discovery),
        config.reports.max_copy_bytes,
    ));
    let inbox = Inbox::new(store.clone(), pickups, Arc::clone(&clock), &config.reports);
    let source = Arc::new(ListingFetcher::new(discovery, Arc::clone(&clock)));
    let worker = Worker::new(
        store.clone(),
        source,
        Arc::clone(&clock),
        config.recheck.clone(),
    );

    let (stop, stopped) = watch::channel(false);
    let background = tokio::spawn(worker.clone().run(stopped.clone()));
    let pickups = tokio::spawn(inbox.clone().run(stopped.clone()));
    let purge = tokio::spawn(reports::purge_resolved(
        store.clone(),
        Arc::clone(&clock),
        config.reports.resolved_keep_days,
        stopped,
    ));

    let state = AppState::new(&config, store, worker, inbox, clock);
    let app = api::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(config.server.listen).await?;
    tracing::info!(listen = %config.server.listen, version = usir_directory::VERSION, "directory started");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    let _ = stop.send(true);
    let _ = background.await;
    let _ = pickups.await;
    let _ = purge.await;
    tracing::info!("directory stopped");
    Ok(())
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        // Colours only on a terminal, not in container and service logs.
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(
            EnvFilter::try_from_env("USIR_DIRECTORY_LOG")
                .unwrap_or_else(|_| EnvFilter::new(usir_directory::DEFAULT_LOG_FILTER)),
        )
        .init();
    let (config, mode) = match parse_args().and_then(|(p, mode)| {
        Config::load(&p)
            .map(|c| (c, mode))
            .map_err(|e| e.to_string())
    }) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("usir-directory: {e}");
            return ExitCode::from(2);
        }
    };
    if mode != Mode::Serve {
        let checked = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("cannot start the runtime: {e}"))
            .and_then(|runtime| {
                runtime.block_on(async {
                    match &mode {
                        Mode::Probe(server_name) => probe(&config, server_name).await,
                        _ => check_health(health_address(config.server.listen)).await,
                    }
                })
            });
        return match checked {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("usir-directory: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("usir-directory: cannot start the runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "directory failed");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio::task::JoinHandle;

    /// A server that answers one request with `reply` and returns the request.
    async fn answering(reply: &'static [u8]) -> (SocketAddr, JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        let served = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut request = vec![0u8; 1024];
            let n = stream.read(&mut request).await.expect("read");
            request.truncate(n);
            if !reply.is_empty() {
                stream.write_all(reply).await.expect("write");
            } else {
                // Never answer.
                std::future::pending::<()>().await;
            }
            request
        });
        (addr, served)
    }

    #[tokio::test]
    async fn healthy_on_200() {
        let (addr, served) =
            answering(b"HTTP/1.1 200 OK\r\ncontent-length: 7\r\n\r\n{\"v\":1}").await;
        assert_eq!(check_health(addr).await, Ok(()));
        let request = served.await.expect("served");
        assert!(request.starts_with(b"GET /health HTTP/1.1\r\n"));
    }

    #[tokio::test]
    async fn unhealthy_on_other_status() {
        let (addr, _served) = answering(b"HTTP/1.1 503 Service Unavailable\r\n\r\n").await;
        let error = check_health(addr).await.expect_err("503 is unhealthy");
        assert_eq!(error, "unhealthy: 503");
    }

    #[tokio::test]
    async fn unhealthy_on_a_short_answer() {
        let (addr, _served) = answering(b"HTTP/1.0").await;
        let error = check_health(addr)
            .await
            .expect_err("a short answer is unhealthy");
        assert!(error.starts_with("cannot reach"), "{error}");
    }

    #[tokio::test]
    async fn unhealthy_when_nothing_listens() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        drop(listener);
        let error = check_health(addr).await.expect_err("nothing listens");
        assert!(error.starts_with("cannot reach 127.0.0.1:"), "{error}");
    }

    #[tokio::test(start_paused = true)]
    async fn unhealthy_when_no_answer_comes() {
        let (addr, _served) = answering(b"").await;
        let error = check_health(addr).await.expect_err("no answer");
        assert!(error.starts_with("no answer from"), "{error}");
    }

    /// What `--probe` says of `hs1.example`, whose requests go to `addr`.
    async fn probed(addr: SocketAddr) -> Result<(), String> {
        let config = Config::from_toml(&format!(
            "[database]\nurl = \"postgres://nobody@nowhere.example/none\"\n\
             [fetch]\nallow_private_addresses = true\n\
             [fetch.static_hosts]\n\"hs1.example\" = \"http://{addr}\"\n"
        ))
        .expect("configuration");
        probe(&config, "hs1.example").await
    }

    #[tokio::test]
    async fn probing_a_server() {
        let (addr, served) = answering(
            b"HTTP/1.1 200 OK\r\ncontent-length: 55\r\n\r\n\
              {\"v\":1,\"module_version\":\"0.1.0\",\"features\":[\"listing\"]}",
        )
        .await;
        assert_eq!(probed(addr).await, Ok(()));
        let request = served.await.expect("served");
        assert!(request.starts_with(b"GET /_usir/public/v1/version HTTP/1.1\r\n"));

        let (addr, _served) =
            answering(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n").await;
        let error = probed(addr).await.expect_err("another program");
        assert!(
            error.starts_with("hs1.example answers, but not as"),
            "{error}"
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("address");
        drop(listener);
        let error = probed(addr).await.expect_err("nothing listens");
        assert_eq!(error, "hs1.example cannot be reached: connect_failed");

        let config = Config::from_toml("[database]\nurl = \"postgres://x\"\n").expect("config");
        let error = probe(&config, "HS1.example").await.expect_err("capitals");
        assert_eq!(error, "HS1.example is not a server name");
    }

    #[test]
    fn health_address_uses_loopback_for_unspecified() {
        let at = |s: &str| s.parse::<SocketAddr>().expect("address");
        assert_eq!(health_address(at("0.0.0.0:8090")), at("127.0.0.1:8090"));
        assert_eq!(health_address(at("[::]:8090")), at("[::1]:8090"));
        assert_eq!(
            health_address(at("10.231.0.40:8090")),
            at("10.231.0.40:8090")
        );
    }
}
