use std::collections::HashSet;
use std::fs::{self, DirBuilder};
use std::io::{Cursor, Write};
use std::net::SocketAddr;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use axum::body::Body;
use axum::body::Bytes;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, Response, StatusCode};
use axum::Router;
use base64::Engine as _;
use sendly_backend::app::{self, Service, Vault};
use sendly_backend::config::{IpPrefix, PublicUrl};
use sendly_backend::cryptobox::{self, Vault as CryptoVault};
use sendly_backend::domain::{FileRecord, Repository};
use sendly_backend::httpapi::{self, Api, Logger, RateLimiter};
use sendly_backend::storage::Disk;
use sendly_backend::web;
use serde_json::Value;
use time::{format_description::well_known::Rfc3339, Duration as TimeDuration, OffsetDateTime};
use tokio::sync::mpsc;
use tower::ServiceExt as _;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

const API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; sandbox";

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn private() -> Self {
        let unique = NEXT_ROOT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("sendly-httpapi-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .expect("create temp root");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct TestEnv {
    root: TempRoot,
    disk: Arc<Disk>,
    vault: Arc<CryptoVault>,
    service: Arc<Service>,
}

impl TestEnv {
    fn staging_entries(&self) -> usize {
        fs::read_dir(self.root.path().join("staging"))
            .expect("staging")
            .count()
    }

    fn stored_files(&self) -> usize {
        fs::read_dir(self.root.path().join("files"))
            .expect("files")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().len() == 32)
            .count()
    }
}

fn build_env_with(quota: i64, max_size: i64, concurrency: usize, with_vault: bool) -> TestEnv {
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), quota, 100).expect("disk"));
    let crypto = Arc::new(CryptoVault::new(&[7u8; 32]).expect("vault"));
    let vault: Option<Arc<dyn Vault>> = if with_vault {
        Some(crypto.clone() as Arc<dyn Vault>)
    } else {
        None
    };
    let temp_disk = disk.clone();
    let temp: app::TempFactory = Arc::new(move || temp_disk.temp());
    let repo: Arc<dyn Repository> = disk.clone();
    let service = Arc::new(
        Service::new(
            repo,
            vault,
            temp,
            Arc::new(cryptobox::id),
            app::Config {
                max_size,
                max_ttl: StdDuration::from_secs(3600),
                default_ttl: StdDuration::from_secs(3600),
                token_ttl: StdDuration::from_secs(60),
                concurrency,
            },
        )
        .expect("service"),
    );
    TestEnv {
        root,
        disk,
        vault: crypto,
        service,
    }
}

fn build_env() -> TestEnv {
    build_env_with(1 << 20, 1024, 2, true)
}

fn public_url(base_url: &str) -> PublicUrl {
    let rest = base_url
        .strip_prefix("https://")
        .or_else(|| base_url.strip_prefix("http://"))
        .expect("scheme");
    let scheme = if base_url.starts_with("https://") {
        "https"
    } else {
        "http"
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    PublicUrl {
        base_url: base_url.trim_end_matches('/').to_string(),
        origin: format!("{scheme}://{authority}"),
    }
}

fn api_with(
    env: &TestEnv,
    base_url: &str,
    logger: Logger,
    trusted: Vec<IpPrefix>,
    limiter: Arc<RateLimiter>,
) -> Router {
    Api::new(env.service.clone(), &public_url(base_url), logger, trusted)
        .with_limiter(limiter)
        .router()
}

fn api_router(env: &TestEnv) -> Router {
    api_with(
        env,
        "http://localhost:8080",
        Logger::silent(),
        Vec::new(),
        Arc::new(RateLimiter::new()),
    )
}

fn trusted_router(env: &TestEnv, trusted: Vec<IpPrefix>) -> Router {
    api_with(
        env,
        "http://localhost:8080",
        Logger::silent(),
        trusted,
        Arc::new(RateLimiter::new()),
    )
}

fn request_from(
    peer: &str,
    method: &str,
    uri: &str,
    body: impl Into<Body>,
    headers: &[(&str, &str)],
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(body.into()).expect("request");
    request.extensions_mut().insert(ConnectInfo(
        peer.parse::<SocketAddr>().expect("peer address"),
    ));
    request
}

fn request(
    method: &str,
    uri: &str,
    body: impl Into<Body>,
    headers: &[(&str, &str)],
) -> Request<Body> {
    request_from("127.0.0.1:1234", method, uri, body, headers)
}

async fn call(router: &Router, request: Request<Body>) -> Response<Body> {
    router
        .clone()
        .oneshot(request)
        .await
        .expect("infallible router")
}

async fn collect(response: Response<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body");
    (status, headers, bytes.to_vec())
}

async fn simple_call(
    router: &Router,
    method: &str,
    uri: &str,
    body: impl Into<Body>,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    collect(call(router, request(method, uri, body, headers)).await).await
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

fn json_body(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("json body")
}

fn assert_json_error(
    status: StatusCode,
    headers: &HeaderMap,
    bytes: &[u8],
    expected_status: u16,
    code: &str,
) {
    assert_eq!(
        status.as_u16(),
        expected_status,
        "{}",
        String::from_utf8_lossy(bytes)
    );
    assert_eq!(
        header(headers, "content-type"),
        "application/json; charset=utf-8"
    );
    assert_eq!(json_body(bytes)["error"], code);
}

fn assert_api_headers(headers: &HeaderMap) {
    assert_eq!(header(headers, "content-security-policy"), API_CSP);
    assert_eq!(header(headers, "cache-control"), "no-store");
}

fn upload_headers() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Content-Type", "application/octet-stream"),
        ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
    ]
}

fn e2ee_payload(extra: usize) -> Vec<u8> {
    let mut payload = b"SDENC001".to_vec();
    payload.extend(std::iter::repeat_n(0x84u8, extra));
    payload
}

fn valid_recovery() -> (&'static str, String) {
    let id = "abcdefghijklmnopqrstuvwxyz123456";
    let capsule = format!(
        "1.{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(vec![0x8du8; 153])
    );
    (id, capsule)
}

async fn create_e2ee(
    router: &Router,
    payload: &[u8],
    extra: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Value) {
    let mut headers = upload_headers();
    headers.extend_from_slice(extra);
    let (status, response_headers, bytes) =
        simple_call(router, "POST", "/api/v1/files", payload.to_vec(), &headers).await;
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        json_body(&bytes)
    };
    (status, response_headers, value)
}

fn legacy_put(env: &TestEnv, id: &str, name: &str, password: &str, plaintext: &[u8]) -> Vec<u8> {
    let (key, envelope) = env.vault.new_key(id, password).expect("new key");
    let mut blob = Vec::new();
    let mut source = Cursor::new(plaintext);
    env.vault
        .encrypt(&mut blob, &mut source, &key, id)
        .expect("encrypt");
    let now = OffsetDateTime::now_utc();
    let record = FileRecord {
        id: id.to_string(),
        name: name.to_string(),
        size: plaintext.len() as i64,
        created_at: now,
        expires_at: now + TimeDuration::hours(1),
        recovery_capsule: String::new(),
        client_encrypted: false,
        envelope,
        delete_hash: Vec::new(),
    };
    env.disk
        .put(record, &mut Cursor::new(&blob))
        .expect("put legacy");
    blob
}

#[test]
fn client_ip_from_matches_go_trusted_proxy_cases() {
    let trusted = vec![
        IpPrefix::V4 {
            network: "127.0.0.1".parse().unwrap(),
            bits: 32,
        },
        IpPrefix::V4 {
            network: "10.0.0.0".parse().unwrap(),
            bits: 8,
        },
    ];
    let v6_trusted = vec![IpPrefix::V6 {
        network: "2001:db8::1".parse().unwrap(),
        bits: 128,
    }];
    type ClientIpCase<'a> = (&'a str, &'a str, Vec<&'a str>, &'a [IpPrefix], &'a str);
    let cases: Vec<ClientIpCase<'_>> = vec![
        (
            "untrusted peer ignores header",
            "203.0.113.5:1234",
            vec!["198.51.100.1"],
            &trusted,
            "203.0.113.5",
        ),
        (
            "no configured proxies ignores header",
            "127.0.0.1:1234",
            vec!["198.51.100.1"],
            &[],
            "127.0.0.1",
        ),
        (
            "rightmost untrusted client wins",
            "127.0.0.1:1234",
            vec!["198.51.100.99, 203.0.113.9"],
            &trusted,
            "203.0.113.9",
        ),
        (
            "trusted proxy hop skipped",
            "127.0.0.1:1234",
            vec!["198.51.100.1, 10.0.0.2"],
            &trusted,
            "198.51.100.1",
        ),
        (
            "all trusted keeps leftmost",
            "127.0.0.1:1234",
            vec!["10.0.0.2, 10.0.0.3"],
            &trusted,
            "10.0.0.2",
        ),
        (
            "malformed chain falls back to peer",
            "127.0.0.1:1234",
            vec!["not-an-ip, 203.0.113.9"],
            &trusted,
            "127.0.0.1",
        ),
        (
            "empty chain falls back to peer",
            "127.0.0.1:1234",
            vec![" , "],
            &trusted,
            "127.0.0.1",
        ),
        (
            "multiple headers form left-to-right chain",
            "127.0.0.1:1234",
            vec!["198.51.100.1", "203.0.113.9"],
            &trusted,
            "203.0.113.9",
        ),
        (
            "forwarded IPv6 grouped by /64",
            "[2001:db8::1]:443",
            vec!["2001:db8:1::1234"],
            &v6_trusted,
            "2001:db8:1::/64",
        ),
        (
            "IPv4-mapped peer is unmapped",
            "[::ffff:127.0.0.1]:443",
            vec!["203.0.113.5"],
            &trusted,
            "203.0.113.5",
        ),
        (
            "invalid remote is unknown",
            "bad",
            vec!["203.0.113.5"],
            &trusted,
            "unknown",
        ),
        (
            "IPv6 peer grouped by /64",
            "[2001:db8::1234]:42",
            vec![],
            &trusted,
            "2001:db8::/64",
        ),
        (
            "bare IPv4 without port",
            "198.51.100.7",
            vec![],
            &trusted,
            "198.51.100.7",
        ),
        (
            "bare IPv6 without brackets",
            "2001:db8::9",
            vec![],
            &trusted,
            "2001:db8::/64",
        ),
        (
            "malformed second header invalidates chain",
            "127.0.0.1:1234",
            vec!["198.51.100.1", "203.0.113.9, bad"],
            &trusted,
            "127.0.0.1",
        ),
        (
            "forwarded mapped IPv4 normalized",
            "127.0.0.1:1234",
            vec!["::ffff:203.0.113.8"],
            &trusted,
            "203.0.113.8",
        ),
        (
            "empty forwarded token skipped",
            "127.0.0.1:1234",
            vec!["198.51.100.1,, 203.0.113.9"],
            &trusted,
            "203.0.113.9",
        ),
        (
            "bracketed malformed host falls back",
            "[127.0.0.1]",
            vec!["203.0.113.9"],
            &trusted,
            "unknown",
        ),
    ];
    for (name, remote, forwarded, prefixes, want) in cases {
        let headers: Vec<String> = forwarded.iter().map(|value| value.to_string()).collect();
        let got = httpapi::client_ip_from(remote, &headers, prefixes);
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn rate_limiter_fixed_buckets_cap_and_sweep() {
    let now = Arc::new(Mutex::new(StdDuration::ZERO));
    let clock_now = now.clone();
    let limiter = RateLimiter::with_clock(Arc::new(move || *clock_now.lock().unwrap()));
    for _ in 0..10 {
        assert!(limiter.allow("key", 10));
    }
    assert!(!limiter.allow("key", 10));
    assert_eq!(limiter.len(), 1);
    *now.lock().unwrap() = StdDuration::from_secs(59);
    assert!(!limiter.allow("key", 10));
    *now.lock().unwrap() = StdDuration::from_secs(60);
    assert!(limiter.allow("key", 10));
    assert_eq!(limiter.len(), 1);

    let cap_now = Arc::new(Mutex::new(StdDuration::ZERO));
    let cap_clock = cap_now.clone();
    let cap = RateLimiter::with_clock(Arc::new(move || *cap_clock.lock().unwrap()));
    for index in 0..10_000 {
        assert!(cap.allow(&format!("k{index}"), 1));
    }
    assert!(!cap.allow("absent-at-cap", 1));
    assert_eq!(cap.len(), 10_000);
}

#[test]
fn rate_limiter_existing_expired_resets_even_at_cap_without_sweep() {
    let now = Arc::new(Mutex::new(StdDuration::ZERO));
    let clock_now = now.clone();
    let limiter = RateLimiter::with_clock(Arc::new(move || *clock_now.lock().unwrap()));
    for index in 0..9_999 {
        assert!(limiter.allow(&format!("old{index}"), 1));
    }
    *now.lock().unwrap() = StdDuration::from_secs(30);
    assert!(limiter.allow("late", 1));
    assert_eq!(limiter.len(), 10_000);
    *now.lock().unwrap() = StdDuration::from_secs(65);
    assert!(limiter.allow("new-key", 1));
    for index in 0..9_998 {
        assert!(limiter.allow(&format!("f{index}"), 1));
    }
    assert_eq!(limiter.len(), 10_000);
    *now.lock().unwrap() = StdDuration::from_secs(91);
    assert!(limiter.allow("late", 1));
    assert_eq!(limiter.len(), 10_000);
}

#[test]
fn rate_limiter_denied_does_not_extend_bucket() {
    let now = Arc::new(Mutex::new(StdDuration::ZERO));
    let clock_now = now.clone();
    let limiter = RateLimiter::with_clock(Arc::new(move || *clock_now.lock().unwrap()));
    for _ in 0..3 {
        assert!(limiter.allow("key", 3));
    }
    *now.lock().unwrap() = StdDuration::from_secs(50);
    assert!(!limiter.allow("key", 3));
    *now.lock().unwrap() = StdDuration::from_secs(60);
    assert!(limiter.allow("key", 3));
}

#[tokio::test]
async fn health_ready_and_config_contract() {
    let env = build_env();
    let router = api_router(&env);
    for path in ["/healthz", "/readyz"] {
        let (status, headers, bytes) = simple_call(&router, "GET", path, Body::empty(), &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            header(&headers, "content-type"),
            "application/json; charset=utf-8"
        );
        assert_eq!(json_body(&bytes), serde_json::json!({"status": "ok"}));
        assert_api_headers(&headers);
        let (head_status, head_headers, head_bytes) =
            simple_call(&router, "HEAD", path, Body::empty(), &[]).await;
        assert_eq!(head_status, StatusCode::OK);
        assert_eq!(
            header(&head_headers, "content-type"),
            "application/json; charset=utf-8"
        );
        assert!(head_bytes.is_empty());
    }
    let (status, headers, bytes) =
        simple_call(&router, "GET", "/api/v1/config", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_api_headers(&headers);
    let body = json_body(&bytes);
    let object = body.as_object().expect("config object");
    assert_eq!(object.len(), 6);
    assert_eq!(object["max_file_size"], 1024);
    assert_eq!(object["max_ciphertext_size"], 1024 + 16384);
    assert_eq!(object["default_ttl_seconds"], 3600);
    assert_eq!(object["max_ttl_seconds"], 3600);
    assert_eq!(object["max_password_characters"], 32);
    assert_eq!(object["encryption"], "e2ee_aes_256_gcm_v1");
    assert!(!String::from_utf8_lossy(&bytes).contains("antivirus"));
}

#[tokio::test]
async fn sharing_lifecycle_and_metadata_json_compatibility() {
    let env = build_env();
    let router = api_router(&env);
    let payload = e2ee_payload(64);
    let (status, headers, created) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_api_headers(&headers);
    assert_eq!(
        header(&headers, "content-type"),
        "application/json; charset=utf-8"
    );
    let id = created["file"]["id"].as_str().expect("id").to_string();
    assert_eq!(id.len(), 32);
    assert_eq!(header(&headers, "location"), format!("/api/v1/files/{id}"));
    assert_eq!(created["file"]["encryption"], "e2ee_aes_256_gcm_v1");
    assert_eq!(created["file"]["name"], "");
    assert_eq!(created["file"]["password_protected"], false);
    assert_eq!(created["file"]["size"], payload.len() as i64);
    assert_eq!(
        created["share_url"],
        format!("http://localhost:8080/f/{id}")
    );
    assert!(!created["share_url"].as_str().unwrap().contains('#'));
    let token = created["delete_token"].as_str().expect("token").to_string();

    let (status, headers, metadata_bytes) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_api_headers(&headers);
    let metadata = json_body(&metadata_bytes);
    let keys: HashSet<&str> = metadata
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let expected: HashSet<&str> = [
        "id",
        "name",
        "size",
        "created_at",
        "expires_at",
        "password_protected",
        "encryption",
    ]
    .into_iter()
    .collect();
    assert_eq!(keys, expected);
    let raw = String::from_utf8_lossy(&metadata_bytes);
    for secret in [
        "wrapped",
        "delete_hash",
        "scan_status",
        "envelope",
        "recovery_capsule",
    ] {
        assert!(!raw.contains(secret), "metadata leak {secret}");
    }
    let created_at = metadata["created_at"].as_str().unwrap();
    let expires_at = metadata["expires_at"].as_str().unwrap();
    assert!(created_at.ends_with('Z'));
    assert!(expires_at.ends_with('Z'));
    OffsetDateTime::parse(created_at, &Rfc3339).expect("created_at rfc3339");
    OffsetDateTime::parse(expires_at, &Rfc3339).expect("expires_at rfc3339");

    let (status, head_headers, head_body) = simple_call(
        &router,
        "HEAD",
        &format!("/api/v1/files/{id}"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        header(&head_headers, "content-type"),
        "application/json; charset=utf-8"
    );
    assert_eq!(
        header(&head_headers, "content-length"),
        metadata_bytes.len().to_string()
    );
    assert!(head_body.is_empty());

    let (status, _headers, unlock_body) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{id}/unlock"),
        Bytes::from_static(br#"{"password":"secret"}"#),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json_body(&unlock_body)["error"], "invalid_input");

    let (status, headers, body) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}/download"),
        Body::empty(),
        &[("Authorization", "Bearer ignored-for-e2ee")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-type"), "application/octet-stream");
    assert_eq!(
        header(&headers, "content-disposition"),
        "attachment; filename=encrypted.sendly"
    );
    assert_eq!(
        header(&headers, "content-length"),
        payload.len().to_string()
    );
    assert_eq!(body, payload);
    assert_api_headers(&headers);

    let (status, _, _) = simple_call(
        &router,
        "DELETE",
        &format!("/api/v1/files/{id}"),
        Body::empty(),
        &[("Authorization", "Bearer bad")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, headers, bytes) = simple_call(
        &router,
        "DELETE",
        &format!("/api/v1/files/{id}"),
        Body::empty(),
        &[("Authorization", &format!("Bearer {token}"))],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(bytes.is_empty());
    assert!(headers.get("content-type").is_none());
    assert!(headers.get("content-length").is_none());
    assert_api_headers(&headers);
    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}"),
        Body::empty(),
        &[],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 404, "not_found");
}

#[tokio::test]
async fn input_origin_query_and_header_validation() {
    let env = build_env();
    let router = api_router(&env);
    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        "/api/v1/config?key=secret",
        Body::empty(),
        &[],
    )
    .await;
    assert_json_error(
        status,
        &headers,
        &bytes,
        400,
        "query_parameters_not_supported",
    );
    assert_api_headers(&headers);

    let (status, _, _) = simple_call(&router, "GET", "/api/v1/config?", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::OK);

    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        "/api/v1/config?x=1",
        Body::empty(),
        &[
            ("Origin", "https://evil.example"),
            ("Sec-Fetch-Site", "cross-site"),
        ],
    )
    .await;
    assert_json_error(
        status,
        &headers,
        &bytes,
        400,
        "query_parameters_not_supported",
    );

    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        "/api/v1/config",
        Body::empty(),
        &[
            ("Origin", "https://evil.example"),
            ("Sec-Fetch-Site", "cross-site"),
        ],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 403, "origin_denied");

    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        "/api/v1/config",
        Body::empty(),
        &[("Sec-Fetch-Site", "cross-site")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 403, "origin_denied");

    let (status, _, _) = simple_call(
        &router,
        "GET",
        "/api/v1/config",
        Body::empty(),
        &[
            ("Origin", "http://localhost:8080"),
            ("Sec-Fetch-Site", "same-origin"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        "/api/v1/files",
        e2ee_payload(64),
        &[
            ("Origin", "https://evil.example"),
            ("Content-Type", "application/octet-stream"),
            ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
        ],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 403, "origin_denied");

    let payload = e2ee_payload(64);
    let (status, _, _) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        "/api/v1/files",
        payload.clone(),
        &[("Content-Type", "text/plain")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 415, "expected_octet_stream");
}

#[tokio::test]
async fn upload_validation_order_and_headers() {
    let env = build_env();
    let payload = e2ee_payload(64);

    type UploadCase<'a> = (&'a str, Vec<(&'a str, &'a str)>, Vec<u8>, u16, &'a str);
    let cases: Vec<UploadCase<'_>> = vec![
        (
            "missing content type before forbidden header",
            vec![
                ("X-File-Name", "private"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
            ],
            payload.clone(),
            415,
            "expected_octet_stream",
        ),
        (
            "invalid content type",
            vec![("Content-Type", "not a media type")],
            payload.clone(),
            415,
            "expected_octet_stream",
        ),
        (
            "missing encryption",
            vec![("Content-Type", "application/octet-stream")],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "wrong encryption",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "server_side_aes_256_gcm"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "forbidden file name",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("X-File-Name", "private"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "forbidden password",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("X-File-Password", "secret"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "expires non-number",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("X-Expires-In", "abc"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "expires too small",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("X-Expires-In", "59"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "expires too large",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("X-Expires-In", "3601"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
        (
            "bad magic",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
            ],
            vec![0u8; 128],
            400,
            "invalid_input",
        ),
        (
            "too small",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
            ],
            e2ee_payload(8),
            400,
            "invalid_input",
        ),
        (
            "known content length too large",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("Content-Length", "17409"),
            ],
            e2ee_payload(16),
            413,
            "file_too_large",
        ),
        (
            "stream body too large",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
            ],
            {
                let mut oversized = b"SDENC001".to_vec();
                oversized.resize(1024 + 16384 + 1, b'x');
                oversized
            },
            413,
            "file_too_large",
        ),
        (
            "recovery id without capsule",
            vec![
                ("Content-Type", "application/octet-stream"),
                ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
                ("X-Recovery-ID", "abcdefghijklmnopqrstuvwxyz123456"),
            ],
            payload.clone(),
            400,
            "invalid_input",
        ),
    ];

    for (name, headers, body, expected_status, code) in cases {
        let router = api_router(&env);
        let (status, response_headers, bytes) =
            simple_call(&router, "POST", "/api/v1/files", body, &headers).await;
        assert_eq!(status.as_u16(), expected_status, "{name}");
        assert_eq!(json_body(&bytes)["error"], code, "{name}");
        assert_eq!(
            header(&response_headers, "content-type"),
            "application/json; charset=utf-8",
            "{name}"
        );
        assert_api_headers(&response_headers);
    }

    for (name, content_type, expires) in [
        (
            "params and case normalization",
            "Application/Octet-Stream; charset=utf-8",
            None,
        ),
        ("minimum ttl", "application/octet-stream", Some("60")),
        ("maximum ttl", "application/octet-stream", Some("3600")),
        (
            "empty expires treated absent",
            "application/octet-stream",
            Some(""),
        ),
    ] {
        let router = api_router(&env);
        let mut headers = vec![
            ("Content-Type", content_type),
            ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
            ("X-File-Name", ""),
            ("X-File-Password", ""),
        ];
        if let Some(expires) = expires {
            headers.push(("X-Expires-In", expires));
        }
        let (status, _, body) =
            simple_call(&router, "POST", "/api/v1/files", payload.clone(), &headers).await;
        assert_eq!(status, StatusCode::CREATED, "{name}: {body:?}");
    }
}

#[tokio::test]
async fn upload_rate_limit_precedes_content_type_and_is_per_ip() {
    let env = build_env();
    let router = api_router(&env);
    for _ in 0..10 {
        let (status, headers, bytes) = simple_call(
            &router,
            "POST",
            "/api/v1/files",
            e2ee_payload(64),
            &[("Content-Type", "text/plain")],
        )
        .await;
        assert_json_error(status, &headers, &bytes, 415, "expected_octet_stream");
    }
    let mut headers = upload_headers();
    headers.push(("X-Expires-In", "invalid"));
    let (status, response_headers, bytes) =
        simple_call(&router, "POST", "/api/v1/files", e2ee_payload(64), &headers).await;
    assert_json_error(status, &response_headers, &bytes, 429, "rate_limited");
    assert_eq!(header(&response_headers, "retry-after"), "60");
}

#[tokio::test]
async fn global_ip_rate_limit_and_health_exemption() {
    let env = build_env();
    let router = api_router(&env);
    for _ in 0..120 {
        let (status, _, _) =
            simple_call(&router, "GET", "/api/v1/config", Body::empty(), &[]).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, headers, bytes) =
        simple_call(&router, "GET", "/api/v1/config", Body::empty(), &[]).await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    assert_eq!(header(&headers, "retry-after"), "60");
    assert_api_headers(&headers);
    for _ in 0..5 {
        let (status, _, _) = simple_call(&router, "GET", "/healthz", Body::empty(), &[]).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _, _) = simple_call(&router, "GET", "/readyz", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn method_mismatch_and_unknown_api_paths() {
    let env = build_env();
    let router = api_router(&env);
    let cases = [
        ("POST", "/api/v1/config", "GET, HEAD"),
        ("POST", "/healthz", "GET, HEAD"),
        ("PUT", "/readyz", "GET, HEAD"),
        ("GET", "/api/v1/files", "POST"),
        (
            "PUT",
            "/api/v1/files/abcdefghijklmnopqrstuvwxyz123456",
            "DELETE, GET, HEAD",
        ),
        (
            "POST",
            "/api/v1/files/abcdefghijklmnopqrstuvwxyz123456/recovery",
            "GET, HEAD",
        ),
        (
            "GET",
            "/api/v1/files/abcdefghijklmnopqrstuvwxyz123456/unlock",
            "POST",
        ),
        (
            "POST",
            "/api/v1/files/abcdefghijklmnopqrstuvwxyz123456/download",
            "GET, HEAD",
        ),
    ];
    for (method, path, allow) in cases {
        let (status, headers, bytes) = simple_call(&router, method, path, Body::empty(), &[]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method} {path}");
        assert_eq!(
            header(&headers, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(header(&headers, "allow"), allow, "{method} {path}");
        assert_eq!(bytes, b"Method Not Allowed\n");
        assert_api_headers(&headers);
    }
    for path in [
        "/api/",
        "/api/v1/files/",
        "/api/v1/files/abc/",
        "/api/v1/files/abc/other",
        "/api/v2/config",
        "/api/v1/unknown",
    ] {
        let (status, headers, bytes) = simple_call(&router, "GET", path, Body::empty(), &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(
            header(&headers, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(bytes, b"404 page not found\n");
        assert_api_headers(&headers);
    }
    let (status, headers, bytes) =
        simple_call(&router, "HEAD", "/api/v1/unknown", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        header(&headers, "content-type"),
        "text/plain; charset=utf-8"
    );
    assert!(bytes.is_empty());
}

#[tokio::test]
async fn trusted_proxy_http_rate_limiting() {
    let env = build_env();
    let trusted = trusted_router(
        &env,
        vec![IpPrefix::V4 {
            network: "192.0.2.1".parse().unwrap(),
            bits: 32,
        }],
    );
    let headers = [
        ("Content-Type", "text/plain"),
        ("X-Forwarded-For", "203.0.113.1"),
    ];
    for _ in 0..10 {
        let (status, headers, bytes) = collect(
            call(
                &trusted,
                request_from(
                    "192.0.2.1:9",
                    "POST",
                    "/api/v1/files",
                    Body::empty(),
                    &headers,
                ),
            )
            .await,
        )
        .await;
        assert_json_error(status, &headers, &bytes, 415, "expected_octet_stream");
    }
    let (status, headers, bytes) = collect(
        call(
            &trusted,
            request_from(
                "192.0.2.1:9",
                "POST",
                "/api/v1/files",
                Body::empty(),
                &headers,
            ),
        )
        .await,
    )
    .await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    let second_ip = [
        ("Content-Type", "text/plain"),
        ("X-Forwarded-For", "203.0.113.2"),
    ];
    let (status, headers, bytes) = collect(
        call(
            &trusted,
            request_from(
                "192.0.2.1:9",
                "POST",
                "/api/v1/files",
                Body::empty(),
                &second_ip,
            ),
        )
        .await,
    )
    .await;
    assert_json_error(status, &headers, &bytes, 415, "expected_octet_stream");

    let direct = api_router(&env);
    let direct_headers = [
        ("Content-Type", "text/plain"),
        ("X-Forwarded-For", "203.0.113.1"),
    ];
    for _ in 0..10 {
        let (status, _, _) = collect(
            call(
                &direct,
                request_from(
                    "198.51.100.1:9",
                    "POST",
                    "/api/v1/files",
                    Body::empty(),
                    &direct_headers,
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let changed_header = [
        ("Content-Type", "text/plain"),
        ("X-Forwarded-For", "203.0.113.2"),
    ];
    let (status, headers, bytes) = collect(
        call(
            &direct,
            request_from(
                "198.51.100.1:9",
                "POST",
                "/api/v1/files",
                Body::empty(),
                &changed_header,
            ),
        )
        .await,
    )
    .await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
}

#[tokio::test]
async fn recovery_lifecycle_validation_and_rate_limit() {
    let env = build_env();
    let router = api_router(&env);
    let (id, capsule) = valid_recovery();
    let payload = e2ee_payload(64);
    let bad_capsule = format!("1.{}", "#".repeat(204));
    let pairs = [
        (id, ""),
        ("", capsule.as_str()),
        ("bad", capsule.as_str()),
        (id, &capsule[..capsule.len() - 1]),
        (id, bad_capsule.as_str()),
        (id, "#v=1&k=secret"),
    ];
    for (pair_id, pair_capsule) in pairs {
        let (status, _, _) = create_e2ee(
            &router,
            &payload,
            &[
                ("X-Recovery-ID", pair_id),
                ("X-Recovery-Capsule", pair_capsule),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{pair_id} {pair_capsule}");
    }
    let (status, _, created) = create_e2ee(
        &router,
        &payload,
        &[("X-Recovery-ID", id), ("X-Recovery-Capsule", &capsule)],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let delete_token = created["delete_token"].as_str().unwrap().to_string();
    let (status, _, _) = create_e2ee(
        &router,
        &payload,
        &[("X-Recovery-ID", id), ("X-Recovery-Capsule", &capsule)],
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let path = format!("/api/v1/files/{id}");
    let (status, _, metadata) = simple_call(&router, "GET", &path, Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::OK);
    let raw = String::from_utf8_lossy(&metadata);
    assert!(!raw.contains(&capsule));
    assert!(!raw.contains("recovery_capsule"));

    let (status, headers, body) = simple_call(
        &router,
        "GET",
        &format!("{path}/recovery"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_api_headers(&headers);
    assert_eq!(json_body(&body), serde_json::json!({"capsule": capsule}));

    let (status, head_headers, head_body) = simple_call(
        &router,
        "HEAD",
        &format!("{path}/recovery"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(head_body.is_empty());
    assert_eq!(
        header(&head_headers, "content-type"),
        "application/json; charset=utf-8"
    );

    let (status, _, _) = simple_call(
        &router,
        "DELETE",
        &path,
        Body::empty(),
        &[("Authorization", &format!("Bearer {delete_token}"))],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = simple_call(
        &router,
        "GET",
        &format!("{path}/recovery"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = simple_call(
        &router,
        "GET",
        "/api/v1/files/invalid/recovery",
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let lookup_id = "bcdefghijklmnopqrstuvwxyz1234567";
    let rate_router = api_router(&env);
    for _ in 0..10 {
        let (status, _, _) = simple_call(
            &rate_router,
            "GET",
            &format!("/api/v1/files/{lookup_id}/recovery"),
            Body::empty(),
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, headers, bytes) = simple_call(
        &rate_router,
        "GET",
        &format!("/api/v1/files/{lookup_id}/recovery"),
        Body::empty(),
        &[],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    assert_eq!(header(&headers, "retry-after"), "60");
}

#[tokio::test]
async fn unlock_validation_rate_order_and_body_decoding() {
    let env = build_env();
    let id = "abcdefghijklmnopqrstuvwxyz123456";
    legacy_put(&env, id, "legacy.txt", "", b"legacy plaintext");

    for content_type in ["text/plain", "application/json; invalid"] {
        let router = api_router(&env);
        let (status, headers, bytes) = simple_call(
            &router,
            "POST",
            &format!("/api/v1/files/{id}/unlock"),
            Bytes::from_static(b"{}"),
            &[("Content-Type", content_type)],
        )
        .await;
        assert_json_error(status, &headers, &bytes, 415, "expected_json");
    }

    let oversize_body = format!("{{\"password\":\"{}\"}}", "a".repeat(1024));
    for (name, body, expected) in [
        ("missing password", r#"{}"#, 200),
        ("null password", r#"{"password":null}"#, 200),
        ("string password", r#"{"password":"anything"}"#, 200),
        ("top-level null", "null", 200),
        ("empty body", "", 400),
        ("malformed", "{", 400),
        ("unknown field", r#"{"password":"","extra":1}"#, 400),
        ("trailing data", r#"{"password":""} {"x":1}"#, 400),
        ("wrong type", r#"{"password":123}"#, 400),
        ("array", "[]", 400),
        ("oversize body", oversize_body.as_str(), 400),
    ] {
        let response = collect(
            call(
                &api_router(&env),
                request(
                    "POST",
                    &format!("/api/v1/files/{id}/unlock"),
                    Bytes::from(body.to_string()),
                    &[("Content-Type", "application/json; charset=utf-8")],
                ),
            )
            .await,
        )
        .await;
        assert_eq!(
            response.0.as_u16(),
            expected,
            "{name}: {:?}",
            String::from_utf8_lossy(&response.2)
        );
        if expected == 200 {
            let body = json_body(&response.2);
            assert!(body["token"].as_str().is_some(), "{name}");
            assert!(
                body["expires_at"].as_str().unwrap().ends_with('Z'),
                "{name}"
            );
            assert_eq!(body.as_object().unwrap().len(), 2, "{name}");
        } else {
            let (status, headers, bytes) = response;
            assert_json_error(status, &headers, &bytes, expected, "invalid_input");
        }
    }

    let client_id = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";
    let router = api_router(&env);
    let (status, _, _) = create_e2ee(
        &router,
        &e2ee_payload(64),
        &[
            ("X-Recovery-ID", client_id),
            ("X-Recovery-Capsule", &valid_recovery().1),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{client_id}/unlock"),
        Bytes::from_static(br#"{"password":"secret"}"#),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 400, "invalid_input");

    let long_password = "a".repeat(257);
    let router = api_router(&env);
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{id}/unlock"),
        format!(r#"{{"password":"{long_password}"}}"#),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 400, "invalid_input");
}

#[tokio::test]
async fn unlock_rate_short_circuit_and_file_limit() {
    let env = build_env();
    let trusted = vec![IpPrefix::V4 {
        network: "127.0.0.1".parse().unwrap(),
        bits: 32,
    }];
    let router = trusted_router(&env, trusted);
    let id_a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let id_b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let unlock = |ip: &str, id: &str| {
        let uri = format!("/api/v1/files/{id}/unlock");
        let ip = ip.to_string();
        let router = router.clone();
        async move {
            let request = request_from(
                "127.0.0.1:9",
                "POST",
                &uri,
                Bytes::from_static(b"{}"),
                &[
                    ("Content-Type", "application/json"),
                    ("X-Forwarded-For", &ip),
                ],
            );
            collect(call(&router, request).await).await
        }
    };

    for _ in 0..10 {
        let (status, _, _) = unlock("203.0.113.1", id_a).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, headers, bytes) = unlock("203.0.113.1", id_a).await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    let (status, headers, bytes) = unlock("203.0.113.1", id_b).await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");

    for _ in 0..10 {
        let (status, _, _) = unlock("203.0.113.2", id_b).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, headers, bytes) = unlock("203.0.113.3", id_b).await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    for _ in 0..9 {
        let (status, headers, bytes) = unlock("203.0.113.3", id_a).await;
        assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    }
    let (status, headers, bytes) = unlock("203.0.113.3", "dddddddddddddddddddddddddddddddd").await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
    let (status, _, _) = unlock("203.0.113.4", "dddddddddddddddddddddddddddddddd").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unlock_content_type_checked_after_rate() {
    let env = build_env();
    let router = api_router(&env);
    let id = "abcdefghijklmnopqrstuvwxyz123456";
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{id}/unlock"),
        Bytes::from_static(b"{}"),
        &[("Content-Type", "text/plain")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 415, "expected_json");
    for _ in 0..9 {
        let (status, headers, bytes) = simple_call(
            &router,
            "POST",
            &format!("/api/v1/files/{id}/unlock"),
            Bytes::from_static(b"{}"),
            &[("Content-Type", "text/plain")],
        )
        .await;
        assert_json_error(status, &headers, &bytes, 415, "expected_json");
    }
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{id}/unlock"),
        Bytes::from_static(b"{}"),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 429, "rate_limited");
}

#[tokio::test]
async fn download_head_405_and_bearer_parsing() {
    let env = build_env();
    let router = api_router(&env);
    let payload = e2ee_payload(64);
    let (status, _, created) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["file"]["id"].as_str().unwrap().to_string();
    let path = format!("/api/v1/files/{id}/download");
    let (status, headers, bytes) = simple_call(&router, "HEAD", &path, Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        header(&headers, "content-type"),
        "application/json; charset=utf-8"
    );
    assert!(bytes.is_empty());
    assert_eq!(header(&headers, "cache-control"), "no-store");

    for method in ["POST", "PUT", "DELETE"] {
        let (status, headers, bytes) =
            simple_call(&router, method, &path, Body::empty(), &[]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(header(&headers, "allow"), "GET, HEAD");
        assert_eq!(bytes, b"Method Not Allowed\n");
    }

    let (status, _, body) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}/download"),
        Body::empty(),
        &[
            ("Authorization", "bearer lower"),
            ("Authorization", "Bearer also"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, payload);

    let legacy_id = "legacyaaaaaaaaaaaaaaaaaaaaaaaaaa";
    legacy_put(&env, legacy_id, "doc.txt", "secret", b"secret payload");

    let unlock_router = api_router(&env);
    let (status, _, unlock) = simple_call(
        &unlock_router,
        "POST",
        &format!("/api/v1/files/{legacy_id}/unlock"),
        Bytes::from_static(br#"{"password":"secret"}"#),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let unlock = json_body(&unlock);
    let token = unlock["token"].as_str().unwrap().to_string();
    let legacy_path = format!("/api/v1/files/{legacy_id}/download");
    for authorization in [
        None,
        Some("Bearer wrong".to_string()),
        Some(format!("bearer {token}")),
    ] {
        let router = api_router(&env);
        let headers: Vec<(&str, &str)> = authorization
            .as_deref()
            .map(|value| vec![("Authorization", value)])
            .unwrap_or_default();
        let (status, headers, bytes) =
            simple_call(&router, "GET", &legacy_path, Body::empty(), &headers).await;
        assert_json_error(status, &headers, &bytes, 401, "access_denied");
    }
    let (status, _, body) = simple_call(
        &api_router(&env),
        "GET",
        &legacy_path,
        Body::empty(),
        &[
            ("Authorization", &format!("Bearer {token}")),
            ("Authorization", "Bearer wrong"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"secret payload");

    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        "/api/v1/files/abcdefghijklmnopqrstuvwxyz123456/download",
        Body::empty(),
        &[],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 404, "not_found");
}

#[tokio::test]
async fn legacy_wrong_password_and_delete_auth() {
    let env = build_env();
    let id = "legacypasswordaaaaaaaaaaaaaaaaaa";
    legacy_put(&env, id, "protected.txt", "secret", b"payload");
    let router = api_router(&env);
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{id}/unlock"),
        Bytes::from_static(br#"{"password":"wrong"}"#),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 401, "access_denied");
    let (status, _, unlock) = simple_call(
        &router,
        "POST",
        &format!("/api/v1/files/{id}/unlock"),
        Bytes::from_static(br#"{"password":"secret"}"#),
        &[("Content-Type", "application/json")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let unlock = json_body(&unlock);
    assert!(unlock["expires_at"].as_str().unwrap().ends_with('Z'));

    let (status, _, metadata) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let metadata = json_body(&metadata);
    assert_eq!(metadata["password_protected"], true);
    assert_eq!(metadata["encryption"], "server_side_aes_256_gcm");
    assert_eq!(metadata["name"], "protected.txt");

    for method in ["DELETE"] {
        let (status, headers, bytes) = simple_call(
            &router,
            method,
            &format!("/api/v1/files/{id}"),
            Body::empty(),
            &[("Authorization", "Bearer anything")],
        )
        .await;
        assert_json_error(status, &headers, &bytes, 401, "access_denied");
    }
    let (status, _, _) = simple_call(
        &router,
        "DELETE",
        "/api/v1/files/invalid",
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn legacy_download_content_disposition_matches_go_formatting() {
    let env = build_env();
    let router = api_router(&env);
    let names = [
        (
            "legacyplainaaaaaaaaaaaaaaaaaaaaa",
            "plain.txt",
            "attachment; filename=plain.txt",
        ),
        (
            "legacyquotedaaaaaaaaaaaaaaaaaaaa",
            "my file \"q\".txt",
            "attachment; filename=\"my file \\\"q\\\".txt\"",
        ),
        (
            "legacybackslashaaaaaaaaaaaaaaaaa",
            "a\\b",
            "attachment; filename=\"a\\\\b\"",
        ),
        (
            "legacyunicodeaaaaaaaaaaaaaaaaaaa",
            "файл 1*.txt",
            "attachment; filename*=utf-8''%D1%84%D0%B0%D0%B9%D0%BB%201%2A.txt",
        ),
        (
            "legacypercentaaaaaaaaaaaaaaaaaaa",
            "it's 100%.txt",
            "attachment; filename=\"it's 100%.txt\"",
        ),
        (
            "legacyemptyaaaaaaaaaaaaaaaaaaaaa",
            "",
            "attachment; filename=\"\"",
        ),
    ];
    for (id, name, expected) in names {
        legacy_put(&env, id, name, "", b"plain");
        let (status, headers, body) = simple_call(
            &router,
            "GET",
            &format!("/api/v1/files/{id}/download"),
            Body::empty(),
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{name}");
        assert_eq!(header(&headers, "content-disposition"), expected, "{name}");
        assert_eq!(header(&headers, "content-type"), "application/octet-stream");
        assert_eq!(header(&headers, "content-length"), "5");
        assert_eq!(body, b"plain");
    }
}

#[tokio::test]
async fn legacy_tampered_blob_maps_to_internal_error_and_logs() {
    let env = build_env();
    let id = "legacytamperedaaaaaaaaaaaaaaaaaa";
    let blob = legacy_put(&env, id, "doc.txt", "", b"real payload");
    let blob_path = env.root.path().join("files").join(id).join("blob");
    let mut tampered = blob;
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(&blob_path)
        .expect("open blob");
    file.write_all(&tampered).expect("tamper");
    file.sync_all().expect("sync");
    drop(file);

    let (logger, captured) = Logger::buffer();
    let router = api_with(
        &env,
        "http://localhost:8080",
        logger,
        Vec::new(),
        Arc::new(RateLimiter::new()),
    );
    let (status, headers, bytes) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}/download"),
        Body::empty(),
        &[],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 500, "internal_error");
    let logs = String::from_utf8(captured.lock().unwrap().clone()).expect("utf8 logs");
    assert!(logs.contains("\"level\":\"ERROR\""), "{logs}");
    assert!(logs.contains("operation failed"), "{logs}");
    for line in logs.lines() {
        let parsed: Value = serde_json::from_str(line).expect("json log");
        assert!(parsed.get("time").is_some());
    }
}

#[tokio::test]
async fn quota_exhaustion_returns_storage_full_and_cleans_staging() {
    let env = build_env_with(80, 1024, 2, true);
    let router = api_router(&env);
    let payload = e2ee_payload(64);
    let (status, _, _) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, headers, value) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status.as_u16(), 507, "{value}");
    assert_eq!(value["error"], "storage_full");
    assert_api_headers(&headers);
    assert_eq!(env.staging_entries(), 0);
    assert_eq!(env.stored_files(), 1);
}

#[tokio::test]
async fn busy_maps_to_503_with_retry_after() {
    let env = build_env_with(1 << 20, 4096, 2, true);
    let router = api_router(&env);
    let mut stalled = Vec::new();
    for _ in 0..2 {
        let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(1);
        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        });
        let body = Body::from_stream(stream);
        let mut headers = upload_headers();
        headers.push(("Content-Length", "1000"));
        let request = request("POST", "/api/v1/files", body, &headers);
        let router_clone = router.clone();
        let handle = tokio::spawn(async move { collect(call(&router_clone, request).await).await });
        tx.send(Ok(Bytes::from_static(b"SDENC001")))
            .await
            .expect("send magic");
        stalled.push((tx, handle));
    }
    let deadline = tokio::time::Instant::now() + StdDuration::from_secs(5);
    while env.staging_entries() < 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "uploads did not stage"
        );
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    let payload = e2ee_payload(64);
    let (status, headers, value) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status.as_u16(), 503, "{value}");
    assert_eq!(value["error"], "busy");
    assert_eq!(header(&headers, "retry-after"), "5");
    assert_api_headers(&headers);
    for (tx, handle) in stalled {
        drop(tx);
        handle.abort();
        let _ = handle.await;
    }
    let deadline = tokio::time::Instant::now() + StdDuration::from_secs(5);
    while env.staging_entries() != 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "staging not cleaned"
        );
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    let (status, _, _) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn cancelled_upload_does_not_publish_and_releases_slot() {
    let env = build_env_with(1 << 20, 4096, 1, true);
    let router = api_router(&env);
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(1);
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    let body = Body::from_stream(stream);
    let request = request(
        "POST",
        "/api/v1/files",
        body,
        &[
            ("Content-Type", "application/octet-stream"),
            ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
            ("Content-Length", "1000"),
        ],
    );
    let router_clone = router.clone();
    let handle = tokio::spawn(async move { call(&router_clone, request).await });
    tx.send(Ok(Bytes::from_static(b"SDENC001")))
        .await
        .expect("send magic");
    let deadline = tokio::time::Instant::now() + StdDuration::from_secs(5);
    while env.staging_entries() == 0 {
        assert!(tokio::time::Instant::now() < deadline, "upload not staged");
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    handle.abort();
    let _ = handle.await;
    drop(tx);
    let deadline = tokio::time::Instant::now() + StdDuration::from_secs(5);
    while env.staging_entries() != 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "cancelled upload leaked staging"
        );
        tokio::time::sleep(StdDuration::from_millis(5)).await;
    }
    assert_eq!(env.stored_files(), 0);
    let payload = e2ee_payload(64);
    let (status, _, _) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn body_stream_error_maps_to_internal_and_cleans() {
    let env = build_env();
    let router = api_router(&env);
    let stream = futures_util::stream::unfold(0u8, |state| async move {
        if state == 0 {
            Some((Ok::<_, std::io::Error>(Bytes::from_static(b"SDENC001")), 1))
        } else if state == 1 {
            Some((Err(std::io::Error::other("body failed")), 2))
        } else {
            None
        }
    });
    let (status, headers, bytes) = simple_call(
        &router,
        "POST",
        "/api/v1/files",
        Body::from_stream(stream),
        &[
            ("Content-Type", "application/octet-stream"),
            ("X-Sendly-Encryption", "e2ee_aes_256_gcm_v1"),
        ],
    )
    .await;
    assert_json_error(status, &headers, &bytes, 500, "internal_error");
    assert_eq!(env.staging_entries(), 0);
}

#[tokio::test]
async fn full_stack_security_headers_and_api_csp_override() {
    let env = build_env();
    let router = web::new(api_router(&env), true);
    let (status, headers, bytes) =
        simple_call(&router, "GET", "/api/v1/config", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-security-policy"), API_CSP);
    assert_eq!(header(&headers, "cache-control"), "no-store");
    assert!(!header(&headers, "content-security-policy").contains("script-src"));
    assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
    assert_eq!(header(&headers, "referrer-policy"), "no-referrer");
    assert_eq!(header(&headers, "x-frame-options"), "DENY");
    assert_eq!(
        header(&headers, "permissions-policy"),
        "camera=(), microphone=(), geolocation=()"
    );
    assert_eq!(
        header(&headers, "cross-origin-resource-policy"),
        "same-origin"
    );
    assert_eq!(
        header(&headers, "strict-transport-security"),
        "max-age=31536000"
    );
    assert_eq!(
        header(&headers, "content-type"),
        "application/json; charset=utf-8"
    );
    assert!(!bytes.is_empty());

    let (status, headers, _bytes) =
        simple_call(&router, "GET", "/api/v1/unknown", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(header(&headers, "content-security-policy"), API_CSP);
    assert_eq!(header(&headers, "x-content-type-options"), "nosniff");

    let (status, headers, _) = simple_call(&router, "GET", "/", Body::empty(), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(header(&headers, "content-security-policy")
        .contains("script-src 'self' 'wasm-unsafe-eval'"));
    assert!(!header(&headers, "content-security-policy").contains("sandbox"));
    assert_eq!(header(&headers, "x-content-type-options"), "nosniff");
    assert_eq!(
        header(&headers, "cross-origin-resource-policy"),
        "same-origin"
    );
}

#[tokio::test]
async fn e2ee_only_service_serves_uploads_and_metadata_without_vault() {
    let env = build_env_with(1 << 20, 1024, 2, false);
    let router = api_router(&env);
    let payload = e2ee_payload(64);
    let (status, _, created) = create_e2ee(&router, &payload, &[]).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["file"]["id"].as_str().unwrap();
    let (status, _, body) = simple_call(
        &router,
        "GET",
        &format!("/api/v1/files/{id}/download"),
        Body::empty(),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, payload);
}
