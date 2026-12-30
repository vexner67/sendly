//! Static frontend adapter and outer security-header wrapper.
//!
//! Assets are embedded at compile time from `backend/assets/`. The wrapper adds
//! the document/general security headers to every response while preserving the
//! stricter API CSP already set by the API adapter.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::OnceLock;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode};
use axum::middleware::{self, Next};
use axum::Router;
use base64::Engine as _;
use include_dir::{include_dir, Dir, DirEntry};
use sha2::{Digest, Sha256};
use tower::ServiceExt as _;

static EMBEDDED_DIR: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/assets");

/// Content security policy for HTML documents and non-API responses.
pub const DOCUMENT_CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self'; connect-src 'self'; worker-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'self'";

struct EmbeddedAsset {
    name: &'static str,
    data: &'static [u8],
    etag: String,
}

static ASSET_MAP: OnceLock<HashMap<&'static str, EmbeddedAsset>> = OnceLock::new();

fn assets() -> &'static HashMap<&'static str, EmbeddedAsset> {
    ASSET_MAP.get_or_init(|| {
        let mut map = HashMap::new();
        collect_assets(&EMBEDDED_DIR, &mut map);
        map
    })
}

fn collect_assets(dir: &'static Dir<'static>, map: &mut HashMap<&'static str, EmbeddedAsset>) {
    for entry in dir.entries() {
        match entry {
            DirEntry::File(file) => insert_asset(file, map),
            DirEntry::Dir(subdir) => {
                if !basename(subdir.path().to_str().unwrap_or("")).starts_with('.') {
                    collect_assets(subdir, map);
                }
            }
        }
    }
}

fn insert_asset(
    file: &'static include_dir::File<'static>,
    map: &mut HashMap<&'static str, EmbeddedAsset>,
) {
    let Some(name) = file.path().to_str() else {
        return;
    };
    if basename(name).starts_with('.') {
        return;
    }
    let data = file.contents();
    map.insert(
        name,
        EmbeddedAsset {
            name,
            data,
            etag: asset_etag(data),
        },
    );
}

fn asset_etag(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    format!(
        "\"sha256-{}\"",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
    )
}

/// Returns a snapshot of the embedded non-hidden assets with their relative names.
pub fn asset_snapshot() -> Vec<(&'static str, &'static [u8])> {
    let mut snapshot: Vec<_> = assets()
        .values()
        .map(|asset| (asset.name, asset.data))
        .collect();
    snapshot.sort_by_key(|(name, _)| *name);
    snapshot
}

/// Returns the content type used for an embedded asset path.
pub fn asset_content_type(name: &str) -> String {
    let file_name = basename(name);
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("wasm") => "application/wasm".to_string(),
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8".to_string(),
        Some("css") => "text/css; charset=utf-8".to_string(),
        Some("ttf") => "font/ttf".to_string(),
        Some("woff2") => "font/woff2".to_string(),
        Some("txt") => "text/plain; charset=utf-8".to_string(),
        _ => mime_guess::from_path(file_name)
            .first_raw()
            .map(str::to_string)
            .unwrap_or_else(|| "application/octet-stream".to_string()),
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Wraps an API router with static web serving and outer security headers.
pub fn new(api: Router, secure: bool) -> Router {
    let dispatch = Router::new()
        .fallback(move |request: Request<Body>| {
            let api = api.clone();
            async move { dispatch_request(api, request).await }
        })
        .layer(middleware::from_fn_with_state(secure, outer_headers));
    dispatch
}

async fn dispatch_request(api: Router, request: Request<Body>) -> Response<Body> {
    let path = request.uri().path().to_string();
    if is_api_path(&path) {
        return match api.oneshot(request).await {
            Ok(response) => response,
            Err(never) => match never {},
        };
    }
    serve_web(request, &path)
}

fn is_api_path(path: &str) -> bool {
    path.starts_with("/api/") || path == "/healthz" || path == "/readyz"
}

async fn outer_headers(
    State(secure): State<bool>,
    request: Request<Body>,
    next: Next,
) -> Response<Body> {
    let mut response = next.run(request).await;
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
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers
        .entry("content-security-policy")
        .or_insert_with(|| HeaderValue::from_static(DOCUMENT_CSP));
    if secure {
        headers.insert(
            "strict-transport-security",
            HeaderValue::from_static("max-age=31536000"),
        );
    }
    response
}

fn serve_web(request: Request<Body>, path: &str) -> Response<Body> {
    if !matches!(request.method(), &Method::GET | &Method::HEAD) {
        return plain_not_found(false);
    }
    let is_head = request.method() == Method::HEAD;
    if path == "/" {
        return document_response(StatusCode::OK, is_head);
    }
    if let Some(id) = path.strip_prefix("/f/") {
        if !id.is_empty() && !id.contains('/') {
            let status = if valid_file_id(id) {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            };
            return document_response(status, is_head);
        }
        return catch_all(is_head);
    }
    if let Some(asset_path) = path.strip_prefix("/assets/") {
        return asset_route(asset_path, request.headers(), is_head);
    }
    catch_all(is_head)
}

fn valid_file_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn valid_fs_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\0')
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn asset_route(path: &str, headers: &HeaderMap, is_head: bool) -> Response<Body> {
    if !valid_fs_path(path) {
        return plain_not_found(is_head);
    }
    let name = basename(path);
    if name == "index.html" || name.starts_with('.') {
        return plain_not_found(is_head);
    }
    let Some(asset) = assets().get(path) else {
        return plain_not_found(is_head);
    };
    asset_response(asset, headers, is_head)
}

fn document_response(status: StatusCode, is_head: bool) -> Response<Body> {
    let Some(index) = assets().get("index.html") else {
        return plain_not_found(is_head);
    };
    let mut response = Response::new(if is_head {
        Body::empty()
    } else {
        Body::from(index.data)
    });
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert("cache-control", HeaderValue::from_static("no-store"));
    if let Ok(length) = HeaderValue::from_str(&index.data.len().to_string()) {
        headers.insert("content-length", length);
    }
    response
}

fn catch_all(is_head: bool) -> Response<Body> {
    document_response(StatusCode::NOT_FOUND, is_head)
}

fn plain_not_found(is_head: bool) -> Response<Body> {
    plain_text_response(StatusCode::NOT_FOUND, "404 page not found\n", is_head)
}

fn range_not_satisfiable(is_head: bool) -> Response<Body> {
    plain_text_response(
        StatusCode::RANGE_NOT_SATISFIABLE,
        "invalid range\n",
        is_head,
    )
}

fn plain_text_response(status: StatusCode, body: &'static str, is_head: bool) -> Response<Body> {
    let mut response = Response::new(if is_head {
        Body::empty()
    } else {
        Body::from(body)
    });
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    if let Ok(length) = HeaderValue::from_str(&body.len().to_string()) {
        headers.insert("content-length", length);
    }
    response
}

enum RangeResult {
    Full,
    Partial { start: usize, end: usize },
    Invalid,
}

fn asset_response(asset: &EmbeddedAsset, headers: &HeaderMap, is_head: bool) -> Response<Body> {
    if if_none_match(headers, &asset.etag) {
        return not_modified(asset);
    }
    let requested = headers
        .get("range")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    match parse_range_header(requested, asset.data.len()) {
        RangeResult::Invalid => range_not_satisfiable(is_head),
        RangeResult::Full => {
            asset_bytes_response(asset, StatusCode::OK, (0, asset.data.len()), None, is_head)
        }
        RangeResult::Partial { start, end } => {
            let content_range = format!("bytes {start}-{end}/{}", asset.data.len());
            asset_bytes_response(
                asset,
                StatusCode::PARTIAL_CONTENT,
                (start, end + 1),
                Some(content_range),
                is_head,
            )
        }
    }
}

fn asset_bytes_response(
    asset: &EmbeddedAsset,
    status: StatusCode,
    (start, end): (usize, usize),
    content_range: Option<String>,
    is_head: bool,
) -> Response<Body> {
    let slice = &asset.data[start..end];
    let mut response = Response::new(if is_head {
        Body::empty()
    } else {
        Body::from(slice)
    });
    *response.status_mut() = status;
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&asset_content_type(asset.name)) {
        headers.insert("content-type", value);
    }
    headers.insert("cache-control", HeaderValue::from_static("no-cache"));
    if let Ok(value) = HeaderValue::from_str(&asset.etag) {
        headers.insert("etag", value);
    }
    headers.insert("accept-ranges", HeaderValue::from_static("bytes"));
    if let Ok(value) = HeaderValue::from_str(&slice.len().to_string()) {
        headers.insert("content-length", value);
    }
    if let Some(content_range) = content_range {
        if let Ok(value) = HeaderValue::from_str(&content_range) {
            headers.insert("content-range", value);
        }
    }
    response
}

fn unknown_length_empty_body() -> Body {
    Body::from_stream(futures_util::stream::empty::<
        Result<axum::body::Bytes, Infallible>,
    >())
}

fn not_modified(asset: &EmbeddedAsset) -> Response<Body> {
    let mut response = Response::new(unknown_length_empty_body());
    *response.status_mut() = StatusCode::NOT_MODIFIED;
    let headers = response.headers_mut();
    headers.insert("cache-control", HeaderValue::from_static("no-cache"));
    if let Ok(value) = HeaderValue::from_str(&asset.etag) {
        headers.insert("etag", value);
    }
    response
}

fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    let Some(value) = headers
        .get("if-none-match")
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    if_none_match_value(value, etag)
}

fn if_none_match_value(mut text: &str, etag: &str) -> bool {
    loop {
        text = text.trim();
        if text.is_empty() {
            return false;
        }
        if let Some(rest) = text.strip_prefix(',') {
            text = rest;
            continue;
        }
        if text.starts_with('*') {
            return true;
        }
        let Some((candidate, rest)) = scan_etag(text) else {
            return false;
        };
        if weak_etag_match(candidate, etag) {
            return true;
        }
        text = rest;
    }
}

fn scan_etag(text: &str) -> Option<(&str, &str)> {
    let start = if text.starts_with("W/") { 2 } else { 0 };
    let bytes = text.as_bytes();
    if bytes.len() < start + 2 || bytes[start] != b'"' {
        return None;
    }
    for index in start + 1..bytes.len() {
        let byte = bytes[index];
        if byte == b'"' {
            return Some((&text[..=index], &text[index + 1..]));
        }
        let allowed = byte == 0x21 || (0x23..=0x7e).contains(&byte) || byte >= 0x80;
        if !allowed {
            return None;
        }
    }
    None
}

fn weak_etag_match(left: &str, right: &str) -> bool {
    let left = left.strip_prefix("W/").unwrap_or(left);
    let right = right.strip_prefix("W/").unwrap_or(right);
    left == right
}

fn parse_range_header(value: &str, size: usize) -> RangeResult {
    if value.is_empty() {
        return RangeResult::Full;
    }
    let Some(spec) = value.strip_prefix("bytes=") else {
        return RangeResult::Invalid;
    };
    let parts: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() > 1 {
        return RangeResult::Full;
    }
    let Some(part) = parts.first() else {
        return RangeResult::Full;
    };
    parse_single_range(part, size)
}

fn parse_single_range(spec: &str, size: usize) -> RangeResult {
    let Some((start_text, end_text)) = spec.split_once('-') else {
        return RangeResult::Invalid;
    };
    let start_text = start_text.trim();
    let end_text = end_text.trim();
    let size_i = match i64::try_from(size) {
        Ok(value) => value,
        Err(_) => return RangeResult::Invalid,
    };
    if start_text.is_empty() {
        return parse_suffix_range(end_text, size_i);
    }
    let Some(start) = parse_nonnegative(start_text) else {
        return RangeResult::Invalid;
    };
    if start >= size_i {
        return RangeResult::Invalid;
    }
    let end = if end_text.is_empty() {
        size_i - 1
    } else {
        let Some(end) = parse_nonnegative(end_text) else {
            return RangeResult::Invalid;
        };
        if start > end {
            return RangeResult::Invalid;
        }
        end.min(size_i - 1)
    };
    RangeResult::Partial {
        start: start as usize,
        end: end as usize,
    }
}

fn parse_suffix_range(end_text: &str, size: i64) -> RangeResult {
    if end_text.is_empty() || end_text.starts_with('-') {
        return RangeResult::Invalid;
    }
    let Some(suffix) = parse_nonnegative(end_text) else {
        return RangeResult::Invalid;
    };
    if suffix == 0 || size == 0 {
        return RangeResult::Invalid;
    }
    let suffix = suffix.min(size);
    RangeResult::Partial {
        start: (size - suffix) as usize,
        end: (size - 1) as usize,
    }
}

fn parse_nonnegative(text: &str) -> Option<i64> {
    text.parse::<i64>().ok().filter(|value| *value >= 0)
}
