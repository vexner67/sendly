use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::Router;
use hyper::Request as HyperRequest;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder as ConnectionBuilder;
use hyper_util::service::TowerToHyperService;
use sendly_backend::app::{self, Service, Vault};
use sendly_backend::config::Config;
use sendly_backend::cryptobox::{self, Vault as CryptoVault};
use sendly_backend::domain::Repository;
use sendly_backend::httpapi::{Api, Logger};
use sendly_backend::storage::Disk;
use sendly_backend::web;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::signal::unix::{signal, SignalKind};
use tokio::task::JoinSet;
use tokio::time::{interval_at, Instant};
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(15);
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HEADER_BYTES: usize = 16 * 1024;

fn main() {
    let logger = Logger::stdout();
    if let Err(error) = run(logger.clone()) {
        logger.error("service stopped", json!({ "error": error }));
        std::process::exit(1);
    }
}

fn run(logger: Logger) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(run_async(logger))
}

async fn run_async(logger: Logger) -> Result<(), String> {
    let config = Config::load().map_err(|error| error.to_string())?;
    let vault = build_vault(&config)?;
    let disk = Arc::new(
        Disk::new(&config.data_dir, config.quota, config.max_files)
            .map_err(|error| error.to_string())?,
    );
    bind_legacy_identity(&disk, &config)?;
    let service = build_service(&disk, vault, config.app)?;
    service.cleanup().map_err(|error| error.to_string())?;
    let api = Api::new(
        service.clone(),
        &config.public_url,
        logger.clone(),
        config.trusted_proxies.clone(),
    );
    let router = web::new(api.router(), config.public_url.is_secure());
    let listener = TcpListener::bind(&config.addr)
        .await
        .map_err(|error| format!("listen {}: {error}", config.addr))?;
    logger.info("listening", json!({ "address": config.addr }));
    serve(listener, router, service, logger).await
}

fn build_vault(config: &Config) -> Result<Option<Arc<dyn Vault>>, String> {
    match &config.master_key {
        Some(key) => {
            let vault = CryptoVault::new(key.as_slice()).map_err(|error| error.to_string())?;
            Ok(Some(Arc::new(vault)))
        }
        None => Ok(None),
    }
}

fn bind_legacy_identity(disk: &Disk, config: &Config) -> Result<(), String> {
    if !disk.has_legacy_files() {
        return Ok(());
    }
    let Some(key) = config.master_key.as_ref() else {
        return Err(
            "existing server-encrypted files require their original SENDLY_MASTER_KEY".to_string(),
        );
    };
    let fingerprint = Sha256::digest(key.as_slice());
    disk.bind_identity(&fingerprint)
        .map_err(|error| error.to_string())
}

fn build_service(
    disk: &Arc<Disk>,
    vault: Option<Arc<dyn Vault>>,
    config: app::Config,
) -> Result<Arc<Service>, String> {
    let temp_disk = disk.clone();
    let temp: app::TempFactory = Arc::new(move || temp_disk.temp());
    let repo: Arc<dyn Repository> = disk.clone();
    let service = Service::new(repo, vault, temp, Arc::new(cryptobox::id), config)
        .map_err(|error| error.to_string())?;
    Ok(Arc::new(service))
}

async fn serve(
    listener: TcpListener,
    router: Router,
    service: Arc<Service>,
    logger: Logger,
) -> Result<(), String> {
    let shutdown = CancellationToken::new();
    let mut connections = JoinSet::new();
    let mut terminate = signal(SignalKind::terminate()).map_err(|error| error.to_string())?;
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    let mut ticker = interval_at(Instant::now() + CLEANUP_INTERVAL, CLEANUP_INTERVAL);
    loop {
        tokio::select! {
            signal = &mut ctrl_c => {
                if let Err(error) = signal {
                    logger.error("shutdown signal failed", json!({"error": error.to_string()}));
                }
                break;
            }
            _ = terminate.recv() => break,
            _ = ticker.tick() => {
                if let Err(error) = service.cleanup() {
                    logger.error("expiry cleanup failed", json!({"error": error.to_string()}));
                }
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, peer)) => {
                        spawn_connection(&mut connections, stream, peer, &router, &shutdown)
                    }
                    Err(error) => {
                        shutdown.cancel();
                        drain_connections(&mut connections).await;
                        return Err(format!("accept failed: {error}"));
                    }
                }
            }
            joined = connections.join_next(), if !connections.is_empty() => {
                if let Some(Err(error)) = joined {
                    if error.is_panic() {
                        logger.error("connection task panic", json!({}));
                    }
                }
            }
        }
    }
    shutdown.cancel();
    drain_connections(&mut connections).await;
    Ok(())
}

async fn drain_connections(connections: &mut JoinSet<()>) {
    let finished = tokio::time::timeout(SHUTDOWN_TIMEOUT, async {
        while connections.join_next().await.is_some() {}
    })
    .await;
    if finished.is_err() {
        connections.abort_all();
        while connections.join_next().await.is_some() {}
    }
}

fn spawn_connection(
    connections: &mut JoinSet<()>,
    stream: TcpStream,
    peer: SocketAddr,
    router: &Router,
    shutdown: &CancellationToken,
) {
    let router = router.clone();
    let token = shutdown.child_token();
    connections.spawn(async move {
        serve_connection(stream, peer, router, token).await;
    });
}

async fn serve_connection(
    stream: TcpStream,
    peer: SocketAddr,
    router: Router,
    shutdown: CancellationToken,
) {
    let service = tower::service_fn(move |mut request: HyperRequest<hyper::body::Incoming>| {
        request.extensions_mut().insert(ConnectInfo(peer));
        let router = router.clone();
        async move {
            let request = request.map(Body::new);
            router.oneshot(request).await
        }
    });
    let mut builder = ConnectionBuilder::new(TokioExecutor::new()).http1_only();
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_READ_TIMEOUT)
        .max_buf_size(MAX_HEADER_BYTES);
    let connection =
        builder.serve_connection(TokioIo::new(stream), TowerToHyperService::new(service));
    tokio::pin!(connection);
    tokio::select! {
        _ = connection.as_mut() => {}
        _ = shutdown.cancelled() => {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
    }
}
