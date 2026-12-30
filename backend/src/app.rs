//! Transport-independent sharing use cases and service ports.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use time::{OffsetDateTime, UtcOffset};
use zeroize::Zeroizing;

use crate::domain::{
    Cancel, DomainError, Envelope, Error, FileRecord, Repository, Result, TempFile, Timestamp,
};

pub use crate::domain::{
    CIPHERTEXT_MAGIC, CIPHERTEXT_OVERHEAD, CLIENT_ENCRYPTION, MAX_PASSWORD_BYTES,
    MAX_PASSWORD_CHARACTERS, MIN_CIPHERTEXT_SIZE, SERVER_ENCRYPTION,
};

/// Legacy vault port used by unlock and legacy download.
///
/// Cryptographic authentication failures surface as [`Error::Authentication`]
/// at this port; the application maps them to `Unauthorized` where the API
/// contract does so.
pub trait Vault: Send + Sync {
    fn new_key(&self, id: &str, password: &str) -> Result<(Vec<u8>, Envelope)>;
    fn open_key(&self, id: &str, password: &str, envelope: Envelope) -> Result<Vec<u8>>;
    fn encrypt(&self, dst: &mut dyn Write, src: &mut dyn Read, key: &[u8], id: &str) -> Result<()>;
    fn decrypt(
        &self,
        dst: &mut dyn Write,
        src: &mut dyn Read,
        key: &[u8],
        id: &str,
        max: i64,
    ) -> Result<()>;
    fn seal_token(&self, data: &[u8]) -> Result<String>;
    fn open_token(&self, token: &str) -> Result<Vec<u8>>;
}

/// Port that creates a unique private temporary staging file.
pub type TempFactory = Arc<dyn Fn() -> Result<TempFile> + Send + Sync>;
/// Port that creates a random file identifier or deletion secret.
pub type RandomId = Arc<dyn Fn() -> String + Send + Sync>;
/// Clock port returning the current timestamp.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// Validated application limits and TTLs.
///
/// `max_size` must be in `1..=1 GiB`, TTLs must be positive, default TTL must
/// not exceed max TTL, and concurrency must be positive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub max_size: i64,
    pub max_ttl: Duration,
    pub default_ttl: Duration,
    pub token_ttl: Duration,
    pub concurrency: usize,
}

/// Upload request accepted by the service.
///
/// `ttl` of zero selects the configured default. `body` must be present and
/// begin with exactly [`CIPHERTEXT_MAGIC`]; the service reads it as a bounded
/// streaming reader, writing staging bytes and never retaining plaintext keys or
/// names. `recovery_id`/`recovery_capsule` must both be empty or a valid pair.
#[derive(Default)]
pub struct Upload<'a> {
    pub ttl: Duration,
    pub body: Option<&'a mut dyn Read>,
    pub recovery_id: &'a str,
    pub recovery_capsule: &'a str,
}

/// Result of a successful upload.
#[derive(Debug)]
pub struct Created {
    pub file: FileRecord,
    pub delete_token: String,
}

/// Legacy unlock grant returned to the caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub token: String,
    #[serde(with = "crate::domain::time_utc")]
    pub expires_at: Timestamp,
}

#[derive(Debug)]
struct OperationGate {
    limit: usize,
    active: Mutex<usize>,
}

#[derive(Debug)]
struct Permit {
    gate: Arc<OperationGate>,
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut active = self.gate.active.lock().expect("gate poisoned");
        *active -= 1;
    }
}

/// One downloadable file stream holding an operation slot until closed.
///
/// Client-encrypted downloads expose the stored blob directly; legacy downloads
/// decrypt into a temporary plaintext file that is removed on close. Call
/// [`Download::close`] (or drop) exactly when streaming ends; both are
/// idempotent and release the operation slot. The stream implements [`Read`].
#[derive(Debug)]
pub struct Download {
    pub file: FileRecord,
    reader: Option<File>,
    cleanup_path: Option<std::path::PathBuf>,
    permit: Option<Permit>,
}

impl Download {
    /// Closes the stream, removes temporary plaintext, and releases the slot.
    pub fn close(&mut self) {
        self.reader.take();
        if let Some(path) = self.cleanup_path.take() {
            let _ = std::fs::remove_file(path);
        }
        self.permit.take();
    }
}

impl Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.reader.as_mut() {
            Some(file) => file.read(buf),
            None => Ok(0),
        }
    }
}

impl Config {
    fn validate(&self) -> Result<()> {
        if self.max_size <= 0
            || self.max_size > (1 << 40)
            || self.max_ttl.is_zero()
            || self.default_ttl.is_zero()
            || self.default_ttl > self.max_ttl
            || self.token_ttl.is_zero()
            || self.concurrency == 0
        {
            return Err(Error::Internal(
                "invalid application configuration".to_string(),
            ));
        }
        Ok(())
    }
}

impl OperationGate {
    fn acquire(self: &Arc<Self>) -> Result<Permit> {
        let mut active = self.active.lock().expect("gate poisoned");
        if *active >= self.limit {
            return Err(Error::Domain(DomainError::Busy));
        }
        *active += 1;
        Ok(Permit {
            gate: Arc::clone(self),
        })
    }
}

struct ContextReader<'a> {
    cancel: &'a dyn Cancel,
    reader: &'a mut dyn Read,
}

impl ContextReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        self.cancel.check()?;
        loop {
            match self.reader.read(buffer) {
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                other => return other.map_err(Error::Io),
            }
        }
    }
}

struct CancelIoReader<'a> {
    cancel: &'a dyn Cancel,
    reader: &'a mut dyn Read,
}

impl Read for CancelIoReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.check().is_err() {
            return Err(std::io::Error::other("operation cancelled"));
        }
        self.reader.read(buffer)
    }
}

struct TempGuard {
    temp: Option<TempFile>,
}

impl TempGuard {
    fn new(temp: TempFile) -> Self {
        Self { temp: Some(temp) }
    }

    fn file_mut(&mut self) -> &mut File {
        self.temp.as_mut().expect("temp file present").file_mut()
    }

    fn take_path_closing(&mut self) -> std::path::PathBuf {
        self.temp.take().expect("temp file present").close()
    }

    fn take_parts(&mut self) -> (File, std::path::PathBuf) {
        self.temp.take().expect("temp file present").into_parts()
    }
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(temp) = self.temp.take() {
            temp.discard();
        }
    }
}

#[derive(Serialize)]
struct GrantOut<'a> {
    id: &'a str,
    key: &'a str,
    expires: i64,
}

#[derive(Deserialize)]
struct GrantIn {
    id: String,
    key: String,
    expires: i64,
}

fn valid_recovery(id: &str, capsule: &str) -> bool {
    if id.is_empty() && capsule.is_empty() {
        return true;
    }
    let Ok(raw_id) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(id) else {
        return false;
    };
    if raw_id.len() != 24 || capsule.len() != 206 || !capsule.starts_with("1.") {
        return false;
    }
    match base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&capsule[2..]) {
        Ok(raw) => raw.len() == 153,
        Err(_) => false,
    }
}

fn read_magic(cancel: &dyn Cancel, body: &mut dyn Read, header: &mut [u8; 8]) -> bool {
    let mut offset = 0;
    while offset < header.len() {
        if cancel.check().is_err() {
            return false;
        }
        match body.read(&mut header[offset..]) {
            Ok(0) => return false,
            Ok(count) => offset += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    true
}

impl Drop for Download {
    fn drop(&mut self) {
        self.close();
    }
}

/// Application service coordinating upload, retrieval, unlock, and cleanup.
pub struct Service {
    repo: Arc<dyn Repository>,
    vault: Option<Arc<dyn Vault>>,
    temp: TempFactory,
    random_id: RandomId,
    cfg: Config,
    gate: Arc<OperationGate>,
    clock: Clock,
}

impl Service {
    /// Validates configuration and constructs the service with injected ports.
    ///
    /// The service keeps a nonblocking operation gate of `concurrency` slots
    /// shared by upload, unlock, and download. `vault` may be `None` for pure
    /// client-encrypted operation; legacy operations then fail with
    /// [`Error::Internal`] instead of panicking.
    pub fn new(
        repo: Arc<dyn Repository>,
        vault: Option<Arc<dyn Vault>>,
        temp: TempFactory,
        random_id: RandomId,
        cfg: Config,
    ) -> Result<Self> {
        cfg.validate()?;
        Ok(Self {
            repo,
            vault,
            temp,
            random_id,
            cfg,
            gate: Arc::new(OperationGate {
                limit: cfg.concurrency,
                active: Mutex::new(0),
            }),
            clock: Arc::new(OffsetDateTime::now_utc),
        })
    }

    /// Replaces the clock port, primarily for deterministic tests.
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// Returns the validated service limits.
    pub fn limits(&self) -> Config {
        self.cfg
    }

    fn now(&self) -> Timestamp {
        (self.clock)()
    }

    fn now_utc(&self) -> Timestamp {
        self.now().to_offset(UtcOffset::UTC)
    }

    fn require_vault(&self) -> Result<&dyn Vault> {
        self.vault
            .as_deref()
            .ok_or_else(|| Error::Internal("legacy vault is not configured".to_string()))
    }

    /// Accepts only browser-encrypted `SDENC001` containers.
    ///
    /// Validation and policy checks happen before slot acquisition. The body is
    /// copied through a context-aware reader into a staging temp file capped at
    /// `max_size + CIPHERTEXT_OVERHEAD`; cancellation before the magic bytes is
    /// `Invalid`, while cancellation or read errors after the magic propagate as
    /// the cancellation/read error. On success the staged temp is handed to the
    /// repository publisher (or rewound into `put` by the fallback) and removed
    /// if still present.
    pub fn upload(&self, cancel: &dyn Cancel, input: Upload<'_>) -> Result<Created> {
        let Upload {
            ttl,
            body,
            recovery_id,
            recovery_capsule,
        } = input;
        let Some(body) = body else {
            return Err(Error::Domain(DomainError::Invalid));
        };
        if !valid_recovery(recovery_id, recovery_capsule) {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let ttl = if ttl.is_zero() {
            self.cfg.default_ttl
        } else {
            ttl
        };
        if ttl < Duration::from_secs(60) || ttl > self.cfg.max_ttl {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let _permit = self.gate.acquire()?;
        let mut header = [0u8; 8];
        if !read_magic(cancel, body, &mut header)
            || header.as_slice() != CIPHERTEXT_MAGIC.as_bytes()
        {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let mut temp = TempGuard::new((self.temp)()?);
        temp.file_mut().write_all(&header).map_err(Error::Io)?;
        let cap = self.cfg.max_size + CIPHERTEXT_OVERHEAD;
        let limit = cap + 1;
        let mut total = header.len() as i64;
        let mut buffer = [0u8; 32 * 1024];
        let mut reader = ContextReader {
            cancel,
            reader: body,
        };
        while total < limit {
            let want = std::cmp::min(buffer.len() as i64, limit - total) as usize;
            let count = reader.read(&mut buffer[..want])?;
            if count == 0 {
                break;
            }
            temp.file_mut()
                .write_all(&buffer[..count])
                .map_err(Error::Io)?;
            total += count as i64;
        }
        if total > cap {
            return Err(Error::Domain(DomainError::TooLarge));
        }
        if total < MIN_CIPHERTEXT_SIZE {
            return Err(Error::Domain(DomainError::Invalid));
        }
        cancel.check()?;
        let generated_id = (self.random_id)();
        let secret = (self.random_id)();
        let id = if recovery_id.is_empty() {
            generated_id
        } else {
            recovery_id.to_string()
        };
        let hash = Sha256::digest(secret.as_bytes());
        let now = self.now_utc();
        let record = FileRecord {
            id,
            name: String::new(),
            size: total,
            created_at: now,
            expires_at: now + ttl,
            recovery_capsule: recovery_capsule.to_string(),
            client_encrypted: true,
            envelope: Envelope::default(),
            delete_hash: hash.to_vec(),
        };
        let path = temp.take_path_closing();
        let result = self.repo.publish_staged(record.clone(), &path);
        let _ = std::fs::remove_file(&path);
        result?;
        Ok(Created {
            file: record,
            delete_token: secret,
        })
    }

    /// Returns metadata for a non-expired, stored file.
    pub fn metadata(&self, id: &str) -> Result<FileRecord> {
        let record = self.repo.get(id)?;
        if self.now() >= record.expires_at {
            return Err(Error::Domain(DomainError::NotFound));
        }
        Ok(record)
    }

    /// Creates a short-lived legacy download grant.
    ///
    /// Rejects passwords longer than [`MAX_PASSWORD_BYTES`], client-encrypted
    /// files, expired/missing metadata, cancellation, and missing vault with
    /// `Invalid`/`Unauthorized`/`NotFound`/`Cancelled`/internal errors. Grant
    /// expiry is `min(now + token_ttl, file expires_at)`; the sealed JSON grant
    /// contains `{id, key, expires}` with the key standard-base64 encoded.
    pub fn unlock(&self, cancel: &dyn Cancel, id: &str, password: &str) -> Result<Access> {
        if password.len() > MAX_PASSWORD_BYTES {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let _permit = self.gate.acquire()?;
        let record = self.metadata(id)?;
        cancel.check()?;
        if record.client_encrypted {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let vault = self.require_vault()?;
        let key = Zeroizing::new(
            vault
                .open_key(id, password, record.envelope.clone())
                .map_err(|_| Error::Domain(DomainError::Unauthorized))?,
        );
        let expiry = self.now_utc() + self.cfg.token_ttl;
        let expiry = if record.expires_at < expiry {
            record.expires_at
        } else {
            expiry
        }
        .to_offset(UtcOffset::UTC);
        let encoded_key = base64::engine::general_purpose::STANDARD.encode(key.as_slice());
        let grant = serde_json::to_vec(&GrantOut {
            id,
            key: &encoded_key,
            expires: expiry.unix_timestamp(),
        })
        .expect("grant serialization cannot fail");
        let grant = Zeroizing::new(grant);
        let token = vault.seal_token(&grant)?;
        Ok(Access {
            token,
            expires_at: expiry,
        })
    }

    fn open_client_blob(&self, cancel: &dyn Cancel, record: &FileRecord) -> Result<File> {
        let file = self.repo.open(&record.id)?;
        let metadata = file.metadata().map_err(Error::Io)?;
        if !metadata.is_file() || i64::try_from(metadata.len()).ok() != Some(record.size) {
            return Err(Error::Internal("ciphertext size mismatch".to_string()));
        }
        self.metadata(&record.id)?;
        cancel.check()?;
        Ok(file)
    }

    /// Opens a direct ciphertext stream or a decrypted legacy temporary stream.
    ///
    /// Acquires a slot first. Client-encrypted records verify regular blob size
    /// and recheck metadata after opening, then stream the blob without copying.
    /// Legacy records either validate a sealed grant token or open the master/
    /// password envelope, decrypt the framed blob into staging, verify size and
    /// metadata, and return a temp-backed stream. Any failure cleans temporary
    /// files and releases the slot.
    pub fn download(&self, cancel: &dyn Cancel, id: &str, token: &str) -> Result<Download> {
        let permit = self.gate.acquire()?;
        let record = self.metadata(id)?;
        if record.client_encrypted {
            let file = self.open_client_blob(cancel, &record)?;
            return Ok(Download {
                file: record,
                reader: Some(file),
                cleanup_path: None,
                permit: Some(permit),
            });
        }
        let vault = self.require_vault()?;
        let key = if record.protected() {
            let data = vault
                .open_token(token)
                .map_err(|_| Error::Domain(DomainError::Unauthorized))?;
            let data = Zeroizing::new(data);
            let grant: GrantIn = serde_json::from_slice(&data)
                .map_err(|_| Error::Domain(DomainError::Unauthorized))?;
            if grant.id != id || grant.expires <= self.now().unix_timestamp() {
                return Err(Error::Domain(DomainError::Unauthorized));
            }
            let key = base64::engine::general_purpose::STANDARD
                .decode(grant.key.as_bytes())
                .map_err(|_| Error::Domain(DomainError::Unauthorized))?;
            if key.len() != 32 {
                return Err(Error::Domain(DomainError::Unauthorized));
            }
            Zeroizing::new(key)
        } else {
            Zeroizing::new(vault.open_key(id, "", record.envelope.clone())?)
        };
        let mut blob = self.repo.open(id)?;
        let mut temp = TempGuard::new((self.temp)()?);
        let mut reader = CancelIoReader {
            cancel,
            reader: &mut blob,
        };
        vault.decrypt(
            temp.file_mut(),
            &mut reader,
            key.as_slice(),
            id,
            record.size,
        )?;
        let metadata = temp.file_mut().metadata().map_err(Error::Io)?;
        if i64::try_from(metadata.len()).ok() != Some(record.size) {
            return Err(Error::Internal("size mismatch".to_string()));
        }
        temp.file_mut()
            .seek(SeekFrom::Start(0))
            .map_err(Error::Io)?;
        self.metadata(id)?;
        cancel.check()?;
        let (file, path) = temp.take_parts();
        Ok(Download {
            file: record,
            reader: Some(file),
            cleanup_path: Some(path),
            permit: Some(permit),
        })
    }

    /// Deletes a file when the bearer token matches the stored hash.
    ///
    /// Compares SHA-256 of the token against `delete_hash` in constant time;
    /// empty or mismatched tokens are `Unauthorized`. Expired/missing metadata is
    /// `NotFound` before token verification.
    pub fn delete(&self, id: &str, token: &str) -> Result<()> {
        let record = self.metadata(id)?;
        if token.is_empty() {
            return Err(Error::Domain(DomainError::Unauthorized));
        }
        let hash = Sha256::digest(token.as_bytes());
        let equal: bool = hash.as_slice().ct_eq(record.delete_hash.as_slice()).into();
        if !equal {
            return Err(Error::Domain(DomainError::Unauthorized));
        }
        self.repo.delete(id)
    }

    /// Returns the stored recovery capsule for a client-encrypted file.
    pub fn recovery(&self, id: &str) -> Result<String> {
        let record = self.metadata(id)?;
        if !record.client_encrypted || record.recovery_capsule.is_empty() {
            return Err(Error::Domain(DomainError::NotFound));
        }
        Ok(record.recovery_capsule)
    }

    /// Removes expired files using the service clock.
    ///
    /// Repository removal failures other than `NotFound` abort and propagate.
    pub fn cleanup(&self) -> Result<()> {
        self.repo.cleanup(self.now())
    }
}
