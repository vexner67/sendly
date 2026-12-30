//! Single-process, crash-recoverable local disk repository.
//!
//! Layout under the data root: `files/<id>/{blob,metadata.json}`, `staging/`,
//! `.lock`, and `key-id`. The root and created directories are private `0700`;
//! files are `0600`; an exclusive nonblocking `flock` on `.lock` prevents a
//! second process. Startup discards stale staging and `.pending-*`/`.deleted-*`
//! entries, validates existing metadata and blobs, and rebuilds the quota and
//! file-count index. `Publish` validates an owned staging source before taking
//! ownership: validation failures leave the source untouched, while accepted
//! publishes consume/remove it even when quota, conflict, or I/O later fails.

use std::collections::{HashMap, HashSet};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::domain::{DomainError, Error, FileRecord, Repository, Result, TempFile, Timestamp};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
static NEXT_PENDING: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
struct State {
    used: i64,
    count: usize,
    files: HashMap<String, FileRecord>,
    pending: HashSet<String>,
}

/// Locked local data directory with an in-memory metadata index.
///
/// Dropping (or calling [`Disk::close`]) releases the advisory lock. Reads use
/// cloned metadata and never wait for slow bulk copies; quota is reserved before
/// I/O and rolled back on failure. Delete revokes via a tombstone rename before
/// removing data.
#[derive(Debug)]
pub struct Disk {
    root: PathBuf,
    lock: File,
    quota: i64,
    max_files: usize,
    state: Mutex<State>,
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = self.lock.as_raw_fd();
    }
}

/// Returns whether `id` is a 32-character URL-safe identifier.
pub fn valid_id(id: &str) -> bool {
    valid_id_bytes(id.as_bytes())
}

fn valid_id_bytes(id: &[u8]) -> bool {
    id.len() == 32
        && id
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
}

fn mode_bits(metadata: &Metadata) -> u32 {
    metadata.permissions().mode() & 0o777
}

fn remove_entry_all(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
    }
}

fn sync_dir(path: &Path) -> Result<()> {
    let directory = File::open(path).map_err(Error::Io)?;
    directory.sync_all().map_err(Error::Io)
}

fn read_metadata_at(root: &Path, id: &str) -> Result<FileRecord> {
    let path = root.join("files").join(id).join("metadata.json");
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Domain(DomainError::NotFound));
        }
        Err(error) => return Err(Error::Io(error)),
    };
    let record: FileRecord = serde_json::from_reader(file.take(16_384))
        .map_err(|error| Error::Internal(format!("invalid metadata for {id}: {error}")))?;
    if record.id != id || record.size < 0 {
        return Err(Error::Internal(format!("invalid metadata for {id}")));
    }
    Ok(record)
}

fn verify_owned_source(expected: &Metadata, current: &Metadata) -> Result<()> {
    let same_file = expected.dev() == current.dev() && expected.ino() == current.ino();
    if !same_file || expected.len() != current.len() {
        return Err(Error::Domain(DomainError::Invalid));
    }
    Ok(())
}

struct RemovePathGuard {
    path: PathBuf,
}

impl Drop for RemovePathGuard {
    fn drop(&mut self) {
        let _ = remove_entry_all(&self.path);
    }
}

struct Reservation<'a> {
    disk: &'a Disk,
    id: String,
    reserved: i64,
    armed: bool,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut state = self.disk.lock_state();
            state.pending.remove(&self.id);
            state.used -= self.reserved;
            state.count -= 1;
        }
    }
}

impl Disk {
    /// Opens or initializes a private data directory and rebuilds its index.
    pub fn new(root: impl AsRef<Path>, quota: i64, max_files: usize) -> Result<Self> {
        if quota <= 0 || max_files == 0 {
            return Err(Error::Internal("invalid storage limits".to_string()));
        }
        let root = root.as_ref().to_path_buf();
        match fs::symlink_metadata(&root) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(&root)
                    .map_err(Error::Io)?;
            }
            Err(error) => return Err(Error::Io(error)),
        }
        let metadata = fs::symlink_metadata(&root).map_err(Error::Io)?;
        if !metadata.is_dir() || mode_bits(&metadata) & 0o077 != 0 {
            return Err(Error::Internal(
                "data directory must be a private directory (0700)".to_string(),
            ));
        }
        let lock_path = root.join(".lock");
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&lock_path)
            .map_err(Error::Io)?;
        // SAFETY: flock only observes the open descriptor owned by `lock`.
        let locked = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if locked != 0 {
            return Err(Error::Internal("data directory already locked".to_string()));
        }
        let staging = root.join("staging");
        match Self::initialize(root, lock, quota, max_files) {
            Ok(disk) => Ok(disk),
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                Err(error)
            }
        }
    }

    fn initialize(root: PathBuf, lock: File, quota: i64, max_files: usize) -> Result<Self> {
        let staging = root.join("staging");
        match fs::remove_dir_all(&staging) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::Io(error)),
        }
        DirBuilder::new()
            .mode(0o700)
            .create(&staging)
            .map_err(Error::Io)?;
        let files_dir = root.join("files");
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&files_dir)
            .map_err(Error::Io)?;
        let mut state = State {
            used: 0,
            count: 0,
            files: HashMap::new(),
            pending: HashSet::new(),
        };
        for entry in fs::read_dir(&files_dir).map_err(Error::Io)? {
            let entry = entry.map_err(Error::Io)?;
            let name_os = entry.file_name();
            let name_bytes = name_os.as_bytes();
            if name_bytes.starts_with(b".pending-") || name_bytes.starts_with(b".deleted-") {
                remove_entry_all(&entry.path()).map_err(Error::Io)?;
                continue;
            }
            let is_dir = entry.file_type().map_err(Error::Io)?.is_dir();
            if !valid_id_bytes(name_bytes) || !is_dir {
                return Err(Error::Internal("unexpected storage entry".to_string()));
            }
            let name = std::str::from_utf8(name_bytes).expect("valid identifier is ASCII");
            if state.count >= max_files {
                return Err(Error::Internal(
                    "existing data exceeds configured file-count limit".to_string(),
                ));
            }
            let record = read_metadata_at(&root, name)?;
            let blob = fs::metadata(files_dir.join(name).join("blob")).map_err(Error::Io)?;
            state.used += blob.len() as i64;
            state.files.insert(record.id.clone(), record);
            state.count += 1;
        }
        Ok(Self {
            root,
            lock,
            quota,
            max_files,
            state: Mutex::new(state),
        })
    }

    /// Releases the directory lock by consuming the disk handle.
    pub fn close(self) {
        drop(self);
    }

    /// Creates a unique 0600 temporary file under `staging/`.
    pub fn temp(&self) -> Result<TempFile> {
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let name = format!("operation-{}-{counter}", std::process::id());
        let path = self.root.join("staging").join(name);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(Error::Io)?;
        Ok(TempFile::new(file, path))
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("storage state poisoned")
    }

    fn path(&self, id: &str, name: &str) -> PathBuf {
        self.root.join("files").join(id).join(name)
    }

    fn reserve(&self, record: &FileRecord, mut size: i64) -> Result<i64> {
        if !valid_id(&record.id) || record.size < 0 {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let mut state = self.lock_state();
        if state.files.contains_key(&record.id) || state.pending.contains(&record.id) {
            return Err(Error::Domain(DomainError::Conflict));
        }
        let available = self.quota - state.used;
        if state.count >= self.max_files || available < 0 {
            return Err(Error::Domain(DomainError::Quota));
        }
        if size < 0 {
            size = available;
        }
        if size > available {
            return Err(Error::Domain(DomainError::Quota));
        }
        state.used += size;
        state.count += 1;
        state.pending.insert(record.id.clone());
        Ok(size)
    }

    fn publish_inner<F>(&self, record: FileRecord, reserve_size: i64, write: F) -> Result<()>
    where
        F: FnOnce(&Path, i64) -> Result<i64>,
    {
        let reserved = self.reserve(&record, reserve_size)?;
        let mut reservation = Reservation {
            disk: self,
            id: record.id.clone(),
            reserved,
            armed: true,
        };
        let files_dir = self.root.join("files");
        let counter = NEXT_PENDING.fetch_add(1, Ordering::Relaxed);
        let pending_dir = files_dir.join(format!(".pending-{}-{counter}", std::process::id()));
        DirBuilder::new()
            .mode(0o700)
            .create(&pending_dir)
            .map_err(Error::Io)?;
        let _pending_guard = RemovePathGuard {
            path: pending_dir.clone(),
        };
        let written = write(&pending_dir.join("blob"), reserved)?;
        if written > reserved {
            return Err(Error::Domain(DomainError::Quota));
        }
        let data = serde_json::to_vec(&record).expect("metadata serialization cannot fail");
        let metadata_path = pending_dir.join("metadata.json");
        let mut metadata_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&metadata_path)
            .map_err(Error::Io)?;
        metadata_file.write_all(&data).map_err(Error::Io)?;
        metadata_file.sync_all().map_err(Error::Io)?;
        drop(metadata_file);
        sync_dir(&pending_dir)?;

        let mut state = self.lock_state();
        let final_dir = files_dir.join(&record.id);
        fs::rename(&pending_dir, &final_dir).map_err(Error::Io)?;
        state.files.insert(record.id.clone(), record);
        state.pending.remove(&reservation.id);
        state.used -= reserved - written;
        reservation.armed = false;
        sync_dir(&files_dir)
    }

    /// Stores a new file from a reader of unknown size.
    ///
    /// Reserves all currently available quota conservatively, copies at most
    /// `available + 1` bytes, rejects overflow with `Quota`, and rolls back the
    /// reservation/pending marker on any failure.
    pub fn put(&self, file: FileRecord, src: &mut dyn Read) -> Result<()> {
        // A generic reader has unknown size: reserve the available budget conservatively.
        self.publish_inner(file, -1, move |dest, limit| {
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(dest)
                .map_err(Error::Io)?;
            let mut limited = src.take((limit as u64) + 1);
            let copy_result = std::io::copy(&mut limited, &mut output).map_err(Error::Io);
            let sync_result = output.sync_all().map_err(Error::Io);
            drop(output);
            let copied = copy_result?;
            if copied as i64 > limit {
                return Err(Error::Domain(DomainError::Quota));
            }
            sync_result?;
            Ok(copied as i64)
        })
    }

    /// Publishes an owned completed staging file without copying it.
    ///
    /// The source must be a direct child of absolute `staging/`, a regular file
    /// with mode `0600`. Invalid paths reject without removing the source. Once
    /// validated, the source is consumed on both success and failure: the caller
    /// must not reuse or remove its old pathname.
    pub fn publish(&self, file: FileRecord, source: impl AsRef<Path>) -> Result<()> {
        let absolute = std::path::absolute(source.as_ref()).map_err(Error::Io)?;
        let staging = std::path::absolute(self.root.join("staging")).map_err(Error::Io)?;
        if absolute.parent() != Some(staging.as_path()) {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let info = fs::symlink_metadata(&absolute).map_err(Error::Io)?;
        if !info.is_file() || mode_bits(&info) != 0o600 {
            return Err(Error::Domain(DomainError::Invalid));
        }
        let mut moved = false;
        let result = self.publish_inner(file, info.len() as i64, |dest, _limit| {
            let input = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&absolute)
                .map_err(Error::Io)?;
            let current = input.metadata().map_err(Error::Io)?;
            verify_owned_source(&info, &current)?;
            let sync_result = input.sync_all().map_err(Error::Io);
            drop(input);
            sync_result?;
            fs::rename(&absolute, dest).map_err(Error::Io)?;
            moved = true;
            Ok(info.len() as i64)
        });
        if !moved {
            let _ = fs::remove_file(&absolute);
        }
        result
    }

    /// Returns a cloned metadata record or `NotFound`.
    pub fn get(&self, id: &str) -> Result<FileRecord> {
        let state = self.lock_state();
        state
            .files
            .get(id)
            .cloned()
            .ok_or(Error::Domain(DomainError::NotFound))
    }

    /// Opens the stored blob file or returns `NotFound`.
    pub fn open(&self, id: &str) -> Result<File> {
        let state = self.lock_state();
        if !state.files.contains_key(id) {
            return Err(Error::Domain(DomainError::NotFound));
        }
        match File::open(self.path(id, "blob")) {
            Ok(file) => Ok(file),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(Error::Domain(DomainError::NotFound))
            }
            Err(error) => Err(Error::Io(error)),
        }
    }

    /// Deletes an indexed file through a tombstone rename.
    pub fn delete(&self, id: &str) -> Result<()> {
        if !valid_id(id) {
            return Err(Error::Domain(DomainError::NotFound));
        }
        let mut state = self.lock_state();
        self.remove_locked(&mut state, id)
    }

    fn remove_locked(&self, state: &mut State, id: &str) -> Result<()> {
        if !state.files.contains_key(id) {
            return Err(Error::Domain(DomainError::NotFound));
        }
        let blob_path = self.path(id, "blob");
        let info = match fs::metadata(&blob_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::Domain(DomainError::NotFound));
            }
            Err(error) => return Err(Error::Io(error)),
        };
        let parent = self.root.join("files");
        let tombstone = parent.join(format!(".deleted-{id}"));
        fs::rename(parent.join(id), &tombstone).map_err(Error::Io)?;
        // Publish the revocation atomically before removing any part of the bundle.
        sync_dir(&parent)?;
        remove_entry_all(&tombstone).map_err(Error::Io)?;
        state.files.remove(id);
        state.used -= info.len() as i64;
        state.count -= 1;
        sync_dir(&parent)
    }

    /// Deletes all files expired at `now`.
    pub fn cleanup(&self, now: Timestamp) -> Result<()> {
        let expired: Vec<String> = {
            let state = self.lock_state();
            state
                .files
                .iter()
                .filter(|(_, record)| now >= record.expires_at)
                .map(|(id, _)| id.clone())
                .collect()
        };
        for id in expired {
            match self.delete(&id) {
                Ok(()) => {}
                Err(error) if error.domain() == Some(DomainError::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Creates or verifies the data volume master-key fingerprint.
    pub fn bind_identity(&self, identity: &[u8]) -> Result<()> {
        let state = self.lock_state();
        if identity.len() != 32 {
            return Err(Error::Internal("invalid key fingerprint".to_string()));
        }
        let path = self.root.join("key-id");
        match fs::read(&path) {
            Ok(current) => {
                if current != identity {
                    return Err(Error::Internal(
                        "master key does not match data volume".to_string(),
                    ));
                }
                return Ok(());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::Io(error)),
        }
        if state.count != 0 {
            return Err(Error::Internal(
                "existing data volume is missing key identity".to_string(),
            ));
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(Error::Io)?;
        file.write_all(identity).map_err(Error::Io)?;
        file.sync_all().map_err(Error::Io)?;
        drop(file);
        sync_dir(&self.root)
    }

    /// Returns whether any indexed file uses legacy server encryption.
    pub fn has_legacy_files(&self) -> bool {
        let state = self.lock_state();
        state.files.values().any(|record| !record.client_encrypted)
    }
}

impl Repository for Disk {
    fn put(&self, file: FileRecord, src: &mut dyn Read) -> Result<()> {
        Disk::put(self, file, src)
    }

    fn get(&self, id: &str) -> Result<FileRecord> {
        Disk::get(self, id)
    }

    fn open(&self, id: &str) -> Result<File> {
        Disk::open(self, id)
    }

    fn delete(&self, id: &str) -> Result<()> {
        Disk::delete(self, id)
    }

    fn cleanup(&self, now: Timestamp) -> Result<()> {
        Disk::cleanup(self, now)
    }

    fn publish_staged(&self, file: FileRecord, source: &Path) -> Result<()> {
        Disk::publish(self, file, source)
    }
}

#[cfg(test)]
mod private_tests {
    use super::*;

    #[test]
    fn publish_overrun_and_identity_mismatch_are_rejected() {
        let root =
            std::env::temp_dir().join(format!("sendly-storage-private-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let disk = Disk::new(&root, 100, 10).expect("disk");
        let record = FileRecord {
            id: "00000000000000000000000000000001".to_string(),
            ..FileRecord::default()
        };
        let error = disk
            .publish_inner(record, 5, |_dest, _limit| Ok(6))
            .expect_err("overrun");
        assert_eq!(error.domain(), Some(DomainError::Quota));

        let first = root.join("first");
        let second = root.join("second");
        fs::write(&first, b"a").expect("first");
        fs::write(&second, b"bb").expect("second");
        let first_meta = fs::metadata(&first).expect("first metadata");
        let second_meta = fs::metadata(&second).expect("second metadata");
        verify_owned_source(&first_meta, &first_meta).expect("same file");
        let mismatch = verify_owned_source(&first_meta, &second_meta).expect_err("mismatch");
        assert_eq!(mismatch.domain(), Some(DomainError::Invalid));

        let locked = root.join("locked");
        fs::create_dir(&locked).expect("locked dir");
        fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).expect("chmod locked");
        let blocked = locked.join("entry");
        assert!(remove_entry_all(&blocked).is_err());
        fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))
            .expect("restore locked");
        drop(disk);
        fs::remove_dir_all(&root).expect("cleanup");
    }
}
