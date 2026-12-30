#![allow(dead_code)]

use super::{FetchRequest, FetchResponse};
use crate::model::ApiError;

#[derive(Clone, Default)]
pub struct CancelHandle;

impl CancelHandle {
    pub fn new() -> Self {
        Self
    }

    pub fn abort(&self) {}
}

pub async fn send(
    _request: FetchRequest,
    _cancel: Option<CancelHandle>,
) -> Result<FetchResponse, ApiError> {
    Err(super::fallback_error())
}

pub fn current_url() -> Option<String> {
    None
}

pub fn origin() -> String {
    String::new()
}

pub fn crypto_available() -> bool {
    false
}

pub async fn next_tick() {}

pub async fn sleep_ms(_milliseconds: u32) {}

pub fn format_expiry(value: &str) -> String {
    value.to_string()
}

pub fn save_file(_name: &str, _bytes: &[u8]) {}
