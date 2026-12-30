//! Sharing domain model, transport-independent errors, and persistence ports.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Upper bound for the encrypted browser container header, nonce, and tag.
pub const CIPHERTEXT_OVERHEAD: i64 = 16_384;
/// Magic prefix of the browser-encrypted container.
pub const CIPHERTEXT_MAGIC: &str = "SDENC001";
/// Browser-side encryption identifier.
pub const CLIENT_ENCRYPTION: &str = "e2ee_aes_256_gcm_v1";
/// Legacy server-side encryption identifier.
pub const SERVER_ENCRYPTION: &str = "server_side_aes_256_gcm";
/// Maximum password length accepted by legacy unlock, in bytes.
pub const MAX_PASSWORD_BYTES: usize = 256;
/// Maximum password length advertised to the browser UI, in characters.
pub const MAX_PASSWORD_CHARACTERS: usize = 32;
/// Smallest accepted browser ciphertext container, in bytes.
pub const MIN_CIPHERTEXT_SIZE: i64 = 40;

/// UTC timestamp used for records and API responses.
pub type Timestamp = OffsetDateTime;

/// Stable domain failure classes mapped by delivery adapters.
///
/// `code`, `http_status`, and `retry_after_seconds` mirror the Go HTTP mapping:
/// conflict 409, not found 404, invalid 400, unauthorized 401, quota 507,
/// too large 413, busy 503 with `Retry-After: 5`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainError {
    Conflict,
    NotFound,
    Invalid,
    Unauthorized,
    Quota,
    TooLarge,
    Busy,
}

impl DomainError {
    /// Stable API error code.
    pub fn code(self) -> &'static str {
        match self {
            DomainError::Conflict => "code_conflict",
            DomainError::NotFound => "not_found",
            DomainError::Invalid => "invalid_input",
            DomainError::Unauthorized => "access_denied",
            DomainError::Quota => "storage_full",
            DomainError::TooLarge => "file_too_large",
            DomainError::Busy => "busy",
        }
    }

    /// HTTP status code mapped by the API adapter.
    pub fn http_status(self) -> u16 {
        match self {
            DomainError::Conflict => 409,
            DomainError::NotFound => 404,
            DomainError::Invalid => 400,
            DomainError::Unauthorized => 401,
            DomainError::Quota => 507,
            DomainError::TooLarge => 413,
            DomainError::Busy => 503,
        }
    }

    /// Optional `Retry-After` seconds advertised for retryable errors.
    pub fn retry_after_seconds(self) -> Option<u32> {
        match self {
            DomainError::Busy => Some(5),
            _ => None,
        }
    }
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            DomainError::Conflict => "duplicate file ID",
            DomainError::NotFound => "file not found",
            DomainError::Invalid => "invalid input",
            DomainError::Unauthorized => "access denied",
            DomainError::Quota => "storage quota exceeded",
            DomainError::TooLarge => "file too large",
            DomainError::Busy => "service busy",
        })
    }
}

/// Error value shared by core modules.
///
/// Delivery adapters map [`Error::Domain`] through [`DomainError`]. Any other
/// variant is an internal/cancellation/transport failure and maps to HTTP 500
/// unless the adapter can classify it as a body-limit error.
#[derive(Debug)]
pub enum Error {
    Domain(DomainError),
    Authentication,
    Cancelled,
    Internal(String),
    Io(std::io::Error),
}

impl Error {
    /// Returns the domain classification when this is a domain error.
    pub fn domain(&self) -> Option<DomainError> {
        match self {
            Error::Domain(error) => Some(*error),
            Error::Authentication | Error::Cancelled | Error::Internal(_) | Error::Io(_) => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Domain(error) => error.fmt(f),
            Error::Authentication => f.write_str("authentication failed"),
            Error::Cancelled => f.write_str("operation cancelled"),
            Error::Internal(message) => f.write_str(message),
            Error::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(error) => Some(error),
            Error::Domain(_) | Error::Authentication | Error::Cancelled | Error::Internal(_) => {
                None
            }
        }
    }
}

impl From<DomainError> for Error {
    fn from(value: DomainError) -> Self {
        Error::Domain(value)
    }
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Error::Io(value)
    }
}

/// Convenience result alias used by the core.
pub type Result<T> = std::result::Result<T, Error>;

/// Cooperative cancellation port checked between blocking operations.
///
/// The default implementation for `Fn() -> bool + Send + Sync` returns
/// [`Error::Cancelled`] when the closure returns true. Tests and adapters can
/// provide any `Send + Sync` implementation that checks a runtime cancellation
/// flag or token.
pub trait Cancel: Send + Sync {
    /// Returns [`Error::Cancelled`] when the operation has been cancelled.
    fn check(&self) -> Result<()>;
}

/// Cancellation implementation for operations that cannot be cancelled.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCancel;

impl Cancel for NoCancel {
    fn check(&self) -> Result<()> {
        Ok(())
    }
}

impl<F> Cancel for F
where
    F: Fn() -> bool + Send + Sync,
{
    fn check(&self) -> Result<()> {
        if self() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Key wrapping envelope stored with legacy records.
///
/// JSON compatibility with Go metadata: an empty byte slice serializes as `null`
/// (matching Go's `nil []byte`), `salt` is omitted when empty, and deserialization
/// tolerates `null`, empty, or missing byte fields. Byte fields are standard
/// base64 strings when nonempty.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(default)]
    pub version: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "base64_bytes")]
    pub salt: Vec<u8>,
    #[serde(default, with = "base64_bytes")]
    pub wrapped: Vec<u8>,
}

/// Persistent file metadata record.
///
/// The JSON shape matches Go's `domain.File`: `recovery_capsule` is omitted when
/// empty, `client_encrypted` is omitted when false, timestamps are RFC3339 UTC
/// (fractional seconds trimmed, omitted when zero), and legacy byte slices use
/// standard base64 or `null` when empty. Readers accept existing Go records with
/// `null`/missing byte fields and non-UTC offsets without data loss.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default = "default_timestamp", with = "time_utc")]
    pub created_at: Timestamp,
    #[serde(default = "default_timestamp", with = "time_utc")]
    pub expires_at: Timestamp,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub recovery_capsule: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub client_encrypted: bool,
    #[serde(default)]
    pub envelope: Envelope,
    #[serde(default, with = "base64_bytes")]
    pub delete_hash: Vec<u8>,
}

impl Default for FileRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            size: 0,
            created_at: default_timestamp(),
            expires_at: default_timestamp(),
            recovery_capsule: String::new(),
            client_encrypted: false,
            envelope: Envelope::default(),
            delete_hash: Vec::new(),
        }
    }
}

impl FileRecord {
    /// Whether the legacy record has a password-protected envelope.
    pub fn protected(&self) -> bool {
        !self.envelope.salt.is_empty()
    }
}

/// Public file metadata returned by the API (`fileInfo`).
///
/// Contains no envelope, recovery capsule, or delete hash. `password_protected`
/// is true when the legacy envelope has a salt; `encryption` is
/// [`CLIENT_ENCRYPTION`] for client-encrypted files and [`SERVER_ENCRYPTION`]
/// for legacy files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub size: i64,
    #[serde(with = "time_utc")]
    pub created_at: Timestamp,
    #[serde(with = "time_utc")]
    pub expires_at: Timestamp,
    pub password_protected: bool,
    pub encryption: String,
}

impl From<&FileRecord> for FileInfo {
    fn from(record: &FileRecord) -> Self {
        Self {
            id: record.id.clone(),
            name: record.name.clone(),
            size: record.size,
            created_at: record.created_at,
            expires_at: record.expires_at,
            password_protected: record.protected(),
            encryption: if record.client_encrypted {
                CLIENT_ENCRYPTION
            } else {
                SERVER_ENCRYPTION
            }
            .to_string(),
        }
    }
}

fn default_timestamp() -> Timestamp {
    OffsetDateTime::UNIX_EPOCH
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Temporary file paired with the pathname that owns it.
#[derive(Debug)]
pub struct TempFile {
    file: File,
    path: PathBuf,
}

impl TempFile {
    /// Wraps an already-created temporary file and its path.
    pub fn new(file: File, path: PathBuf) -> Self {
        Self { file, path }
    }

    /// Returns the pathname of the temporary file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the open temporary file.
    pub fn file(&self) -> &File {
        &self.file
    }

    /// Returns the mutable open temporary file.
    pub fn file_mut(&mut self) -> &mut File {
        &mut self.file
    }

    /// Splits the temporary file into its open handle and pathname.
    pub fn into_parts(self) -> (File, PathBuf) {
        (self.file, self.path)
    }

    /// Closes the handle and returns the pathname still on disk.
    pub fn close(self) -> PathBuf {
        let (file, path) = self.into_parts();
        drop(file);
        path
    }

    /// Closes and removes the temporary file, ignoring removal errors.
    pub fn discard(self) {
        let (file, path) = self.into_parts();
        drop(file);
        let _ = std::fs::remove_file(path);
    }
}

/// Application-owned persistence port.
///
/// `open` returns a local [`File`] because the service streams client-encrypted
/// ciphertext directly and validates its regular-file metadata. `publish_staged`
/// receives an owned completed staging file from upload; [`crate::storage::Disk`]
/// overrides the fallback to move the file instead of copying it.
pub trait Repository: Send + Sync {
    /// Stores a new file from an unknown-size reader using conservative quota reservation.
    fn put(&self, file: FileRecord, src: &mut dyn Read) -> Result<()>;
    /// Returns a cloned record or `NotFound`.
    fn get(&self, id: &str) -> Result<FileRecord>;
    /// Opens the stored blob as a regular local file or returns `NotFound`.
    fn open(&self, id: &str) -> Result<File>;
    /// Deletes an indexed file and reclaims quota.
    fn delete(&self, id: &str) -> Result<()>;
    /// Deletes all files expired at `now`.
    fn cleanup(&self, now: Timestamp) -> Result<()>;
    /// Publishes an owned completed staging source.
    ///
    /// Implementations that transfer the source must consume it. The default
    /// fallback opens `source` from the beginning and calls [`Repository::put`].
    fn publish_staged(&self, file: FileRecord, source: &Path) -> Result<()> {
        let mut src = File::open(source)?;
        self.put(file, &mut src)
    }
}

mod base64_bytes {
    use base64::Engine as _;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S>(bytes: &Vec<u8>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if bytes.is_empty() {
            serializer.serialize_none()
        } else {
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            serializer.serialize_str(&encoded)
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = Option::<String>::deserialize(deserializer)?;
        match encoded {
            None => Ok(Vec::new()),
            Some(text) => base64::engine::general_purpose::STANDARD
                .decode(text)
                .map_err(serde::de::Error::custom),
        }
    }
}

pub(crate) mod time_utc {
    use super::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer};
    use time::{format_description::well_known::Rfc3339, UtcOffset};

    pub fn serialize<S>(timestamp: &Timestamp, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let formatted = timestamp
            .to_offset(UtcOffset::UTC)
            .format(&Rfc3339)
            .map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(&formatted)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Timestamp, D::Error>
    where
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        let timestamp = Timestamp::parse(&text, &Rfc3339).map_err(serde::de::Error::custom)?;
        Ok(timestamp.to_offset(UtcOffset::UTC))
    }
}
