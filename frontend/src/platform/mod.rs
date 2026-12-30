use crate::model::ApiError;
use std::future::Future;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::*;

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[derive(Debug, Clone)]
pub struct FetchRequest {
    pub method: &'static str,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct FetchResponse {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

impl FetchRequest {
    pub fn get(path: impl Into<String>) -> Self {
        Self {
            method: "GET",
            path: path.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn post(path: impl Into<String>, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        Self {
            method: "POST",
            path: path.into(),
            headers,
            body: Some(body),
        }
    }

    pub fn delete(path: impl Into<String>, headers: Vec<(String, String)>) -> Self {
        Self {
            method: "DELETE",
            path: path.into(),
            headers,
            body: None,
        }
    }

    pub fn with_header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }
}

pub fn error_from_response(response: &FetchResponse) -> ApiError {
    let code = serde_json::from_slice::<crate::model::ErrorBody>(&response.body)
        .ok()
        .map(|body| body.error);
    ApiError {
        status: Some(response.status),
        code,
        retry_after: response.retry_after,
    }
}

pub fn fallback_error() -> ApiError {
    ApiError {
        status: None,
        code: None,
        retry_after: None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn<F: Future<Output = ()> + 'static>(_future: F) {}

#[cfg(target_arch = "wasm32")]
pub fn spawn<F: Future<Output = ()> + 'static>(future: F) {
    wasm_bindgen_futures::spawn_local(future);
}
