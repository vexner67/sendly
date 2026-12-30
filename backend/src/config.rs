//! Environment configuration loading and validation.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use zeroize::Zeroizing;

use crate::app;
use crate::domain::{Error, Result};

const DEFAULT_ADDR: &str = "127.0.0.1:8080";
const DEFAULT_PUBLIC_URL: &str = "http://localhost:8080";
const DEFAULT_DATA_DIR: &str = "data";
const MAX_FILE_BYTES_MIN: i64 = 1;
const MAX_FILE_BYTES_MAX: i64 = 1 << 30;
const MAX_FILE_BYTES_DEFAULT: i64 = 100 << 20;
const QUOTA_MIN: i64 = 1;
const QUOTA_MAX: i64 = 1 << 50;
const QUOTA_DEFAULT: i64 = 10 << 30;
const MAX_FILES_MIN: i64 = 1;
const MAX_FILES_MAX: i64 = 1_000_000;
const MAX_FILES_DEFAULT: i64 = 10_000;
const CONCURRENCY_MIN: i64 = 1;
const CONCURRENCY_MAX: i64 = 32;
const CONCURRENCY_DEFAULT: i64 = 4;

/// Validated public origin and base URL used to build share links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl {
    /// Raw public URL with trailing slashes removed.
    pub base_url: String,
    /// Canonical `scheme://host[:port]` origin.
    pub origin: String,
}

impl PublicUrl {
    /// Whether responses should advertise HSTS.
    pub fn is_secure(&self) -> bool {
        self.origin.starts_with("https://")
    }
}

/// Canonical masked IP network prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpPrefix {
    V4 { network: Ipv4Addr, bits: u8 },
    V6 { network: Ipv6Addr, bits: u8 },
}

impl IpPrefix {
    /// Whether `ip` belongs to this prefix.
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self, ip) {
            (IpPrefix::V4 { network, bits }, IpAddr::V4(address)) => {
                let mask = ipv4_mask(*bits);
                (u32::from(*network) & mask) == (u32::from(address) & mask)
            }
            (IpPrefix::V6 { network, bits }, IpAddr::V6(address)) => {
                let mask = ipv6_mask(*bits);
                (u128::from(*network) & mask) == (u128::from(address) & mask)
            }
            _ => false,
        }
    }
}

impl fmt::Display for IpPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IpPrefix::V4 { network, bits } => write!(f, "{network}/{bits}"),
            IpPrefix::V6 { network, bits } => write!(f, "{network}/{bits}"),
        }
    }
}

fn ipv4_mask(bits: u8) -> u32 {
    if bits == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(bits))
    }
}

fn ipv6_mask(bits: u8) -> u128 {
    if bits == 0 {
        0
    } else {
        u128::MAX << (128 - u128::from(bits))
    }
}

/// Fully validated process configuration.
///
/// Loads `SENDLY_ADDR`, `SENDLY_PUBLIC_URL`, `SENDLY_DATA_DIR`,
/// `SENDLY_MASTER_KEY`, numeric limits, concurrency, and trusted proxies with
/// the defaults and bounds from the backend specification. `master_key` is held
/// in zeroizing memory when present.
#[derive(Debug)]
pub struct Config {
    pub addr: String,
    pub public_url: PublicUrl,
    pub data_dir: String,
    pub master_key: Option<Zeroizing<Vec<u8>>>,
    pub quota: i64,
    pub max_files: usize,
    pub trusted_proxies: Vec<IpPrefix>,
    pub app: app::Config,
}

impl Config {
    /// Loads configuration from process environment variables.
    ///
    /// Empty string values fall back to defaults; invalid values return an
    /// [`Error::Internal`] describing the rejected setting.
    pub fn load() -> Result<Self> {
        Self::from_lookup(|key| std::env::var(key).unwrap_or_default())
    }

    /// Loads configuration from a lookup function; missing variables return `""`.
    ///
    /// This is the pure environment-independent entry point used by tests and
    /// embedders. It validates the same rules as [`Config::load`].
    pub fn from_lookup<F>(mut lookup: F) -> Result<Self>
    where
        F: FnMut(&str) -> String,
    {
        let addr = value(&mut lookup, "SENDLY_ADDR", DEFAULT_ADDR);
        let public_url =
            parse_public_url(&value(&mut lookup, "SENDLY_PUBLIC_URL", DEFAULT_PUBLIC_URL))?;
        let data_dir = value(&mut lookup, "SENDLY_DATA_DIR", DEFAULT_DATA_DIR);
        let master_key = match lookup("SENDLY_MASTER_KEY") {
            key if key.is_empty() => None,
            key => {
                let decoded = base64::Engine::decode(
                    &base64::engine::general_purpose::STANDARD,
                    key.as_bytes(),
                )
                .ok()
                .filter(|bytes| bytes.len() == 32)
                .ok_or_else(|| {
                    Error::Internal(
                        "SENDLY_MASTER_KEY must be a base64-encoded 32-byte legacy secret"
                            .to_string(),
                    )
                })?;
                Some(Zeroizing::new(decoded))
            }
        };
        let trusted_proxies = parse_trusted_proxies(&lookup("SENDLY_TRUSTED_PROXIES"))?;
        let max_size = number(
            &mut lookup,
            "SENDLY_MAX_FILE_BYTES",
            MAX_FILE_BYTES_DEFAULT,
            MAX_FILE_BYTES_MIN,
            MAX_FILE_BYTES_MAX,
        )?;
        let quota = number(
            &mut lookup,
            "SENDLY_QUOTA_BYTES",
            QUOTA_DEFAULT,
            QUOTA_MIN,
            QUOTA_MAX,
        )?;
        let max_files = number(
            &mut lookup,
            "SENDLY_MAX_FILES",
            MAX_FILES_DEFAULT,
            MAX_FILES_MIN,
            MAX_FILES_MAX,
        )? as usize;
        let concurrency = number(
            &mut lookup,
            "SENDLY_CONCURRENCY",
            CONCURRENCY_DEFAULT,
            CONCURRENCY_MIN,
            CONCURRENCY_MAX,
        )? as usize;
        if quota < max_size {
            return Err(Error::Internal(
                "quota must be at least maximum file size".to_string(),
            ));
        }
        let app = app::Config {
            max_size,
            max_ttl: Duration::from_secs(14 * 24 * 3600),
            default_ttl: Duration::from_secs(24 * 3600),
            token_ttl: Duration::from_secs(5 * 60),
            concurrency,
        };
        Ok(Config {
            addr,
            public_url,
            data_dir,
            master_key,
            quota,
            max_files,
            trusted_proxies,
            app,
        })
    }
}

fn value<F>(lookup: &mut F, key: &str, fallback: &str) -> String
where
    F: FnMut(&str) -> String,
{
    let found = lookup(key);
    if found.is_empty() {
        fallback.to_string()
    } else {
        found
    }
}

fn number<F>(lookup: &mut F, key: &str, fallback: i64, min: i64, max: i64) -> Result<i64>
where
    F: FnMut(&str) -> String,
{
    let found = lookup(key);
    if found.is_empty() {
        return Ok(fallback);
    }
    let parsed = found
        .parse::<i64>()
        .ok()
        .filter(|number| *number >= min && *number <= max);
    parsed.ok_or_else(|| Error::Internal(format!("{key} must be between {min} and {max}")))
}

fn parse_trusted_proxies(value: &str) -> Result<Vec<IpPrefix>> {
    if value.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut prefixes = Vec::new();
    for raw in value.split(',') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        prefixes.push(parse_trusted_proxy(token)?);
    }
    Ok(prefixes)
}

fn parse_trusted_proxy(token: &str) -> Result<IpPrefix> {
    if let Some((address_text, bits_text)) = token.split_once('/') {
        let address = address_text
            .parse::<IpAddr>()
            .map_err(|_| invalid_trusted_proxy(token))?;
        let bits = bits_text
            .parse::<u8>()
            .map_err(|_| invalid_trusted_proxy(token))?;
        return match address {
            IpAddr::V4(address) => {
                if bits > 32 {
                    return Err(invalid_trusted_proxy(token));
                }
                Ok(IpPrefix::V4 {
                    network: Ipv4Addr::from(u32::from(address) & ipv4_mask(bits)),
                    bits,
                })
            }
            IpAddr::V6(address) => {
                if bits > 128 {
                    return Err(invalid_trusted_proxy(token));
                }
                if let Some(mapped) = address.to_ipv4_mapped() {
                    if bits >= 96 {
                        let bits = bits - 96;
                        return Ok(IpPrefix::V4 {
                            network: Ipv4Addr::from(u32::from(mapped) & ipv4_mask(bits)),
                            bits,
                        });
                    }
                }
                Ok(IpPrefix::V6 {
                    network: Ipv6Addr::from(u128::from(address) & ipv6_mask(bits)),
                    bits,
                })
            }
        };
    }
    let address = token
        .parse::<IpAddr>()
        .map_err(|_| invalid_trusted_proxy(token))?;
    Ok(match address {
        IpAddr::V4(address) => IpPrefix::V4 {
            network: address,
            bits: 32,
        },
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(mapped) => IpPrefix::V4 {
                network: mapped,
                bits: 32,
            },
            None => IpPrefix::V6 {
                network: address,
                bits: 128,
            },
        },
    })
}

fn invalid_trusted_proxy(token: &str) -> Error {
    Error::Internal(format!(
        "SENDLY_TRUSTED_PROXIES contains invalid address or CIDR \"{token}\""
    ))
}

fn parse_public_url(raw: &str) -> Result<PublicUrl> {
    const ABSOLUTE_ERROR: &str = "PUBLIC_URL must be an absolute HTTP(S) origin";
    let (scheme, rest) = raw
        .split_once("://")
        .ok_or_else(|| Error::Internal(ABSOLUTE_ERROR.to_string()))?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(Error::Internal(ABSOLUTE_ERROR.to_string()));
    }
    if rest.contains('?') || rest.contains('#') || rest.contains('@') {
        return Err(Error::Internal(ABSOLUTE_ERROR.to_string()));
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty() || (!path.is_empty() && path != "/") {
        return Err(Error::Internal(ABSOLUTE_ERROR.to_string()));
    }
    let hostname =
        parse_authority(authority).ok_or_else(|| Error::Internal(ABSOLUTE_ERROR.to_string()))?;
    if scheme == "http" && !matches!(hostname.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return Err(Error::Internal(
            "PUBLIC_URL requires HTTPS outside localhost".to_string(),
        ));
    }
    Ok(PublicUrl {
        base_url: raw.trim_end_matches('/').to_string(),
        origin: format!("{scheme}://{authority}"),
    })
}

fn parse_authority(authority: &str) -> Option<String> {
    if let Some(rest) = authority.strip_prefix('[') {
        let close = rest.find(']')?;
        let inner = &rest[..close];
        inner.parse::<Ipv6Addr>().ok()?;
        let after = &rest[close + 1..];
        if !after.is_empty() {
            let port = after.strip_prefix(':')?;
            validate_port(port)?;
        }
        return Some(inner.to_string());
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || host
            .bytes()
            .any(|byte| !byte.is_ascii_graphic() || matches!(byte, b'[' | b']' | b':' | b'/'))
    {
        return None;
    }
    if let Some(port) = port {
        validate_port(port)?;
    }
    Some(host.to_string())
}

fn validate_port(port: &str) -> Option<()> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(())
}
