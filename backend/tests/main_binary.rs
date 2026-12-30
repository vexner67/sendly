use std::fs::{self, DirBuilder};
use std::io::{BufRead, BufReader, Cursor, Read};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use sendly_backend::domain::FileRecord;
use sendly_backend::storage::Disk;
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::{Duration as TimeDuration, OffsetDateTime};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn private() -> Self {
        let unique = NEXT_ROOT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("sendly-main-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .expect("create temp root");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_sendly")
}

fn base_command(data_dir: &Path) -> Command {
    let mut command = Command::new(binary());
    command
        .env_clear()
        .env("SENDLY_DATA_DIR", data_dir)
        .env("SENDLY_ADDR", "127.0.0.1:0")
        .env("SENDLY_PUBLIC_URL", "http://localhost:8080")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let status = child.wait().expect("wait after kill");
            panic!("process did not exit within {timeout:?}: {status}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn read_listening_line(child: &mut Child) -> Value {
    let stdout = child.stdout.take().expect("stdout");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        if reader.read_line(&mut line).is_ok() {
            let _ = tx.send(line);
        }
    });
    let line = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("listening log line");
    serde_json::from_str(line.trim()).expect("json log line")
}

fn stop_with_sigterm(child: &mut Child) {
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
    let status = wait_with_timeout(child, Duration::from_secs(5));
    assert!(
        status.success(),
        "expected clean exit after SIGTERM: {status}"
    );
}

fn drain(mut pipe: impl Read + Send + 'static) -> String {
    let mut text = String::new();
    let _ = pipe.read_to_string(&mut text);
    text
}

fn put_legacy_file(root: &Path) {
    let disk = Disk::new(root, 1 << 20, 100).expect("disk");
    let now = OffsetDateTime::now_utc();
    let id = "legacyaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let record = FileRecord {
        id: id.to_string(),
        name: "legacy.txt".to_string(),
        size: 4,
        created_at: now,
        expires_at: now + TimeDuration::hours(1),
        recovery_capsule: String::new(),
        client_encrypted: false,
        envelope: Default::default(),
        delete_hash: Vec::new(),
    };
    disk.put(record, &mut Cursor::new(b"blob"))
        .expect("put legacy");
    disk.close();
}

#[test]
fn invalid_config_exits_one_with_json_stdout_error() {
    let root = TempRoot::private();
    let output = base_command(root.path())
        .env("SENDLY_PUBLIC_URL", "http://example.com")
        .output()
        .expect("run binary");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let line = stdout.lines().last().expect("error log line");
    let log: Value = serde_json::from_str(line).expect("json log");
    assert_eq!(log["level"], "ERROR");
    assert_eq!(log["msg"], "service stopped");
    assert!(log["error"]
        .as_str()
        .unwrap()
        .contains("PUBLIC_URL requires HTTPS outside localhost"));
}

#[test]
fn legacy_files_without_master_key_fail_with_exact_message() {
    let root = TempRoot::private();
    put_legacy_file(root.path());
    let output = base_command(root.path()).output().expect("run binary");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let log: Value =
        serde_json::from_str(stdout.lines().last().expect("error line")).expect("json log");
    assert_eq!(log["level"], "ERROR");
    assert_eq!(log["msg"], "service stopped");
    assert_eq!(
        log["error"],
        "existing server-encrypted files require their original SENDLY_MASTER_KEY"
    );
}

#[test]
fn e2ee_only_startup_does_not_bind_identity_and_stops_on_sigterm() {
    let root = TempRoot::private();
    let key = base64::engine::general_purpose::STANDARD.encode([9u8; 32]);
    let mut child = base_command(root.path())
        .env("SENDLY_MASTER_KEY", key)
        .spawn()
        .expect("spawn binary");
    let log = read_listening_line(&mut child);
    assert_eq!(log["level"], "INFO");
    assert_eq!(log["msg"], "listening");
    assert_eq!(log["address"], "127.0.0.1:0");
    assert!(!root.path().join("key-id").exists());
    stop_with_sigterm(&mut child);
    let stderr = drain(child.stderr.take().expect("stderr"));
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn legacy_startup_binds_master_key_fingerprint_identity() {
    let root = TempRoot::private();
    put_legacy_file(root.path());
    let key_bytes = [9u8; 32];
    let key = base64::engine::general_purpose::STANDARD.encode(key_bytes);
    let fingerprint = Sha256::digest(key_bytes);
    fs::write(root.path().join("key-id"), fingerprint.as_slice()).expect("pre-existing key-id");
    let mut child = base_command(root.path())
        .env("SENDLY_MASTER_KEY", key)
        .spawn()
        .expect("spawn binary");
    let log = read_listening_line(&mut child);
    assert_eq!(log["msg"], "listening");
    let identity = fs::read(root.path().join("key-id")).expect("key-id");
    assert_eq!(identity, fingerprint.as_slice());
    stop_with_sigterm(&mut child);
}
