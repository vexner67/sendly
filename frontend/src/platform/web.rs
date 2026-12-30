use super::{FetchRequest, FetchResponse};
use crate::model::ApiError;
use js_sys::{Array, Reflect, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    window, AbortController, Blob, BlobPropertyBag, Headers, HtmlAnchorElement, RequestCache,
    RequestCredentials, RequestInit, RequestMode, RequestRedirect, Response, Url,
};

#[derive(Clone)]
pub struct CancelHandle {
    controller: AbortController,
}

impl CancelHandle {
    pub fn new() -> Self {
        Self {
            controller: AbortController::new().expect("AbortController is available"),
        }
    }

    pub fn abort(&self) {
        self.controller.abort();
    }
}

fn js_error_name(error: &wasm_bindgen::JsValue) -> Option<String> {
    Reflect::get(error, &wasm_bindgen::JsValue::from_str("name"))
        .ok()
        .and_then(|name| name.as_string())
}

fn network_error(error: wasm_bindgen::JsValue) -> ApiError {
    let name = js_error_name(&error).unwrap_or_default();
    let code = if name == "AbortError" {
        "aborted"
    } else {
        "network"
    };
    ApiError {
        status: None,
        code: Some(code.to_string()),
        retry_after: None,
    }
}

fn parse_retry_after(headers: &Headers) -> Option<u64> {
    headers
        .get("Retry-After")
        .ok()
        .flatten()
        .and_then(|value| value.trim().parse().ok())
}

fn build_init(
    request: &FetchRequest,
    cancel: Option<&CancelHandle>,
) -> Result<RequestInit, ApiError> {
    let init = RequestInit::new();
    init.set_method(request.method);
    init.set_mode(RequestMode::SameOrigin);
    init.set_credentials(RequestCredentials::Omit);
    init.set_cache(RequestCache::NoStore);
    init.set_redirect(RequestRedirect::Error);
    if !request.headers.is_empty() {
        let headers = Headers::new().map_err(|_| super::fallback_error())?;
        for (name, value) in &request.headers {
            headers
                .set(name, value)
                .map_err(|_| super::fallback_error())?;
        }
        init.set_headers_headers(&headers);
    }
    if let Some(cancel) = cancel {
        init.set_signal(Some(&cancel.controller.signal()));
    }
    if let Some(body) = &request.body {
        let bytes = Uint8Array::new_from_slice(body);
        init.set_body(bytes.as_ref());
    }
    Ok(init)
}

pub async fn send(
    request: FetchRequest,
    cancel: Option<CancelHandle>,
) -> Result<FetchResponse, ApiError> {
    let init = build_init(&request, cancel.as_ref())?;
    let window = window().ok_or_else(super::fallback_error)?;
    let promise = window.fetch_with_str_and_init(&request.path, &init);
    let value = JsFuture::from(promise).await.map_err(network_error)?;
    let response: Response = value
        .dyn_into::<Response>()
        .map_err(|_| super::fallback_error())?;
    let status = response.status();
    let retry_after = parse_retry_after(&response.headers());
    let buffer_promise = response
        .array_buffer()
        .map_err(|_| super::fallback_error())?;
    let buffer = JsFuture::from(buffer_promise)
        .await
        .map_err(network_error)?;
    let body = Uint8Array::new(&buffer).to_vec();
    Ok(FetchResponse {
        status,
        retry_after,
        body,
    })
}

pub fn current_url() -> Option<String> {
    let location = window()?.location();
    location.href().ok()
}

pub fn origin() -> String {
    window()
        .and_then(|window| window.location().origin().ok())
        .unwrap_or_default()
}

pub fn crypto_available() -> bool {
    let global = js_sys::global();
    let Ok(crypto) = Reflect::get(&global, &wasm_bindgen::JsValue::from_str("crypto")) else {
        return false;
    };
    if !crypto.is_object() {
        return false;
    }
    Reflect::get(&crypto, &wasm_bindgen::JsValue::from_str("subtle"))
        .map(|subtle| subtle.is_object())
        .unwrap_or(false)
}

pub async fn next_tick() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0);
        } else {
            let _ = resolve.call0(&wasm_bindgen::JsValue::UNDEFINED);
        }
    });
    let _ = JsFuture::from(promise).await;
}

pub async fn sleep_ms(milliseconds: u32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                &resolve,
                milliseconds as i32,
            );
        } else {
            let _ = resolve.call0(&wasm_bindgen::JsValue::UNDEFINED);
        }
    });
    let _ = JsFuture::from(promise).await;
}

pub fn format_expiry(value: &str) -> String {
    let Ok(milliseconds) = crate::model::parse_rfc3339_millis(value) else {
        return value.to_string();
    };
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(milliseconds as f64));
    crate::validation::format_expiry_parts(
        date.get_full_year() as i32,
        date.get_month() + 1,
        date.get_date(),
        date.get_hours(),
        date.get_minutes(),
    )
}

pub fn save_file(name: &str, bytes: &[u8]) {
    let Some(window) = window() else {
        return;
    };
    let Ok(document) = window.document().ok_or(()) else {
        return;
    };
    let array = Uint8Array::new_from_slice(bytes);
    let parts = Array::new();
    parts.push(array.buffer().as_ref());
    let options = BlobPropertyBag::new();
    options.set_type("application/octet-stream");
    let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(parts.as_ref(), &options) else {
        return;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };
    let Ok(element) = document.create_element("a") else {
        let _ = Url::revoke_object_url(&url);
        return;
    };
    let Ok(anchor) = element.dyn_into::<HtmlAnchorElement>() else {
        let _ = Url::revoke_object_url(&url);
        return;
    };
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    let _ = Url::revoke_object_url(&url);
}
