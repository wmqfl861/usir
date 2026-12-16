// SPDX-License-Identifier: AGPL-3.0-only

//! `usir-directory [--config PATH]`: runs the directory. The configuration
//! path can also come from USIR_DIRECTORY_CONFIG.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use tokio::sync::watch;
use tracing_subscriber::EnvFilter;
use url::Url;

use usir_directory::api::{self, AppState};
use usir_directory::clock::{Clock, SystemClock};
use usir_directory::config::Config;
use usir_directory::discovery::{Discovery, HttpsWellKnown};
use usir_directory::fetch::ListingFetcher;
use usir_directory::net::{HickoryDns, HttpFetcher};
use usir_directory::store::Store;
use usir_directory::worker::Worker;

const DEFAULT_CONFIG: &str = "/etc/usir-directory/config.toml";

fn config_path() -> Result<PathBuf, String> {
    let mut args = std::env::args().skip(1);
    let mut path = std::env::var_os("USIR_DIRECTORY_CONFIG").map(PathBuf::from);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" | "-c" => path = Some(args.next().ok_or("--config needs a path")?.into()),
            "--version" => {
                println!("usir-directory {}", usir_directory::VERSION);
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("usage: usir-directory [--config PATH]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(path.unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG)))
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

    let dns = Arc::new(HickoryDns::from_system()?);
    let fetcher = HttpFetcher::new(&config.fetch, dns)?;
    let mut static_hosts = BTreeMap::new();
    for (name, base) in &config.fetch.static_hosts {
        static_hosts.insert(name.clone(), Url::parse(base)?);
    }
    let well_known = Arc::new(HttpsWellKnown(fetcher.clone()));
    let discovery = Arc::new(Discovery::new(
        fetcher,
        well_known,
        static_hosts,
        Arc::clone(&clock),
    ));
    let source = Arc::new(ListingFetcher::new(discovery, Arc::clone(&clock)));
    let worker = Worker::new(
        store.clone(),
        source,
        Arc::clone(&clock),
        config.recheck.clone(),
    );

    let (stop, stopped) = watch::channel(false);
    let background = tokio::spawn(worker.clone().run(stopped));

    let state = AppState::new(&config, store, worker, clock);
    let app = api::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(config.server.listen).await?;
    tracing::info!(listen = %config.server.listen, version = usir_directory::VERSION, "directory started");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    let _ = stop.send(true);
    let _ = background.await;
    tracing::info!("directory stopped");
    Ok(())
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("USIR_DIRECTORY_LOG")
                .unwrap_or_else(|_| EnvFilter::new(usir_directory::DEFAULT_LOG_FILTER)),
        )
        .init();
    let config = match config_path()
        .map_err(|e| e.to_string())
        .and_then(|p| Config::load(&p).map_err(|e| e.to_string()))
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("usir-directory: {e}");
            return ExitCode::from(2);
        }
    };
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
