//! Transport-independent Sendly backend core.
//!
//! The crate is split into:
//! - [`domain`]: sharing records, errors, cancellation, and the repository port;
//! - [`config`]: environment variables, validation, and trusted proxy prefixes;
//! - [`cryptobox`]: byte-compatible legacy AES-256-GCM envelopes, tokens, and frames;
//! - [`storage`]: a locked, crash-recoverable local disk repository;
//! - [`app`]: synchronous use cases and operation gate for upload, unlock, download,
//!   delete, recovery, and expiry cleanup.
//!
//! The HTTP/web adapters live in later stacked modules. All core operations are
//! synchronous and use reader/writer ports; the HTTP adapter is expected to run CPU or
//! filesystem work through `spawn_blocking`, stage async request bodies into fixture or
//! repository staging where required, and stream [`app::Download`] without holding a
//! runtime worker. Public contracts are documented on the individual items.

pub mod app;
pub mod config;
pub mod cryptobox;
pub mod domain;
pub mod httpapi;
pub mod storage;
pub mod web;

pub use domain::{DomainError, Error, Result};
