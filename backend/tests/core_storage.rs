use sendly_backend::domain::{DomainError, Error, FileRecord, Repository, Timestamp};
use sendly_backend::storage::*;
use sendly_backend::Result;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;
use time::OffsetDateTime;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn with_mode(mode: u32) -> Self {
        let unique = NEXT_ROOT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("sendly-storage-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        DirBuilder::new()
            .mode(mode)
            .create(&path)
            .expect("create temp root");
        Self { path }
    }

    fn private() -> Self {
        Self::with_mode(0o700)
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn test_id(n: u32) -> String {
    format!("{n:032}")
}

fn now() -> Timestamp {
    OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_700_000_000)
}

fn record(id: &str) -> FileRecord {
    FileRecord {
        id: id.to_string(),
        expires_at: now() + time::Duration::hours(1),
        ..FileRecord::default()
    }
}

fn attempt(call: impl FnOnce() -> Result<()>) -> Error {
    call().expect_err("expected error")
}

#[test]
fn persistence_restart_and_limits() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 10, 2).expect("open");
    let other_lock = Disk::new(root.path(), 10, 2).expect_err("locked");
    assert_eq!(other_lock.to_string(), "data directory already locked");

    let mut m = record(&test_id(1));
    m.expires_at = now() + time::Duration::hours(1);
    disk.put(m.clone(), &mut Cursor::new(b"hello"))
        .expect("put");
    assert_eq!(
        disk.get("../../etc/passwd").unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    disk.close();

    let disk = Disk::new(root.path(), 10, 2).expect("reopen");
    let loaded = disk.get(&m.id).expect("persisted");
    assert_eq!(loaded, m);
    let mut other = record(&test_id(2));
    other.expires_at = now() + time::Duration::hours(1);
    assert_eq!(
        attempt(|| disk.put(other.clone(), &mut Cursor::new(vec![0u8; 6]))).domain(),
        Some(DomainError::Quota)
    );
    disk.cleanup(now() + time::Duration::hours(2))
        .expect("cleanup");
    assert_eq!(
        disk.get(&m.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    disk.put(other, &mut Cursor::new(vec![0u8; 10]))
        .expect("reclaimed quota");
}

#[test]
fn lock_is_exclusive_and_released_on_close() {
    let root = TempRoot::private();
    let first = Disk::new(root.path(), 100, 10).expect("first");
    let error = Disk::new(root.path(), 100, 10).expect_err("locked");
    assert_eq!(error.to_string(), "data directory already locked");
    first.close();
    let second = Disk::new(root.path(), 100, 10).expect("after close");
    drop(second);
}

#[test]
fn root_privacy_and_limits() {
    let root = TempRoot::private();
    for (quota, max_files) in [(0, 10), (10, 0), (-1, 10)] {
        let error = Disk::new(root.path(), quota, max_files).expect_err("invalid limits");
        assert_eq!(error.to_string(), "invalid storage limits");
    }

    let open_root = TempRoot::with_mode(0o755);
    let error = Disk::new(open_root.path(), 100, 10).expect_err("mode");
    assert_eq!(
        error.to_string(),
        "data directory must be a private directory (0700)"
    );

    let file_root = TempRoot::private();
    let file_path = file_root.path().join("root-file");
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&file_path)
        .expect("file root");
    let error = Disk::new(&file_path, 100, 10).expect_err("not dir");
    assert_eq!(
        error.to_string(),
        "data directory must be a private directory (0700)"
    );

    let nested = TempRoot::private();
    let nested_path = nested.path().join("a").join("b");
    let disk = Disk::new(&nested_path, 100, 10).expect("recursive create");
    assert_eq!(
        fs::symlink_metadata(&nested_path)
            .expect("stat")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    disk.close();
}

#[test]
fn startup_cleans_staging_and_tombstones_and_rebuilds_index() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 10, 4).expect("open");
    for id in [1, 2] {
        disk.put(record(&test_id(id)), &mut Cursor::new(b"abcd"))
            .expect("put");
    }
    disk.close();

    fs::write(root.path().join("staging").join("junk"), b"stale").expect("junk");
    fs::write(
        root.path().join("files").join(".pending-file"),
        b"pending-file",
    )
    .expect("pending file");
    fs::write(
        root.path().join("files").join(".deleted-file"),
        b"deleted-file",
    )
    .expect("deleted file");
    fs::create_dir_all(root.path().join("files").join(".pending-old")).expect("pending");
    fs::create_dir_all(root.path().join("files").join(".deleted-old")).expect("deleted");
    let disk = Disk::new(root.path(), 10, 4).expect("reopen");
    assert!(fs::read_dir(root.path().join("staging"))
        .expect("staging")
        .next()
        .is_none());
    assert_eq!(
        fs::symlink_metadata(root.path().join("staging"))
            .expect("staging meta")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert!(!root.path().join("files").join(".pending-old").exists());
    assert!(!root.path().join("files").join(".deleted-old").exists());
    assert!(disk.get(&test_id(1)).is_ok());
    assert!(disk.get(&test_id(2)).is_ok());
    assert_eq!(
        attempt(|| disk.put(record(&test_id(3)), &mut Cursor::new(vec![0u8; 3]))).domain(),
        Some(DomainError::Quota)
    );
    disk.put(record(&test_id(4)), &mut Cursor::new(vec![0u8; 2]))
        .expect("two remaining bytes");
}

#[test]
fn startup_rejects_invalid_entries_and_metadata() {
    let root = TempRoot::private();
    let make_valid = |id: &str| {
        let disk = Disk::new(root.path(), 100, 10).expect("valid open");
        disk.put(record(id), &mut Cursor::new(b"data"))
            .expect("put");
        disk.close();
    };
    make_valid(&test_id(1));

    let invalid_path = root.path().join("files").join("not-an-id");
    fs::write(&invalid_path, b"x").expect("bad entry");
    let error = Disk::new(root.path(), 100, 10).expect_err("bad entry");
    assert_eq!(error.to_string(), "unexpected storage entry");
    assert!(!root.path().join("staging").exists());
    fs::remove_file(&invalid_path).expect("cleanup");

    let file_entry = root.path().join("files").join(test_id(2));
    fs::write(&file_entry, b"x").expect("file entry");
    let error = Disk::new(root.path(), 100, 10).expect_err("file entry");
    assert_eq!(error.to_string(), "unexpected storage entry");
    fs::remove_file(&file_entry).expect("cleanup");

    let missing_metadata = root.path().join("files").join(test_id(3));
    fs::create_dir(&missing_metadata).expect("dir");
    let error = Disk::new(root.path(), 100, 10).expect_err("missing meta");
    assert_eq!(error.domain(), Some(DomainError::NotFound));
    fs::remove_dir(&missing_metadata).expect("cleanup");

    make_valid(&test_id(4));
    let meta_path = root
        .path()
        .join("files")
        .join(test_id(4))
        .join("metadata.json");
    let original = fs::read(&meta_path).expect("meta");
    fs::write(&meta_path, b"not-json").expect("corrupt");
    assert!(Disk::new(root.path(), 100, 10).is_err());

    let wrong_id = String::from_utf8(original.clone())
        .expect("utf8")
        .replace(&test_id(4), &test_id(9));
    fs::write(&meta_path, wrong_id).expect("wrong id");
    assert_eq!(
        Disk::new(root.path(), 100, 10)
            .expect_err("wrong id")
            .to_string(),
        format!("invalid metadata for {}", test_id(4))
    );

    let negative = String::from_utf8(original.clone())
        .expect("utf8")
        .replace("\"size\":0", "\"size\":-1");
    fs::write(&meta_path, negative).expect("negative");
    assert_eq!(
        Disk::new(root.path(), 100, 10)
            .expect_err("negative")
            .to_string(),
        format!("invalid metadata for {}", test_id(4))
    );

    fs::write(&meta_path, original).expect("restore");
    fs::set_permissions(&meta_path, fs::Permissions::from_mode(0o000)).expect("chmod meta");
    let error = Disk::new(root.path(), 100, 10).expect_err("unreadable metadata");
    assert!(matches!(error, Error::Io(_)));
    fs::set_permissions(&meta_path, fs::Permissions::from_mode(0o600)).expect("restore meta");
    let blob_path = root.path().join("files").join(test_id(4)).join("blob");
    fs::remove_file(&blob_path).expect("remove blob");
    assert!(Disk::new(root.path(), 100, 10).is_err());
    fs::write(&blob_path, b"data").expect("restore blob");
    let disk = Disk::new(root.path(), 100, 10).expect("all valid again");
    disk.close();
}

#[test]
fn lowered_file_limit_fails_without_data_loss() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    for id in [1, 2] {
        disk.put(record(&test_id(id)), &mut Cursor::new(b"data"))
            .expect("put");
    }
    disk.close();
    let error = Disk::new(root.path(), 100, 1).expect_err("limit exceeded");
    assert_eq!(
        error.to_string(),
        "existing data exceeds configured file-count limit"
    );
    let exact = Disk::new(root.path(), 100, 2).expect("exact limit allowed");
    exact.close();
    let disk = Disk::new(root.path(), 100, 10).expect("data intact");
    assert!(disk.get(&test_id(1)).is_ok());
    assert!(disk.get(&test_id(2)).is_ok());
    disk.close();
}

#[test]
fn quota_conflict_pending_and_put_semantics() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 10, 2).expect("open");
    let mut invalid = record("not-valid");
    assert_eq!(
        attempt(|| disk.put(invalid.clone(), &mut Cursor::new(b"x"))).domain(),
        Some(DomainError::Invalid)
    );
    invalid.id = test_id(1);
    invalid.size = -1;
    assert_eq!(
        attempt(|| disk.put(invalid.clone(), &mut Cursor::new(b"x"))).domain(),
        Some(DomainError::Invalid)
    );

    let first = record(&test_id(1));
    disk.put(first.clone(), &mut Cursor::new(b"12345"))
        .expect("first");
    assert_eq!(
        attempt(|| disk.put(first.clone(), &mut Cursor::new(b"x"))).domain(),
        Some(DomainError::Conflict)
    );
    assert_eq!(
        attempt(|| disk.put(record(&test_id(2)), &mut Cursor::new(b"123456"))).domain(),
        Some(DomainError::Quota)
    );
    disk.put(record(&test_id(2)), &mut Cursor::new(b"12345"))
        .expect("second");

    let root2 = TempRoot::private();
    let count_disk = Disk::new(root2.path(), 100, 1).expect("open");
    count_disk
        .put(record(&test_id(1)), &mut Cursor::new(b"x"))
        .expect("first");
    assert_eq!(
        attempt(|| count_disk.put(record(&test_id(2)), &mut Cursor::new(b"x"))).domain(),
        Some(DomainError::Quota)
    );
    count_disk.delete(&test_id(1)).expect("delete");
    count_disk
        .put(record(&test_id(2)), &mut Cursor::new(b"x"))
        .expect("after delete");
}

#[test]
fn put_reader_error_rolls_back_quota_and_pending() {
    struct FailingReader {
        first: bool,
    }
    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.first {
                self.first = false;
                let n = std::cmp::min(buf.len(), 2);
                buf[..n].fill(b'a');
                return Ok(n);
            }
            Err(std::io::Error::other("source failed"))
        }
    }
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 5, 1).expect("open");
    let err = attempt(|| disk.put(record(&test_id(1)), &mut FailingReader { first: true }));
    assert!(matches!(err, Error::Io(_)));
    disk.put(record(&test_id(1)), &mut Cursor::new(b"12345"))
        .expect("rollback released reservation");
}

#[test]
fn slow_copy_does_not_block_metadata_and_pending_conflicts() {
    struct PausedReader {
        started: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
        sent: bool,
    }
    impl Read for PausedReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if !self.sent {
                self.sent = true;
                let _ = self.started.send(());
                let _ = self.resume.recv();
                let n = std::cmp::min(buf.len(), 4);
                buf[..n].copy_from_slice(b"data");
                return Ok(n);
            }
            Ok(0)
        }
    }
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), 100, 10).expect("open"));
    let existing = record(&test_id(1));
    disk.put(existing.clone(), &mut Cursor::new(b"existing"))
        .expect("existing");
    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let slow_disk = Arc::clone(&disk);
    let slow = thread::spawn(move || {
        let mut reader = PausedReader {
            started: started_tx,
            resume: resume_rx,
            sent: false,
        };
        slow_disk.put(record(&test_id(2)), &mut reader)
    });
    started_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("started");
    assert_eq!(
        attempt(|| disk.put(record(&test_id(2)), &mut Cursor::new(b"x"))).domain(),
        Some(DomainError::Conflict)
    );
    let (read_tx, read_rx) = mpsc::channel();
    let read_disk = Arc::clone(&disk);
    let existing_id = existing.id.clone();
    thread::spawn(move || {
        let result = read_disk.get(&existing_id).map(|record| record.id);
        let _ = read_tx.send(result);
    });
    let got = read_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("metadata unblocked");
    assert_eq!(got.expect("get"), existing.id);
    resume_tx.send(()).expect("resume");
    slow.join().expect("join").expect("slow put");
    drop(disk);
}

#[test]
fn metadata_clone_and_open_behaviour() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    let mut original = record(&test_id(1));
    original.envelope.wrapped = vec![1];
    original.delete_hash = vec![2];
    disk.put(original.clone(), &mut Cursor::new(b"data"))
        .expect("put");
    original.envelope.wrapped[0] = 9;
    original.delete_hash[0] = 9;
    let got = disk.get(&test_id(1)).expect("get");
    assert_eq!(got.envelope.wrapped, vec![1]);
    assert_eq!(got.delete_hash, vec![2]);
    let mut copy = got.clone();
    copy.delete_hash[0] = 8;
    let again = disk.get(&test_id(1)).expect("again");
    assert_eq!(again.delete_hash, vec![2]);

    let mut file = disk.open(&test_id(1)).expect("open blob");
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).expect("read");
    assert_eq!(bytes, b"data");
    assert_eq!(
        disk.open(&test_id(2)).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    fs::remove_file(root.path().join("files").join(test_id(1)).join("blob")).expect("remove blob");
    assert_eq!(
        disk.open(&test_id(1)).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
}

#[test]
fn temp_and_publish_ownership_and_validation() {
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), 100, 10).expect("open"));
    let mut first_temp = disk.temp().expect("temp1");
    let second_temp = disk.temp().expect("temp2");
    assert_ne!(first_temp.path(), second_temp.path());
    for temp in [&first_temp, &second_temp] {
        assert_eq!(
            temp.path().parent(),
            Some(root.path().join("staging").as_path())
        );
        assert!(temp
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .expect("name")
            .starts_with("operation-"));
        assert_eq!(
            fs::symlink_metadata(temp.path())
                .expect("stat")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    second_temp.discard();

    first_temp.file_mut().write_all(&[7u8; 60]).expect("write");
    let source = first_temp.close();
    let mut published = record(&test_id(1));
    published.size = 60;
    disk.publish(published.clone(), &source).expect("publish");
    assert!(!source.exists());
    assert_eq!(disk.get(&test_id(1)).expect("get"), published);
    let mut blob = disk.open(&test_id(1)).expect("open");
    let mut content = Vec::new();
    blob.read_to_end(&mut content).expect("read");
    assert_eq!(content, vec![7u8; 60]);

    let mut duplicate_temp = disk.temp().expect("temp");
    duplicate_temp
        .file_mut()
        .write_all(&[1u8; 1])
        .expect("write");
    let duplicate_source = duplicate_temp.close();
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(1)), &duplicate_source)).domain(),
        Some(DomainError::Conflict)
    );
    assert!(!duplicate_source.exists());

    let mut over_temp = disk.temp().expect("temp");
    over_temp.file_mut().write_all(&[2u8; 60]).expect("write");
    let over_source = over_temp.close();
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(2)), &over_source)).domain(),
        Some(DomainError::Quota)
    );
    assert!(!over_source.exists());

    let external_root = TempRoot::private();
    let external_path = external_root.path().join("foreign");
    let mut external = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&external_path)
        .expect("external");
    external.write_all(b"abc").expect("write");
    drop(external);
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(3)), &external_path)).domain(),
        Some(DomainError::Invalid)
    );
    assert!(external_path.exists());

    let wrong_mode = root.path().join("staging").join("wrong-mode");
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o644)
        .open(&wrong_mode)
        .expect("create");
    file.write_all(b"abc").expect("write");
    drop(file);
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(4)), &wrong_mode)).domain(),
        Some(DomainError::Invalid)
    );
    assert!(wrong_mode.exists());
    fs::remove_file(&wrong_mode).expect("cleanup");

    let dir_source = root.path().join("staging").join("dir-source");
    fs::create_dir(&dir_source).expect("dir");
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(5)), &dir_source)).domain(),
        Some(DomainError::Invalid)
    );
    assert!(dir_source.exists());
    fs::remove_dir(&dir_source).expect("cleanup");

    let nested_source = root.path().join("staging").join("nested").join("file");
    fs::create_dir(root.path().join("staging").join("nested")).expect("nested");
    fs::write(&nested_source, b"abc").expect("write");
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(6)), &nested_source)).domain(),
        Some(DomainError::Invalid)
    );
    assert!(nested_source.exists());
    fs::remove_dir_all(root.path().join("staging").join("nested")).expect("cleanup");

    let missing_source = root.path().join("staging").join("missing");
    assert!(disk.publish(record(&test_id(7)), &missing_source).is_err());

    let concurrent_root = TempRoot::private();
    let concurrent = Arc::new(Disk::new(concurrent_root.path(), 100, 10).expect("open"));
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut handles = Vec::new();
    for n in [1, 2] {
        let d = Arc::clone(&concurrent);
        let b = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            let mut temp = d.temp().expect("temp");
            temp.file_mut().write_all(&[0u8; 60]).expect("write");
            let source = temp.close();
            b.wait();
            d.publish(record(&test_id(n)), &source)
        }));
    }
    let mut ok = 0;
    let mut quota = 0;
    for handle in handles {
        match handle.join().expect("join") {
            Ok(()) => ok += 1,
            Err(err) if err.domain() == Some(DomainError::Quota) => quota += 1,
            Err(err) => panic!("unexpected {err}"),
        }
    }
    assert_eq!((ok, quota), (1, 1));
    drop(disk);
    drop(concurrent);
}

#[test]
fn publish_failure_consumes_owned_source_and_put_quota() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 1, 10).expect("open");
    let mut temp = disk.temp().expect("temp");
    temp.file_mut().write_all(b"too large").expect("write");
    let source = temp.close();
    assert_eq!(
        attempt(|| disk.publish(record(&test_id(1)), &source)).domain(),
        Some(DomainError::Quota)
    );
    assert!(!source.exists());
    assert_eq!(
        attempt(|| disk.put(record(&test_id(2)), &mut Cursor::new(b"123"))).domain(),
        Some(DomainError::Quota)
    );
    disk.put(record(&test_id(2)), &mut Cursor::new(b"1"))
        .expect("quota rolled back");
}

#[test]
fn delete_recovery_capsule_and_cleanup_boundaries() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    let mut m = record(&test_id(1));
    m.size = 1;
    m.client_encrypted = true;
    m.recovery_capsule = "opaque-password-encrypted-capsule".to_string();
    disk.put(m.clone(), &mut Cursor::new(b"x")).expect("put");
    disk.close();
    let disk = Disk::new(root.path(), 100, 10).expect("reopen");
    let actual = disk.get(&m.id).expect("get");
    assert_eq!(actual.recovery_capsule, m.recovery_capsule);

    assert_eq!(
        disk.delete("bad").unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    assert_eq!(
        disk.delete(&test_id(9)).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    let blob = root.path().join("files").join(&m.id).join("blob");
    let saved = fs::read(&blob).expect("blob");
    fs::remove_file(&blob).expect("remove blob");
    assert_eq!(
        disk.delete(&m.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    fs::write(&blob, saved).expect("restore blob");
    disk.delete(&m.id).expect("delete");
    assert_eq!(
        disk.get(&m.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    assert!(!root
        .path()
        .join("files")
        .join(format!(".deleted-{}", m.id))
        .exists());

    let t0 = now();
    let mut first = record(&test_id(10));
    first.expires_at = t0;
    let mut second = record(&test_id(11));
    second.expires_at = t0 + time::Duration::seconds(10);
    disk.put(first.clone(), &mut Cursor::new(b"a"))
        .expect("put");
    disk.put(second.clone(), &mut Cursor::new(b"b"))
        .expect("put");
    disk.cleanup(t0).expect("cleanup exact boundary");
    assert_eq!(
        disk.get(&first.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    assert!(disk.get(&second.id).is_ok());
    disk.cleanup(t0 + time::Duration::seconds(10))
        .expect("cleanup second");
    assert_eq!(
        disk.get(&second.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    disk.cleanup(t0 + time::Duration::seconds(20))
        .expect("empty cleanup");

    let missing_blob_record = record(&test_id(12));
    let mut missing = missing_blob_record.clone();
    missing.expires_at = t0;
    disk.put(missing, &mut Cursor::new(b"c")).expect("put");
    fs::remove_file(
        root.path()
            .join("files")
            .join(&missing_blob_record.id)
            .join("blob"),
    )
    .expect("remove blob");
    disk.cleanup(t0 + time::Duration::seconds(1))
        .expect("notfound ignored");
    assert!(disk.get(&missing_blob_record.id).is_ok());

    let first_id = test_id(13);
    let second_id = test_id(14);
    for (id, expires) in [(&first_id, t0), (&second_id, t0)] {
        let mut expired = record(id);
        expired.expires_at = expires;
        disk.put(expired, &mut Cursor::new(b"d")).expect("put");
    }
    let files_dir = root.path().join("files");
    fs::set_permissions(&files_dir, fs::Permissions::from_mode(0o000)).expect("chmod");
    assert!(disk.cleanup(t0 + time::Duration::seconds(1)).is_err());
    fs::set_permissions(&files_dir, fs::Permissions::from_mode(0o700)).expect("restore");
    disk.close();
}

#[test]
fn bind_identity_lifecycle() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    for bad in [vec![], vec![1u8; 31], vec![1u8; 33]] {
        let error = disk.bind_identity(&bad).expect_err("bad id");
        assert_eq!(error.to_string(), "invalid key fingerprint");
    }
    let identity: Vec<u8> = (0u8..32).collect();
    disk.bind_identity(&identity).expect("bind");
    assert_eq!(
        fs::read(root.path().join("key-id")).expect("key-id"),
        identity
    );
    assert_eq!(
        fs::symlink_metadata(root.path().join("key-id"))
            .expect("meta")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    disk.bind_identity(&identity).expect("same identity");
    let mut changed = identity.clone();
    changed[0] = 1;
    assert_eq!(
        disk.bind_identity(&changed)
            .expect_err("mismatch")
            .to_string(),
        "master key does not match data volume"
    );
    disk.close();

    let data_root = TempRoot::private();
    let data_disk = Disk::new(data_root.path(), 100, 10).expect("open");
    data_disk
        .put(record(&test_id(1)), &mut Cursor::new(b"x"))
        .expect("put");
    assert_eq!(
        data_disk
            .bind_identity(&identity)
            .expect_err("missing")
            .to_string(),
        "existing data volume is missing key identity"
    );
    data_disk.close();

    let error_root = TempRoot::private();
    let error_disk = Disk::new(error_root.path(), 100, 10).expect("open");
    fs::create_dir(error_root.path().join("key-id")).expect("dir key-id");
    let error = error_disk.bind_identity(&identity).expect_err("read err");
    assert!(matches!(error, Error::Io(_)));
    error_disk.close();
}

#[test]
fn startup_propagates_cleanup_errors_and_recovers() {
    let root = TempRoot::private();
    let files_dir = root.path().join("files");
    DirBuilder::new()
        .mode(0o700)
        .create(&files_dir)
        .expect("files dir");
    fs::write(files_dir.join(".pending-file"), b"x").expect("pending file");
    fs::set_permissions(&files_dir, fs::Permissions::from_mode(0o500)).expect("chmod files");
    let error = Disk::new(root.path(), 100, 10).expect_err("cleanup error");
    assert!(matches!(error, Error::Io(_)));
    fs::set_permissions(&files_dir, fs::Permissions::from_mode(0o700)).expect("restore files");
    let disk = Disk::new(root.path(), 100, 10).expect("recovered");
    disk.close();
}

#[test]
fn open_and_delete_propagate_permission_errors() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    let id = test_id(1);
    disk.put(record(&id), &mut Cursor::new(b"data"))
        .expect("put");
    let blob = root.path().join("files").join(&id).join("blob");
    fs::set_permissions(&blob, fs::Permissions::from_mode(0o000)).expect("chmod blob");
    assert!(matches!(disk.open(&id), Err(Error::Io(_))));
    fs::set_permissions(&blob, fs::Permissions::from_mode(0o600)).expect("restore blob");
    let bundle = root.path().join("files").join(&id);
    fs::set_permissions(&bundle, fs::Permissions::from_mode(0o000)).expect("chmod bundle");
    assert!(matches!(disk.delete(&id), Err(Error::Io(_))));
    fs::set_permissions(&bundle, fs::Permissions::from_mode(0o700)).expect("restore bundle");
    disk.delete(&id).expect("delete");
    disk.close();
}

#[test]
fn bind_identity_propagates_creation_errors() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    let identity: Vec<u8> = (0u8..32).collect();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o500)).expect("chmod root");
    let error = disk.bind_identity(&identity).expect_err("root read only");
    assert!(matches!(error, Error::Io(_)));
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).expect("restore root");
    disk.close();
}

#[test]
fn valid_id_rejects_bad_shapes() {
    assert!(valid_id(&test_id(1)));
    let mixed = "abcdefghijklmnopqrstuvwxyz_-1234";
    assert_eq!(mixed.len(), 32);
    assert!(valid_id(mixed));
    for invalid in [
        "",
        "short",
        "../../etc/passwd",
        &"a".repeat(31),
        &"a".repeat(33),
    ] {
        assert!(!valid_id(invalid));
    }
    let invalid_char = format!("{}!", "a".repeat(31));
    assert!(!valid_id(&invalid_char));
}

#[test]
fn repository_trait_put_delegates() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    let repo: &dyn Repository = &disk;
    repo.put(record(&test_id(1)), &mut Cursor::new(b"data"))
        .expect("trait put");
    assert!(repo.get(&test_id(1)).is_ok());
    disk.close();
}

#[test]
fn startup_permission_errors_are_reported() {
    let parent = TempRoot::private();
    let child = parent.path().join("child");
    fs::set_permissions(parent.path(), fs::Permissions::from_mode(0o000)).expect("chmod parent");
    let error = Disk::new(&child, 100, 10).expect_err("locked parent");
    assert!(matches!(error, Error::Io(_)));
    fs::set_permissions(parent.path(), fs::Permissions::from_mode(0o700)).expect("restore parent");

    let root = TempRoot::private();
    fs::create_dir(root.path().join("staging")).expect("staging");
    fs::write(root.path().join(".lock"), b"").expect("lock file");
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o500)).expect("chmod root");
    let error = Disk::new(root.path(), 100, 10).expect_err("staging removal");
    assert!(matches!(error, Error::Io(_)));
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).expect("restore root");
    let disk = Disk::new(root.path(), 100, 10).expect("recovered");
    disk.close();
}

#[test]
fn has_legacy_files_tracks_records() {
    let root = TempRoot::private();
    let disk = Disk::new(root.path(), 100, 10).expect("open");
    assert!(!disk.has_legacy_files());
    let legacy = record(&test_id(1));
    assert!(!legacy.client_encrypted);
    disk.put(legacy.clone(), &mut Cursor::new(b"x"))
        .expect("put");
    assert!(disk.has_legacy_files());
    disk.delete(&legacy.id).expect("delete");
    assert!(!disk.has_legacy_files());
    let mut client = record(&test_id(2));
    client.client_encrypted = true;
    disk.put(client, &mut Cursor::new(b"x")).expect("put");
    assert!(!disk.has_legacy_files());
    disk.close();
    let disk = Disk::new(root.path(), 100, 10).expect("reopen");
    assert!(!disk.has_legacy_files());
    assert!(disk.get(&test_id(2)).is_ok());
    disk.close();
}
