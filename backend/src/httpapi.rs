//! Axum transport adapter for the versioned JSON/free-form HTTP API.
//!
//! Handlers are intentionally thin: validation and status mapping live here,
//! while blocking filesystem and cryptographic work runs through
//! `spawn_blocking` with a cancellation flag tied to the request future's
//! lifetime. Every response receives the API CSP and `Cache-Control: no-store`;
//! the web wrapper adds the shared outer security headers.

use std::any::Any;
use std::collections::HashMap;
use std::convert::Infallible;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode};
use axum::Router;
use futures_util::{FutureExt as _, StreamExt as _};
use serde_json::{json, Map, Value};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::app::{
    Access, Created, Download, Service, Upload, CIPHERTEXT_OVERHEAD, CLIENT_ENCRYPTION,
    MAX_PASSWORD_CHARACTERS,
};
use crate::config::{IpPrefix, PublicUrl};
use crate::domain::{Cancel, DomainError, Error as CoreError, FileInfo, Result as CoreResult};

/// API response content security policy.
pub const API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; sandbox";

const RATE_LIMIT_ENTRIES: usize = 10_000;
const RATE_WINDOW: Duration = Duration::from_secs(60);
const GENERAL_RATE_LIMIT: u32 = 120;
const UPLOAD_RATE_LIMIT: u32 = 10;
const UNLOCK_RATE_LIMIT: u32 = 10;
const RECOVERY_RATE_LIMIT: u32 = 10;
const UNLOCK_BODY_LIMIT: usize = 1024;
const DOWNLOAD_CHUNK_SIZE: usize = 64 * 1024;
const DOWNLOAD_CHANNEL_DEPTH: usize = 4;

/// Log sink emitting one JSON object per line.
#[derive(Clone)]
pub struct Logger {
    sink: LogSink,
}

#[derive(Clone)]
enum LogSink {
    Stdout,
    Discard,
    Buffer(Arc<Mutex<Vec<u8>>>),
}

impl Logger {
    /// Creates a logger writing JSON lines to stdout.
    pub fn stdout() -> Self {
        Self {
            sink: LogSink::Stdout,
        }
    }

    /// Creates a logger that discards all records, intended for tests.
    pub fn silent() -> Self {
        Self {
            sink: LogSink::Discard,
        }
    }

    /// Creates a logger writing into an in-memory buffer and returns the buffer.
    pub fn buffer() -> (Self, Arc<Mutex<Vec<u8>>>) {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                sink: LogSink::Buffer(buffer.clone()),
            },
            buffer,
        )
    }

    /// Writes an INFO record.
    pub fn info(&self, message: &str, fields: Value) {
        self.write("INFO", message, fields);
    }

    /// Writes an ERROR record.
    pub fn error(&self, message: &str, fields: Value) {
        self.write("ERROR", message, fields);
    }

    /// Writes a DEBUG record.
    pub fn debug(&self, message: &str, fields: Value) {
        self.write("DEBUG", message, fields);
    }

    fn write(&self, level: &str, message: &str, fields: Value) {
        if matches!(self.sink, LogSink::Discard) {
            return;
        }
        let mut object = Map::new();
        let timestamp = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .unwrap_or_default();
        object.insert("time".to_string(), Value::String(timestamp));
        object.insert("level".to_string(), Value::String(level.to_string()));
        object.insert("msg".to_string(), Value::String(message.to_string()));
        if let Value::Object(extra) = fields {
            for (key, value) in extra {
                object.insert(key, value);
            }
        }
        let mut line = Value::Object(object).to_string();
        line.push('\n');
        self.emit(line.as_bytes());
    }

    fn emit(&self, bytes: &[u8]) {
        match &self.sink {
            LogSink::Stdout => {
                let mut stdout = io::stdout().lock();
                let _ = stdout.write_all(bytes);
                let _ = stdout.flush();
            }
            LogSink::Buffer(buffer) => {
                let mut guard = buffer.lock().unwrap_or_else(|poison| poison.into_inner());
                guard.extend_from_slice(bytes);
            }
            LogSink::Discard => {}
        }
    }
}

/// Injectable clock for [`RateLimiter`], returning a monotonic-ish duration.
pub type RateClock = Arc<dyn Fn() -> Duration + Send + Sync>;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    count: u32,
    until: Duration,
}

#[derive(Debug)]
struct LimiterState {
    entries: HashMap<String, Bucket>,
    next_sweep: Duration,
}

/// Fixed one-minute bucket rate limiter with a 10,000-key cap.
pub struct RateLimiter {
    state: Mutex<LimiterState>,
    clock: RateClock,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    /// Creates a limiter using a monotonic instant clock.
    pub fn new() -> Self {
        let origin = Instant::now();
        Self::with_clock(Arc::new(move || origin.elapsed()))
    }

    /// Creates a limiter with a custom clock for deterministic tests.
    pub fn with_clock(clock: RateClock) -> Self {
        Self {
            state: Mutex::new(LimiterState {
                entries: HashMap::new(),
                next_sweep: Duration::ZERO,
            }),
            clock,
        }
    }

    /// Returns whether `key` may perform one more operation within `max` per minute.
    pub fn allow(&self, key: &str, max: u32) -> bool {
        let now = (self.clock)();
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let state = &mut *guard;
        if now >= state.next_sweep {
            state.entries.retain(|_, bucket| now < bucket.until);
            state.next_sweep = now + RATE_WINDOW;
        }
        let existing = state.entries.get(key).copied();
        let (mut count, until) = match existing {
            Some(bucket) if now < bucket.until => (bucket.count, bucket.until),
            Some(_) => (0, now + RATE_WINDOW),
            None if state.entries.len() >= RATE_LIMIT_ENTRIES => return false,
            None => (0, now + RATE_WINDOW),
        };
        if count >= max {
            return false;
        }
        count += 1;
        state
            .entries
            .insert(key.to_string(), Bucket { count, until });
        true
    }

    /// Returns the number of tracked keys.
    pub fn len(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .entries
            .len()
    }

    /// Returns whether no keys are tracked.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn parse_remote_ip(remote: &str) -> Option<IpAddr> {
    let host = split_host_port(remote).unwrap_or(remote);
    let parsed = host.parse::<IpAddr>().ok()?;
    Some(unmap_ip(parsed))
}

fn split_host_port(remote: &str) -> Option<&str> {
    if let Some(rest) = remote.strip_prefix('[') {
        let close = rest.find(']')?;
        let after = &rest[close + 1..];
        after.strip_prefix(':')?;
        return Some(&rest[..close]);
    }
    let mut colons = remote.match_indices(':');
    let first = colons.next()?;
    if colons.next().is_some() {
        return None;
    }
    Some(&remote[..first.0])
}

fn unmap_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(mapped) => IpAddr::V4(mapped),
            None => IpAddr::V6(address),
        },
        IpAddr::V4(address) => IpAddr::V4(address),
    }
}

fn is_trusted(ip: IpAddr, trusted: &[IpPrefix]) -> bool {
    trusted.iter().any(|prefix| prefix.contains(ip))
}

fn normalize_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(address) => address.to_string(),
        IpAddr::V6(address) => {
            let masked = Ipv6Addr::from(u128::from(address) & (u128::MAX << 64));
            format!("{masked}/64")
        }
    }
}

fn forwarded_chain(headers: &[String]) -> Option<Vec<IpAddr>> {
    let mut chain = Vec::new();
    for header in headers {
        for part in header.split(',') {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            let parsed = token.parse::<IpAddr>().ok()?;
            chain.push(unmap_ip(parsed));
        }
    }
    Some(chain)
}

/// Derives the normalized client identity matching the Go proxy-aware algorithm.
pub fn client_ip_from(remote: &str, forwarded: &[String], trusted: &[IpPrefix]) -> String {
    let Some(peer) = parse_remote_ip(remote) else {
        return "unknown".to_string();
    };
    if !is_trusted(peer, trusted) {
        return normalize_ip(peer);
    }
    let Some(chain) = forwarded_chain(forwarded) else {
        return normalize_ip(peer);
    };
    if chain.is_empty() {
        return normalize_ip(peer);
    }
    let chosen = chain
        .iter()
        .rev()
        .find(|candidate| !is_trusted(**candidate, trusted))
        .copied()
        .unwrap_or(chain[0]);
    normalize_ip(chosen)
}

/// Returns the configured trusted-proxy list to the adapter state.
#[derive(Clone)]
pub struct Api {
    inner: Arc<ApiInner>,
}

struct ApiInner {
    service: Arc<Service>,
    base_url: String,
    origin: String,
    logger: Logger,
    limiter: Arc<RateLimiter>,
    trusted_proxies: Vec<IpPrefix>,
}

impl Api {
    /// Builds an API adapter for a validated public URL and trusted proxies.
    pub fn new(
        service: Arc<Service>,
        public_url: &PublicUrl,
        logger: Logger,
        trusted_proxies: Vec<IpPrefix>,
    ) -> Self {
        Self {
            inner: Arc::new(ApiInner {
                service,
                base_url: public_url.base_url.clone(),
                origin: public_url.origin.clone(),
                logger,
                limiter: Arc::new(RateLimiter::new()),
                trusted_proxies,
            }),
        }
    }

    /// Replaces the rate limiter, primarily for deterministic tests.
    pub fn with_limiter(mut self, limiter: Arc<RateLimiter>) -> Self {
        Arc::get_mut(&mut self.inner)
            .expect("api adapter has no clones yet")
            .limiter = limiter;
        self
    }

    /// Builds the axum router handling API and health paths.
    pub fn router(&self) -> Router {
        let inner = self.inner.clone();
        Router::new().fallback(move |request: Request<Body>| {
            let inner = inner.clone();
            async move { handle_request(inner, request).await }
        })
    }
}

async fn handle_request(inner: Arc<ApiInner>, request: Request<Body>) -> Response<Body> {
    let is_head = request.method() == Method::HEAD;
    let outcome = AssertUnwindSafe(inner.handle_inner(request))
        .catch_unwind()
        .await;
    let response = match outcome {
        Ok(response) => response,
        Err(payload) => {
            let message = panic_message(payload);
            inner
                .logger
                .error("request panic", json!({"panic": message}));
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", None)
        }
    };
    finalize_api(response, is_head)
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_string();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "panic".to_string()
}

fn finalize_api(mut response: Response<Body>, is_head: bool) -> Response<Body> {
    let headers = response.headers_mut();
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert("content-security-policy", HeaderValue::from_static(API_CSP));
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    if is_head {
        *response.body_mut() = Body::empty();
    }
    response
}

impl ApiInner {
    async fn handle_inner(&self, request: Request<Body>) -> Response<Body> {
        if has_query(request.uri().query()) {
            return json_error(
                StatusCode::BAD_REQUEST,
                "query_parameters_not_supported",
                None,
            );
        }
        let headers = request.headers();
        let origin = header_str(headers, "origin");
        if !origin.is_empty() && origin != self.origin {
            return json_error(StatusCode::FORBIDDEN, "origin_denied", None);
        }
        if header_str(headers, "sec-fetch-site") == "cross-site" {
            return json_error(StatusCode::FORBIDDEN, "origin_denied", None);
        }
        let path = request.uri().path().to_string();
        let ip = self.client_ip(headers, &request);
        let is_health = path == "/healthz" || path == "/readyz";
        if !is_health && !self.limiter.allow(&format!("ip/{ip}"), GENERAL_RATE_LIMIT) {
            return rate_limited();
        }
        self.route(request, &path, &ip).await
    }

    fn client_ip(&self, headers: &HeaderMap, request: &Request<Body>) -> String {
        let remote = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0.to_string())
            .unwrap_or_else(|| "unknown".to_string());
        let forwarded: Vec<String> = headers
            .get_all("x-forwarded-for")
            .iter()
            .map(|value| value.to_str().unwrap_or("").to_string())
            .collect();
        client_ip_from(&remote, &forwarded, &self.trusted_proxies)
    }

    async fn route(&self, request: Request<Body>, path: &str, ip: &str) -> Response<Body> {
        if path == "/healthz" || path == "/readyz" {
            return self.health_route(&request);
        }
        if path == "/api/v1/config" {
            return self.config_route(&request);
        }
        if path == "/api/v1/files" {
            return self.files_route(request).await;
        }
        let Some(rest) = path.strip_prefix("/api/v1/files/") else {
            return plain_not_found();
        };
        self.file_path_route(request, rest, ip).await
    }

    fn health_route(&self, request: &Request<Body>) -> Response<Body> {
        if is_get_or_head(request.method()) {
            return json_response(StatusCode::OK, json!({"status": "ok"}));
        }
        method_not_allowed("GET, HEAD")
    }

    fn config_route(&self, request: &Request<Body>) -> Response<Body> {
        if !is_get_or_head(request.method()) {
            return method_not_allowed("GET, HEAD");
        }
        let limits = self.service.limits();
        json_response(
            StatusCode::OK,
            json!({
                "max_file_size": limits.max_size,
                "max_ciphertext_size": limits.max_size + CIPHERTEXT_OVERHEAD,
                "default_ttl_seconds": limits.default_ttl.as_secs() as i64,
                "max_ttl_seconds": limits.max_ttl.as_secs() as i64,
                "max_password_characters": MAX_PASSWORD_CHARACTERS,
                "encryption": CLIENT_ENCRYPTION,
            }),
        )
    }

    async fn files_route(&self, request: Request<Body>) -> Response<Body> {
        if request.method() != Method::POST {
            return method_not_allowed("POST");
        }
        self.upload(request).await
    }

    async fn file_path_route(
        &self,
        request: Request<Body>,
        rest: &str,
        ip: &str,
    ) -> Response<Body> {
        if rest.is_empty() {
            return plain_not_found();
        }
        let segments: Vec<&str> = rest.split('/').collect();
        match segments.as_slice() {
            [id] if !id.is_empty() => self.file_route(request, id).await,
            [id, "recovery"] if !id.is_empty() => self.recovery_route(request, id, ip).await,
            [id, "unlock"] if !id.is_empty() => self.unlock_route(request, id, ip).await,
            [id, "download"] if !id.is_empty() => self.download_route(request, id).await,
            _ => plain_not_found(),
        }
    }

    async fn file_route(&self, request: Request<Body>, id: &str) -> Response<Body> {
        match request.method() {
            &Method::GET | &Method::HEAD => self.metadata(id).await,
            &Method::DELETE => self.delete_file(request, id).await,
            _ => method_not_allowed("DELETE, GET, HEAD"),
        }
    }

    async fn metadata(&self, id: &str) -> Response<Body> {
        let service = self.service.clone();
        let id = id.to_string();
        match run_blocking(&self.logger, move |cancel| {
            let _ = cancel;
            let record = service.metadata(&id)?;
            Ok(FileInfo::from(&record))
        })
        .await
        {
            Ok(info) => json_response(StatusCode::OK, json!(info)),
            Err(response) => response,
        }
    }

    async fn upload(&self, request: Request<Body>) -> Response<Body> {
        let ip = self.client_ip(request.headers(), &request);
        if !self
            .limiter
            .allow(&format!("upload/{ip}"), UPLOAD_RATE_LIMIT)
        {
            return rate_limited();
        }
        let headers = request.headers();
        let Some(media) = parse_media_type(header_str(headers, "content-type")) else {
            return json_error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "expected_octet_stream",
                None,
            );
        };
        if media != "application/octet-stream" {
            return json_error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "expected_octet_stream",
                None,
            );
        }
        if !upload_headers_valid(headers) {
            return json_error(StatusCode::BAD_REQUEST, "invalid_input", None);
        }
        let limits = self.service.limits();
        let ttl = match parse_ttl(header_str(headers, "x-expires-in"), limits.max_ttl) {
            Some(ttl) => ttl,
            None => return json_error(StatusCode::BAD_REQUEST, "invalid_input", None),
        };
        if known_length_too_large(headers, limits.max_size + CIPHERTEXT_OVERHEAD) {
            return json_error(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large", None);
        }
        let recovery_id = header_str(headers, "x-recovery-id").to_string();
        let recovery_capsule = header_str(headers, "x-recovery-capsule").to_string();
        let (tx, rx) = mpsc::channel::<Result<Bytes, String>>(4);
        let mut stream = request.into_body().into_data_stream();
        let pump = tokio::spawn(async move {
            while let Some(item) = stream.next().await {
                if tx
                    .send(item.map_err(|error| error.to_string()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
        let _abort = AbortOnDrop(pump);
        let (_guard, cancel) = CancelGuard::new();
        let service = self.service.clone();
        let worker_cancel = cancel.clone();
        let joined = tokio::task::spawn_blocking(move || {
            let mut reader = ChannelReader::new(rx, worker_cancel.clone());
            service.upload(
                &worker_cancel,
                Upload {
                    ttl,
                    body: Some(&mut reader),
                    recovery_id: &recovery_id,
                    recovery_capsule: &recovery_capsule,
                },
            )
        })
        .await;
        match joined {
            Ok(Ok(created)) => created_response(created, &self.base_url),
            Ok(Err(error)) => core_error_response(error, &self.logger),
            Err(_) => blocking_panic_response(&self.logger),
        }
    }

    async fn recovery_route(&self, request: Request<Body>, id: &str, ip: &str) -> Response<Body> {
        if !is_get_or_head(request.method()) {
            return method_not_allowed("GET, HEAD");
        }
        if !self
            .limiter
            .allow(&format!("recovery-ip/{ip}"), RECOVERY_RATE_LIMIT)
        {
            return rate_limited();
        }
        let service = self.service.clone();
        let id = id.to_string();
        match run_blocking(&self.logger, move |cancel| {
            let _ = cancel;
            service.recovery(&id)
        })
        .await
        {
            Ok(capsule) => json_response(StatusCode::OK, json!({"capsule": capsule})),
            Err(response) => response,
        }
    }

    async fn unlock_route(&self, request: Request<Body>, id: &str, ip: &str) -> Response<Body> {
        if request.method() != Method::POST {
            return method_not_allowed("POST");
        }
        if !self
            .limiter
            .allow(&format!("unlock-ip/{ip}"), UNLOCK_RATE_LIMIT)
            || !self
                .limiter
                .allow(&format!("unlock-file/{id}"), UNLOCK_RATE_LIMIT)
        {
            return rate_limited();
        }
        let Some(media) = parse_media_type(header_str(request.headers(), "content-type")) else {
            return json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "expected_json", None);
        };
        if media != "application/json" {
            return json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "expected_json", None);
        }
        let Ok(bytes) = axum::body::to_bytes(request.into_body(), UNLOCK_BODY_LIMIT).await else {
            return json_error(StatusCode::BAD_REQUEST, "invalid_input", None);
        };
        let Some(password) = parse_unlock_body(&bytes) else {
            return json_error(StatusCode::BAD_REQUEST, "invalid_input", None);
        };
        let service = self.service.clone();
        let id = id.to_string();
        match run_blocking(&self.logger, move |cancel| {
            service.unlock(&cancel, &id, &password)
        })
        .await
        {
            Ok(access) => json_response(StatusCode::OK, access_body(access)),
            Err(response) => response,
        }
    }

    async fn download_route(&self, request: Request<Body>, id: &str) -> Response<Body> {
        if !is_get_or_head(request.method()) {
            return method_not_allowed("GET, HEAD");
        }
        if request.method() == Method::HEAD {
            return json_error(StatusCode::METHOD_NOT_ALLOWED, "head_not_supported", None);
        }
        let token = bearer(request.headers());
        let service = self.service.clone();
        let id = id.to_string();
        match run_blocking(&self.logger, move |cancel| {
            service.download(&cancel, &id, &token)
        })
        .await
        {
            Ok(download) => download_response(download, &self.logger),
            Err(response) => response,
        }
    }

    async fn delete_file(&self, request: Request<Body>, id: &str) -> Response<Body> {
        let token = bearer(request.headers());
        let service = self.service.clone();
        let id = id.to_string();
        match run_blocking(&self.logger, move |cancel| {
            let _ = cancel;
            service.delete(&id, &token)
        })
        .await
        {
            Ok(()) => no_content(),
            Err(response) => response,
        }
    }
}

fn access_body(access: Access) -> Value {
    serde_json::to_value(access).expect("access serialization cannot fail")
}

fn created_response(created: Created, base_url: &str) -> Response<Body> {
    let id = created.file.id.clone();
    let info = FileInfo::from(&created.file);
    let share_url = format!("{base_url}/f/{id}");
    let mut response = json_response(
        StatusCode::CREATED,
        json!({
            "file": info,
            "share_url": share_url,
            "delete_token": created.delete_token,
        }),
    );
    if let Ok(location) = HeaderValue::from_str(&format!("/api/v1/files/{id}")) {
        response.headers_mut().insert("location", location);
    }
    response
}

fn download_response(download: Download, logger: &Logger) -> Response<Body> {
    let name = if download.file.client_encrypted {
        "encrypted.sendly".to_string()
    } else {
        download.file.name.clone()
    };
    let size = download.file.size;
    let disposition = format_attachment_filename(&name);
    let body = download_body(download, logger.clone());
    let mut response = Response::new(body);
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        "content-disposition",
        HeaderValue::from_str(&disposition)
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    if let Ok(length) = HeaderValue::from_str(&size.to_string()) {
        headers.insert("content-length", length);
    }
    response
}

fn download_body(mut download: Download, logger: Logger) -> Body {
    let (sender, receiver) = mpsc::channel::<Result<Bytes, io::Error>>(DOWNLOAD_CHANNEL_DEPTH);
    tokio::task::spawn_blocking(move || {
        let mut buffer = vec![0u8; DOWNLOAD_CHUNK_SIZE];
        loop {
            match download.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => {
                    let chunk = Bytes::copy_from_slice(&buffer[..count]);
                    if sender.blocking_send(Ok(chunk)).is_err() {
                        logger.debug("download interrupted", json!({}));
                        break;
                    }
                }
                Err(error) => {
                    logger.debug("download interrupted", json!({"error": error.to_string()}));
                    let _ = sender.blocking_send(Err(error));
                    break;
                }
            }
        }
        download.close();
    });
    let stream = futures_util::stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|item| (item, receiver))
    });
    Body::from_stream(stream)
}

fn bearer(headers: &HeaderMap) -> String {
    let value = header_str(headers, "authorization");
    value
        .strip_prefix("Bearer ")
        .map(str::to_string)
        .unwrap_or_default()
}

fn has_query(query: Option<&str>) -> bool {
    query.is_some_and(|value| !value.is_empty())
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

fn is_get_or_head(method: &Method) -> bool {
    method == Method::GET || method == Method::HEAD
}

fn json_response(status: StatusCode, value: Value) -> Response<Body> {
    let mut bytes = serde_json::to_vec(&value).expect("response serialization cannot fail");
    bytes.push(b'\n');
    let length = bytes.len();
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    if let Ok(value) = HeaderValue::from_str(&length.to_string()) {
        headers.insert("content-length", value);
    }
    response
}

fn json_error(status: StatusCode, code: &str, retry_after: Option<u32>) -> Response<Body> {
    let mut response = json_response(status, json!({"error": code}));
    if let Some(seconds) = retry_after {
        if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
            response.headers_mut().insert("retry-after", value);
        }
    }
    response
}

fn rate_limited() -> Response<Body> {
    json_error(StatusCode::TOO_MANY_REQUESTS, "rate_limited", Some(60))
}

fn plain_response(status: StatusCode, body: &'static str, allow: Option<&str>) -> Response<Body> {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    if let Ok(value) = HeaderValue::from_str(&body.len().to_string()) {
        headers.insert("content-length", value);
    }
    if let Some(allow) = allow {
        if let Ok(value) = HeaderValue::from_str(allow) {
            headers.insert("allow", value);
        }
    }
    response
}

fn plain_not_found() -> Response<Body> {
    plain_response(StatusCode::NOT_FOUND, "404 page not found\n", None)
}

fn method_not_allowed(allow: &str) -> Response<Body> {
    plain_response(
        StatusCode::METHOD_NOT_ALLOWED,
        "Method Not Allowed\n",
        Some(allow),
    )
}

fn core_error_response(error: CoreError, logger: &Logger) -> Response<Body> {
    if let Some(domain) = error.domain() {
        return domain_response(domain);
    }
    logger.error(
        "operation failed",
        json!({"class": "internal", "error": error.to_string()}),
    );
    json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", None)
}

fn domain_response(domain: DomainError) -> Response<Body> {
    let status =
        StatusCode::from_u16(domain.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    json_error(status, domain.code(), domain.retry_after_seconds())
}

fn blocking_panic_response(logger: &Logger) -> Response<Body> {
    logger.error(
        "operation failed",
        json!({"class": "internal", "error": "blocking task panicked"}),
    );
    json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", None)
}

async fn run_blocking<T, F>(logger: &Logger, work: F) -> Result<T, Response<Body>>
where
    T: Send + 'static,
    F: FnOnce(CancelFlag) -> CoreResult<T> + Send + 'static,
{
    let (_guard, cancel) = CancelGuard::new();
    match tokio::task::spawn_blocking(move || work(cancel)).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(core_error_response(error, logger)),
        Err(_) => Err(blocking_panic_response(logger)),
    }
}

#[derive(Clone)]
struct CancelFlag(Arc<CancelState>);

struct CancelState {
    cancelled: AtomicBool,
}

impl CancelFlag {
    fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }
}

impl Cancel for CancelFlag {
    fn check(&self) -> CoreResult<()> {
        if self.is_cancelled() {
            Err(CoreError::Cancelled)
        } else {
            Ok(())
        }
    }
}

struct CancelGuard(Arc<CancelState>);

impl CancelGuard {
    fn new() -> (Self, CancelFlag) {
        let state = Arc::new(CancelState {
            cancelled: AtomicBool::new(false),
        });
        (Self(state.clone()), CancelFlag(state))
    }
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
    }
}

struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct ChannelReader {
    receiver: mpsc::Receiver<Result<Bytes, String>>,
    current: Bytes,
    offset: usize,
    cancel: CancelFlag,
}

impl ChannelReader {
    fn new(receiver: mpsc::Receiver<Result<Bytes, String>>, cancel: CancelFlag) -> Self {
        Self {
            receiver,
            current: Bytes::new(),
            offset: 0,
            cancel,
        }
    }
}

impl Read for ChannelReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        loop {
            if self.cancel.is_cancelled() {
                return Err(io::Error::other("operation cancelled"));
            }
            if self.offset < self.current.len() {
                let available = &self.current[self.offset..];
                let count = available.len().min(buffer.len());
                buffer[..count].copy_from_slice(&available[..count]);
                self.offset += count;
                return Ok(count);
            }
            match self.receiver.blocking_recv() {
                None => return Ok(0),
                Some(Ok(bytes)) => {
                    self.current = bytes;
                    self.offset = 0;
                }
                Some(Err(message)) => return Err(io::Error::other(message)),
            }
        }
    }
}

fn upload_headers_valid(headers: &HeaderMap) -> bool {
    header_str(headers, "x-sendly-encryption") == CLIENT_ENCRYPTION
        && header_str(headers, "x-file-name").is_empty()
        && header_str(headers, "x-file-password").is_empty()
}

fn parse_ttl(value: &str, max_ttl: Duration) -> Option<Duration> {
    if value.is_empty() {
        return Some(Duration::ZERO);
    }
    let seconds = value.parse::<i64>().ok()?;
    let max_seconds = max_ttl.as_secs() as i64;
    if !(60..=max_seconds).contains(&seconds) {
        return None;
    }
    Some(Duration::from_secs(seconds as u64))
}

fn known_length_too_large(headers: &HeaderMap, cap: i64) -> bool {
    headers
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<i64>().ok())
        .is_some_and(|length| length > cap)
}

fn parse_unlock_body(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    match value {
        Value::Null => Some(String::new()),
        Value::Object(map) => {
            if map.keys().any(|key| key != "password") {
                return None;
            }
            match map.get("password") {
                None | Some(Value::Null) => Some(String::new()),
                Some(Value::String(password)) => Some(password.clone()),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

fn parse_media_type(value: &str) -> Option<String> {
    let mut rest = skip_ows(value);
    let (major, after) = take_token(rest)?;
    rest = after.strip_prefix('/')?;
    let (minor, after) = take_token(rest)?;
    rest = skip_ows(after);
    let mut names: Vec<String> = Vec::new();
    while !rest.is_empty() {
        rest = rest.strip_prefix(';')?;
        rest = skip_ows(rest);
        if rest.is_empty() {
            break;
        }
        let (name, after) = take_token(rest)?;
        rest = skip_ows(after);
        rest = rest.strip_prefix('=')?;
        rest = skip_ows(rest);
        if rest.starts_with('"') {
            rest = skip_quoted(rest)?;
        } else {
            let (_value, after) = take_token(rest)?;
            rest = after;
        }
        rest = skip_ows(rest);
        let lower = name.to_ascii_lowercase();
        if names.contains(&lower) {
            return None;
        }
        names.push(lower);
    }
    Some(format!(
        "{}/{}",
        major.to_ascii_lowercase(),
        minor.to_ascii_lowercase()
    ))
}

fn skip_ows(value: &str) -> &str {
    value.trim_start_matches([' ', '\t'])
}

fn take_token(value: &str) -> Option<(&str, &str)> {
    let bytes = value.as_bytes();
    let mut end = 0;
    while end < bytes.len() && is_token_char(bytes[end]) {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    Some((&value[..end], &value[end..]))
}

fn skip_quoted(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    let mut index = 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'"' => return Some(&value[index + 1..]),
            byte if byte < 0x20 && byte != b'\t' => return None,
            _ => index += 1,
        }
    }
    None
}

fn is_token_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn is_tspecial(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')'
            | b'<'
            | b'>'
            | b'@'
            | b','
            | b';'
            | b':'
            | b'\\'
            | b'"'
            | b'/'
            | b'['
            | b']'
            | b'?'
            | b'='
    )
}

fn needs_rfc2231(value: &str) -> bool {
    value
        .bytes()
        .any(|byte| !(b' '..=b'~').contains(&byte) && byte != b'\t')
}

fn is_token(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(is_token_char)
}

fn format_attachment_filename(name: &str) -> String {
    let mut result = String::from("attachment; ");
    if needs_rfc2231(name) {
        result.push_str("filename*=utf-8''");
        for byte in name.bytes() {
            if byte <= b' '
                || byte >= 0x7f
                || matches!(byte, b'*' | b'\'' | b'%')
                || is_tspecial(byte)
            {
                result.push('%');
                result.push_str(&format!("{byte:02X}"));
            } else {
                result.push(byte as char);
            }
        }
    } else if is_token(name) {
        result.push_str("filename=");
        result.push_str(name);
    } else {
        result.push_str("filename=\"");
        for character in name.chars() {
            if character == '"' || character == '\\' {
                result.push('\\');
            }
            result.push(character);
        }
        result.push('"');
    }
    result
}

fn unknown_length_empty_body() -> Body {
    Body::from_stream(futures_util::stream::empty::<Result<Bytes, Infallible>>())
}

fn no_content() -> Response<Body> {
    let mut response = Response::new(unknown_length_empty_body());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response
}
