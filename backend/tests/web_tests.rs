use std::sync::OnceLock;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Request, Response, StatusCode};
use axum::Router;
use sendly_backend::web;
use tower::ServiceExt as _;

const DOCUMENT_CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self'; connect-src 'self'; worker-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'self'";
const API_CSP: &str = "default-src 'none'; frame-ancestors 'none'; sandbox";

fn dummy_api() -> Router {
    Router::new().fallback(|request: Request<Body>| async move {
        let path = request.uri().path().to_string();
        let mut response = Response::new(Body::from(format!("api:{path}")));
        *response.status_mut() = StatusCode::OK;
        response.headers_mut().insert(
            "content-type",
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        response
            .headers_mut()
            .insert("content-security-policy", HeaderValue::from_static(API_CSP));
        response
            .headers_mut()
            .insert("cache-control", HeaderValue::from_static("no-store"));
        response
    })
}

fn dummy_api_status() -> Router {
    Router::new().fallback(|| async {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NO_CONTENT;
        response.headers_mut().insert(
            "content-security-policy",
            HeaderValue::from_static("default-src 'none'; sandbox"),
        );
        response
    })
}

async fn call(
    router: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(Body::empty()).expect("request");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("infallible router");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body")
        .to_vec();
    (status, headers, bytes)
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

fn snapshot() -> &'static Vec<(&'static str, &'static [u8])> {
    static SNAPSHOT: OnceLock<Vec<(&'static str, &'static [u8])>> = OnceLock::new();
    SNAPSHOT.get_or_init(web::asset_snapshot)
}

fn asset(name: &str) -> &'static [u8] {
    snapshot()
        .iter()
        .find(|(asset_name, _)| *asset_name == name)
        .map(|(_, bytes)| *bytes)
        .unwrap_or_else(|| panic!("missing embedded asset {name}"))
}

fn assert_document_policy(policy: &str) {
    assert!(!policy.contains("'unsafe-eval'"));
    assert!(policy.contains("script-src 'self' 'wasm-unsafe-eval'"));
    assert!(policy.contains("style-src 'self' 'unsafe-inline'"));
    assert!(policy.contains("connect-src 'self'") && policy.contains("img-src 'self'"));
    assert!(!policy.contains("http:") && !policy.contains("https:"));
    for directive in [
        "default-src 'none'",
        "font-src 'self'",
        "worker-src 'self'",
        "base-uri 'none'",
        "object-src 'none'",
        "frame-ancestors 'none'",
        "form-action 'self'",
    ] {
        assert!(
            policy.contains(directive),
            "missing {directive} in {policy}"
        );
    }
    assert_eq!(policy, DOCUMENT_CSP);
}

fn assert_outer_headers(headers: &HeaderMap, secure: bool) {
    assert_eq!(header(headers, "x-content-type-options"), "nosniff");
    assert_eq!(header(headers, "referrer-policy"), "no-referrer");
    assert_eq!(header(headers, "x-frame-options"), "DENY");
    assert_eq!(
        header(headers, "permissions-policy"),
        "camera=(), microphone=(), geolocation=()"
    );
    assert_eq!(
        header(headers, "cross-origin-resource-policy"),
        "same-origin"
    );
    if secure {
        assert_eq!(
            header(headers, "strict-transport-security"),
            "max-age=31536000"
        );
    } else {
        assert!(headers.get("strict-transport-security").is_none());
    }
}

#[test]
fn embedded_asset_map_excludes_directories_dot_files_and_matches_frontend() {
    let names: Vec<&str> = snapshot().iter().map(|(name, _)| *name).collect();
    assert!(names.contains(&"index.html"));
    assert!(names.contains(&"app.js"));
    assert!(names.contains(&"app_bg.wasm"));
    assert!(names.contains(&"boot.js"));
    assert!(names.contains(&"boot.css"));
    assert!(names.contains(&"favicon.svg"));
    assert!(names.contains(&"sendly-logo.svg"));
    assert!(!names.contains(&".keep"));
    assert!(!names
        .iter()
        .any(|name| name.starts_with('.') || name.ends_with('/')));
    assert!(names.contains(&"ui.js"));
    assert!(names.contains(&"app.css"));
    assert!(!names.iter().any(|name| name.starts_with("snippets/")));
}

#[test]
fn sendly_brand_mark_and_favicon_use_the_vexner_logo_artwork() {
    let logo = embedded_text("sendly-logo.svg");
    assert!(logo.contains("viewBox=\"0 0 90 90\""));
    assert!(logo.contains("fill=\"currentColor\""));
    assert!(logo.contains("fill=\"#fd2127\""));
    assert!(logo.contains("M 81.265 10.427"));
    let favicon = embedded_text("favicon.svg");
    assert!(favicon.contains("fill=\"#fefefe\""));
    assert!(favicon.contains("fill=\"#fd2127\""));
    assert!(favicon.contains("fill=\"#080808\""));
    assert!(!favicon.contains("M2 3h20v6H8v4h14v14H2v-6h14v-4H2V3Z"));
    let ui = embedded_text("ui.js");
    assert!(ui.contains("viewBox=\"0 0 90 90\""));
    assert!(ui.contains("fill=\"#fd2127\""));
}

#[test]
fn rune_bridge_disables_browser_password_autofill() {
    let bridge = snapshot()
        .iter()
        .find(|(name, _)| name.ends_with("/bridge.js"))
        .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
        .expect("embedded Rune bridge");
    assert!(bridge.contains("password.type = 'text';"));
    assert!(bridge.contains("form.setAttribute('autocomplete', 'off');"));
    assert!(bridge.contains("setAttrIfChanged(field, 'autocomplete', 'off');"));
    assert!(bridge.contains("removeAttrIfPresent(field, 'name');"));
    assert!(!bridge.contains("password.autocomplete = 'current-password';"));
}

#[test]
fn embedded_ui_assets_are_lightweight_native_dom_bundle() {
    let wasm = asset("app_bg.wasm");
    assert!(
        wasm.len() < 2_000_000,
        "mobile Wasm bundle is {} bytes",
        wasm.len()
    );
    let glue = embedded_text("app.js");
    let ui = embedded_text("ui.js");
    assert!(!glue.contains("WebAssembly.Suspending"));
    assert!(!ui.contains("WebAssembly.Suspending"));
    assert!(!ui.contains("data-rune"));
    assert_eq!(
        web::asset_content_type("ui.js"),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        web::asset_content_type("app.css"),
        "text/css; charset=utf-8"
    );
}

#[test]
fn asset_content_types_match_go_contract() {
    assert_eq!(web::asset_content_type("app_bg.wasm"), "application/wasm");
    assert_eq!(
        web::asset_content_type("app.js"),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        web::asset_content_type("boot.css"),
        "text/css; charset=utf-8"
    );
    assert_eq!(web::asset_content_type("Inter-Regular.ttf"), "font/ttf");
    assert_eq!(
        web::asset_content_type("unknown.bin"),
        "application/octet-stream"
    );
    let text = web::asset_content_type("README.txt");
    assert!(text.starts_with("text/plain"), "{text}");
}

#[test]
fn no_forbidden_copy_in_embedded_text_assets() {
    for (name, bytes) in snapshot() {
        if !(name.ends_with(".html") || name.ends_with(".js") || name.ends_with(".css")) {
            continue;
        }
        let text = String::from_utf8_lossy(bytes);
        assert!(
            !text.contains('ё') && !text.contains('Ё'),
            "forbidden copy in {name}"
        );
    }
}

#[tokio::test]
async fn routes_and_policy() {
    let router = web::new(dummy_api_status(), true);
    let cases = [
        ("/", 200, "text/html"),
        ("/f/abcdefghijklmnopqrstuvwxyz123456", 200, "text/html"),
        ("/f/invalid", 404, "text/html"),
        ("/unknown", 404, "text/html"),
        ("/assets/app.js", 200, "javascript"),
        ("/assets/app_bg.wasm", 200, "application/wasm"),
        ("/assets/ui.js", 200, "javascript"),
        ("/assets/app.css", 200, "text/css"),
        ("/assets/boot.js", 200, "javascript"),
        ("/assets/boot.css", 200, "text/css"),
        ("/assets/favicon.svg", 200, "image/svg+xml"),
        ("/assets/sendly-logo.svg", 200, "image/svg+xml"),
        ("/assets/missing.js", 404, "text/plain"),
        ("/assets/", 404, "text/plain"),
        ("/assets/index.html", 404, "text/plain"),
        ("/api/v1/config", 204, ""),
        ("/healthz", 204, ""),
        ("/readyz", 204, ""),
    ];
    for (path, status, content_type) in cases {
        let (actual, headers, _) = call(&router, "GET", path, &[]).await;
        assert_eq!(actual.as_u16(), status, "{path}");
        assert!(
            header(&headers, "content-type").contains(content_type),
            "{path}: {:?}",
            headers
        );
        let policy = header(&headers, "content-security-policy");
        if path.starts_with("/api/") || path == "/healthz" || path == "/readyz" {
            assert_eq!(policy, "default-src 'none'; sandbox");
        } else {
            assert_document_policy(policy);
        }
        assert_outer_headers(&headers, true);
    }
    let (status, headers, _) = call(&router, "GET", "/api", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(header(&headers, "content-type").contains("text/html"));
    assert_document_policy(header(&headers, "content-security-policy"));
    assert_outer_headers(&headers, true);
}

#[tokio::test]
async fn api_csp_is_preserved_by_outer_wrapper() {
    let router = web::new(dummy_api(), true);
    let (status, headers, body) = call(&router, "GET", "/api/v1/config", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"api:/api/v1/config");
    assert_eq!(header(&headers, "content-security-policy"), API_CSP);
    assert_eq!(header(&headers, "cache-control"), "no-store");
    assert_outer_headers(&headers, true);
}

#[tokio::test]
async fn boot_document_has_no_inline_script_and_standard_headers() {
    let router = web::new(dummy_api(), false);
    for path in ["/", "/f/abcdefghijklmnopqrstuvwxyz123456"] {
        let (status, headers, body) = call(&router, "GET", path, &[]).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
        assert_eq!(header(&headers, "cache-control"), "no-store");
        assert!(headers.get("etag").is_none());
        assert_document_policy(header(&headers, "content-security-policy"));
        assert_outer_headers(&headers, false);
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("<script>"));
        assert!(!text.contains("javascript:"));
        assert!(text.contains("src=\"/assets/boot.js\""), "{text}");
        assert!(text.contains("href=\"/assets/boot.css\""), "{text}");
    }
}

#[tokio::test]
async fn html_is_never_cached_or_served_under_assets_and_404_body_is_index() {
    let router = web::new(dummy_api(), false);
    let index = asset("index.html");
    let (status, headers, body) = call(&router, "GET", "/unknown", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
    assert_eq!(header(&headers, "cache-control"), "no-store");
    assert!(headers.get("etag").is_none());
    assert_eq!(body, index);
    let (status, headers, _) = call(&router, "GET", "/f/invalid", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
    assert_eq!(header(&headers, "cache-control"), "no-store");
    assert!(headers.get("etag").is_none());
    for path in ["/assets/index.html", "/assets/"] {
        let (status, headers, body) = call(&router, "GET", path, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(
            header(&headers, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(body, b"404 page not found\n");
    }
    for path in [
        "/assets/../index.html",
        "/assets/./app.js",
        "/assets//app.js",
        "/assets/.keep",
        "/assets/foo/../app.js",
        "/assets/sub/.hidden",
    ] {
        let (status, headers, body) = call(&router, "GET", path, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(headers.get("location").is_none(), "{path}");
        assert_eq!(
            header(&headers, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(body, b"404 page not found\n");
    }
}

#[tokio::test]
async fn non_get_methods_on_web_routes_are_plain_404() {
    let router = web::new(dummy_api(), false);
    for (method, path) in [
        ("POST", "/"),
        ("PUT", "/f/abcdefghijklmnopqrstuvwxyz123456"),
        ("POST", "/assets/app.js"),
        ("DELETE", "/unknown"),
        ("PATCH", "/assets/"),
    ] {
        let (status, headers, body) = call(&router, method, path, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
        assert_eq!(
            header(&headers, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert_eq!(body, b"404 page not found\n");
        assert_outer_headers(&headers, false);
    }
}

#[tokio::test]
async fn asset_validators_conditional_requests_and_head() {
    let router = web::new(dummy_api(), false);
    let (status, headers, body) = call(&router, "GET", "/assets/app.js", &[]).await;
    assert_eq!(status, StatusCode::OK);
    let expected = asset("app.js");
    assert_eq!(body, expected);
    assert_eq!(
        header(&headers, "content-type"),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(header(&headers, "cache-control"), "no-cache");
    assert_eq!(header(&headers, "accept-ranges"), "bytes");
    assert_eq!(
        header(&headers, "content-length"),
        expected.len().to_string()
    );
    let etag = header(&headers, "etag").to_string();
    assert!(etag.starts_with("\"sha256-") && etag.ends_with('"'));
    assert!(!etag.starts_with("W/"));
    assert_eq!(etag.len(), "\"sha256-".len() + 43 + 1);

    let weak = format!("W/{etag}");
    let list = format!("\"other\", {etag}");
    for value in [etag.as_str(), weak.as_str(), list.as_str(), "*"] {
        let (status, headers, body) = call(
            &router,
            "GET",
            "/assets/app.js",
            &[("If-None-Match", value)],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_MODIFIED, "{value}");
        assert!(body.is_empty(), "{value}");
        assert!(headers.get("content-type").is_none(), "{value}");
        assert!(headers.get("content-length").is_none(), "{value}");
        assert_eq!(header(&headers, "etag"), etag, "{value}");
        assert_eq!(header(&headers, "cache-control"), "no-cache", "{value}");
        assert_outer_headers(&headers, false);
    }
    for value in ["\"other\"", "W/\"other\", \"another\"", ""] {
        let headers_to_send: Vec<(&str, &str)> = if value.is_empty() {
            vec![]
        } else {
            vec![("If-None-Match", value)]
        };
        let (status, _, body) = call(&router, "GET", "/assets/app.js", &headers_to_send).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(body, expected, "{value}");
    }

    let (status, headers, body) = call(&router, "HEAD", "/assets/app.js", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(header(&headers, "etag"), etag);
    assert_eq!(
        header(&headers, "content-length"),
        expected.len().to_string()
    );
    let (status, _, body) = call(
        &router,
        "HEAD",
        "/assets/app.js",
        &[("If-None-Match", &etag)],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());

    let (status, headers, body) = call(&router, "HEAD", "/", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
    assert_eq!(
        header(&headers, "content-length"),
        asset("index.html").len().to_string()
    );
    let (status, headers, body) = call(&router, "HEAD", "/f/invalid", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
    assert!(body.is_empty());
    let (status, headers, body) = call(&router, "HEAD", "/unknown", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(header(&headers, "content-type"), "text/html; charset=utf-8");
    assert!(body.is_empty());
    let (status, headers, body) = call(&router, "HEAD", "/assets/missing.js", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        header(&headers, "content-type"),
        "text/plain; charset=utf-8"
    );
    assert!(body.is_empty());
}

#[tokio::test]
async fn asset_single_ranges_multi_range_and_416() {
    let router = web::new(dummy_api(), true);
    let content = asset("app.js");
    let size = content.len();
    let (status, headers, body) =
        call(&router, "GET", "/assets/app.js", &[("Range", "bytes=0-4")]).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, content[..5]);
    assert_eq!(
        header(&headers, "content-range"),
        format!("bytes 0-4/{size}")
    );
    assert_eq!(header(&headers, "content-length"), "5");
    assert_eq!(
        header(&headers, "content-type"),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(header(&headers, "cache-control"), "no-cache");
    assert_eq!(header(&headers, "accept-ranges"), "bytes");
    assert_outer_headers(&headers, true);

    let (status, headers, body) =
        call(&router, "GET", "/assets/app.js", &[("Range", "bytes=10-")]).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, content[10..]);
    assert_eq!(
        header(&headers, "content-range"),
        format!("bytes 10-{}/{size}", size - 1)
    );

    let (status, _, body) = call(&router, "GET", "/assets/app.js", &[("Range", "bytes=-5")]).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, content[size - 5..]);

    let (status, headers, body) = call(
        &router,
        "GET",
        "/assets/app.js",
        &[("Range", "bytes=0-999999999")],
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, content);
    assert_eq!(
        header(&headers, "content-range"),
        format!("bytes 0-{}/{size}", size - 1)
    );

    for value in ["bytes=0-1, 4-5", "bytes=0-1,4-5"] {
        let (status, headers, body) =
            call(&router, "GET", "/assets/app.js", &[("Range", value)]).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(body, content);
        assert_eq!(header(&headers, "content-length"), size.to_string());
        assert!(headers.get("content-range").is_none());
    }

    let (etag, _, _) = {
        let (_, headers, _) = call(&router, "GET", "/assets/app.js", &[]).await;
        (header(&headers, "etag").to_string(), (), ())
    };
    let (status, _, body) = call(
        &router,
        "GET",
        "/assets/app.js",
        &[("Range", "bytes=0-4"), ("If-None-Match", &etag)],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());

    for value in [
        "bytes=999999999-",
        "bytes=abc",
        "bytes=5-2",
        "items=0-1",
        "bytes=-",
        "bytes=1-2-3",
    ] {
        let (status, headers, body) =
            call(&router, "GET", "/assets/app.js", &[("Range", value)]).await;
        assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE, "{value}");
        assert_eq!(body, b"invalid range\n", "{value}");
        assert_eq!(
            header(&headers, "content-type"),
            "text/plain; charset=utf-8"
        );
        assert!(headers.get("etag").is_none(), "{value}");
        assert!(headers.get("cache-control").is_none(), "{value}");
        assert_outer_headers(&headers, true);
    }

    let (status, headers, body) =
        call(&router, "HEAD", "/assets/app.js", &[("Range", "bytes=0-4")]).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert!(body.is_empty());
    assert_eq!(header(&headers, "content-length"), "5");
}

#[tokio::test]
async fn web_queries_are_ignored() {
    let router = web::new(dummy_api(), false);
    let (status, headers, _) = call(&router, "GET", "/?x=1", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "cache-control"), "no-store");
    let (status, _, body) = call(&router, "GET", "/assets/app.js?cache=bust", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, asset("app.js"));
    let (status, _, _) = call(
        &router,
        "GET",
        "/f/abcdefghijklmnopqrstuvwxyz123456?x=1",
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn ttf_asset_is_served_with_font_type_when_present() {
    if !snapshot()
        .iter()
        .any(|(name, _)| *name == "Inter-Regular.ttf")
    {
        return;
    }
    let router = web::new(dummy_api(), false);
    let (status, headers, body) = call(&router, "GET", "/assets/Inter-Regular.ttf", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-type"), "font/ttf");
    assert_eq!(body, asset("Inter-Regular.ttf"));
}

const WEBSITE_FONTS: [&str; 14] = [
    "inter-latin-BsVPJDxa.woff2",
    "inter-rest-iSi_SaK4.woff2",
    "openmono-bold-cyrillic-CpML9xiL.woff2",
    "openmono-bold-italic-cyrillic-DPPb36C4.woff2",
    "openmono-bold-italic-latin-rxJsKvFs.woff2",
    "openmono-bold-italic-rest-ECiqbOPf.woff2",
    "openmono-bold-latin-BHV4giTj.woff2",
    "openmono-bold-rest-CRusnzAK.woff2",
    "openmono-italic-cyrillic-BJdJBSVy.woff2",
    "openmono-italic-latin-BgdIsUHK.woff2",
    "openmono-italic-rest-pYTnr5Fc.woff2",
    "openmono-regular-cyrillic-qXkJFDA6.woff2",
    "openmono-regular-latin-Dt1DA-0c.woff2",
    "openmono-regular-rest-DDHszPfm.woff2",
];

fn embedded_text(name: &str) -> String {
    String::from_utf8(asset(name).to_vec()).expect("utf-8 embedded asset")
}

#[test]
fn website_font_subsets_are_embedded_and_served_byte_exact() {
    let names: Vec<&str> = snapshot().iter().map(|(name, _)| *name).collect();
    for font in WEBSITE_FONTS {
        let asset_name = format!("fonts/{font}");
        assert!(names.contains(&asset_name.as_str()), "missing {asset_name}");
        let bytes = asset(&asset_name);
        assert!(bytes.starts_with(b"wOF2"), "{asset_name} is not WOFF2");
    }
    assert_eq!(
        web::asset_content_type("fonts/openmono-regular-latin-Dt1DA-0c.woff2"),
        "font/woff2"
    );
}

#[tokio::test]
async fn website_font_assets_route_with_font_woff2_and_are_byte_exact() {
    let router = web::new(dummy_api(), false);
    for font in WEBSITE_FONTS {
        let path = format!("/assets/fonts/{font}");
        let (status, headers, body) = call(&router, "GET", &path, &[]).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(header(&headers, "content-type"), "font/woff2", "{path}");
        assert_eq!(header(&headers, "cache-control"), "no-cache", "{path}");
        assert_eq!(body, asset(&format!("fonts/{font}")), "{path}");
        assert_outer_headers(&headers, false);
    }
}

#[tokio::test]
async fn opencode_mit_notice_is_embedded_and_served() {
    let notice = embedded_text("fonts/OpenCode-LICENSE.txt");
    assert!(notice.starts_with("MIT License\n"));
    assert!(notice.contains("Copyright (c) 2025 opencode"));
    assert!(notice.contains("Permission is hereby granted, free of charge"));
    assert!(notice.contains("THE SOFTWARE IS PROVIDED \"AS IS\""));
    let router = web::new(dummy_api(), false);
    let (status, headers, body) =
        call(&router, "GET", "/assets/fonts/OpenCode-LICENSE.txt", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        header(&headers, "content-type"),
        "text/plain; charset=utf-8"
    );
    assert_eq!(body, asset("fonts/OpenCode-LICENSE.txt"));
}

#[tokio::test]
async fn openmono_ofl_notice_is_embedded_and_served() {
    let notice = embedded_text("fonts/OpenMono-OFL.txt");
    assert!(notice.contains("SIL OPEN FONT LICENSE Version 1.1"));
    assert!(notice.contains("Copyright (c) 2015-2026, Renzhi Li"));
    assert!(notice.contains("Copyright (c) 2025, Ahmed Hatem"));
    assert!(notice.contains("Copyright (c) 2026, Anomaly."));
    assert!(notice.contains("The font declares no Reserved Font Name."));
    let router = web::new(dummy_api(), false);
    let (status, headers, body) = call(&router, "GET", "/assets/fonts/OpenMono-OFL.txt", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        header(&headers, "content-type"),
        "text/plain; charset=utf-8"
    );
    assert_eq!(body, asset("fonts/OpenMono-OFL.txt"));
}

#[test]
fn boot_document_copies_reference_shell_head_and_marks_ru_language() {
    let html = embedded_text("index.html");
    assert!(html.starts_with("<!doctype html>") || html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"), "{html}");
    assert!(html.contains(
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">"
    ));
    assert!(
        html.contains("<meta name=\"apple-mobile-web-app-status-bar-style\" content=\"default\">")
    );
    assert!(html.contains(
        "<meta name=\"theme-color\" content=\"#fbfbfb\" media=\"(prefers-color-scheme: light)\">"
    ));
    assert!(html.contains(
        "<meta name=\"theme-color\" content=\"#0c0c0c\" media=\"(prefers-color-scheme: dark)\">"
    ));
    assert!(html.contains("<meta name=\"color-scheme\" content=\"light dark\">"));
}

#[test]
fn boot_document_has_reference_boot_shell_status_and_assets() {
    let html = embedded_text("index.html");
    assert!(html.contains("<div id=\"app\">"));
    assert!(html.contains("data-site"));
    assert!(html.contains("data-page=\"home\""));
    assert!(html.contains("id=\"boot-status\""));
    assert!(html.contains("role=\"status\""));
    assert!(html.contains("aria-live=\"polite\""));
    assert!(html.contains("<main id=\"boot-status\" role=\"status\" aria-live=\"polite\"></main>"));
    assert!(!html.contains("Загрузка…"));
    assert!(html.contains("<title>Sendly</title>"));
    assert!(
        html.contains("<link rel=\"icon\" type=\"image/svg+xml\" href=\"/assets/favicon.svg\">")
    );
    assert!(html.contains("href=\"/assets/boot.css\""));
    assert!(!html.contains("href=\"/assets/app.css\""));
    assert!(html.contains("src=\"/assets/boot.js\""));
    assert!(!html.contains("<script>") && !html.contains("<style"));
}

#[test]
fn boot_document_preloads_local_fonts_without_external_urls() {
    let html = embedded_text("index.html");
    assert!(!html.contains("http://") && !html.contains("https://"));
    assert!(!html.contains("javascript:"));
    for font in [
        "inter-latin-BsVPJDxa.woff2",
        "openmono-regular-latin-Dt1DA-0c.woff2",
        "openmono-regular-cyrillic-qXkJFDA6.woff2",
    ] {
        assert!(
            html.contains(&format!(
                "<link rel=\"preload\" href=\"/assets/fonts/{font}\" as=\"font\" type=\"font/woff2\" crossorigin>"
            )),
            "missing preload {font} in {html}"
        );
    }
}

#[test]
fn boot_stylesheet_references_local_website_fonts_only() {
    let css = embedded_text("boot.css");
    assert!(
        !css.contains("/_build/assets/"),
        "raw build path in boot css"
    );
    assert!(!css.contains("http://") && !css.contains("https://"));
    assert!(!css.contains("@import"));
    for font in WEBSITE_FONTS {
        assert!(
            css.contains(&format!("/assets/fonts/{font}")),
            "missing font url {font}"
        );
    }
    assert!(css.contains("unicode-range:U+300-301,U+400-52F,U+A64C-A64D"));
    assert!(css.contains("font-display:swap"));
    assert!(css.contains("font-display:optional"));
}

#[test]
fn boot_stylesheet_extracts_reference_shell_home_tokens_and_boot_status() {
    let css = embedded_text("boot.css");
    assert!(css.contains("--grey-1:light-dark(#fbfbfb,#0c0c0c)"));
    assert!(css.contains("--grey-2:light-dark(#fff,#161616)"));
    assert!(css.contains("--bg:var(--grey-1)"));
    assert!(css.contains("--edge:1.5rem"));
    assert!(css.contains("--gutter:1rem"));
    assert!(css.contains("--page-max:1728px"));
    assert!(css.contains("html:has([data-site]){color-scheme:light dark;background-color:light-dark(#fbfbfb,#0c0c0c)}"));
    assert!(css.contains("[data-page=home]"));
    assert!(css.contains("--hero-size:clamp(2.25rem, 4.4vw, 4rem)"));
    assert!(css.contains("#boot-status"));
    assert!(css.contains("var(--edge)"));
    assert!(css.contains("var(--gutter)"));
}

#[tokio::test]
async fn boot_stylesheet_and_font_notice_are_served_from_document_routes() {
    let router = web::new(dummy_api(), false);
    let (status, headers, body) = call(&router, "GET", "/assets/boot.css", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-type"), "text/css; charset=utf-8");
    assert_eq!(body, asset("boot.css"));
    let (status, headers, body) = call(
        &router,
        "HEAD",
        "/assets/fonts/openmono-regular-cyrillic-qXkJFDA6.woff2",
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-type"), "font/woff2");
    assert!(body.is_empty());
}
