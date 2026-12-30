use base64::Engine as _;
use sendly_backend::app::*;
use sendly_backend::cryptobox;
use sendly_backend::domain::{
    DomainError, Error, FileRecord, NoCancel, Repository, Result, Timestamp,
};
use sendly_backend::storage::Disk;
use sha2::{Digest, Sha256};
use std::fs::{self, DirBuilder, File};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;
use time::OffsetDateTime;
use zeroize::Zeroizing;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn private() -> Self {
        let unique = NEXT_ROOT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sendly-app-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .expect("create root");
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

struct Env {
    root: TempRoot,
    disk: Arc<Disk>,
    service: Arc<Service>,
    vault: Option<Arc<dyn Vault>>,
    clock_slot: Option<Arc<Mutex<Timestamp>>>,
}

impl Env {
    fn staging_entries(&self) -> usize {
        fs::read_dir(self.root.path().join("staging"))
            .expect("staging")
            .count()
    }

    fn now(&self) -> Timestamp {
        match &self.clock_slot {
            Some(slot) => *slot.lock().expect("clock"),
            None => OffsetDateTime::now_utc(),
        }
    }
}

fn standard_config() -> Config {
    Config {
        max_size: 4096,
        max_ttl: Duration::from_secs(3600),
        default_ttl: Duration::from_secs(3600),
        token_ttl: Duration::from_secs(60),
        concurrency: 2,
    }
}

fn fixed(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + time::Duration::seconds(seconds)
}

fn fixed_clock(initial: Timestamp) -> (Clock, Arc<Mutex<Timestamp>>) {
    let slot = Arc::new(Mutex::new(initial));
    let clock_slot = Arc::clone(&slot);
    let clock: Clock = Arc::new(move || *clock_slot.lock().expect("clock"));
    (clock, slot)
}

fn temp_factory(disk: &Arc<Disk>) -> TempFactory {
    let disk = Arc::clone(disk);
    Arc::new(move || disk.temp())
}

fn random_id() -> RandomId {
    Arc::new(cryptobox::id)
}

fn vault() -> Arc<dyn Vault> {
    Arc::new(cryptobox::Vault::new(&(0u8..32).collect::<Vec<_>>()).expect("vault"))
}

fn make_env(cfg: Config, vault: Option<Arc<dyn Vault>>, clock: Option<Clock>) -> Env {
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), 1 << 20, 100).expect("disk"));
    let repo: Arc<dyn Repository> = disk.clone();
    let service =
        Service::new(repo, vault.clone(), temp_factory(&disk), random_id(), cfg).expect("service");
    let service = match clock {
        Some(clock) => service.with_clock(clock),
        None => service,
    };
    Env {
        root,
        disk,
        service: Arc::new(service),
        vault,
        clock_slot: None,
    }
}

fn make_fixed_env(
    cfg: Config,
    vault: Option<Arc<dyn Vault>>,
    initial: Timestamp,
) -> (Env, Arc<Mutex<Timestamp>>) {
    let (clock, slot) = fixed_clock(initial);
    let mut env = make_env(cfg, vault, Some(clock));
    env.clock_slot = Some(Arc::clone(&slot));
    (env, slot)
}

fn e2ee_payload(fill: u8) -> Vec<u8> {
    let mut payload = CIPHERTEXT_MAGIC.as_bytes().to_vec();
    payload.extend_from_slice(&[fill; 64]);
    payload
}

fn upload_bytes(service: &Service, payload: &[u8]) -> Result<Created> {
    let mut body = Cursor::new(payload);
    service.upload(
        &NoCancel,
        Upload {
            body: Some(&mut body),
            ..Upload::default()
        },
    )
}

fn upload_with(
    service: &Service,
    body: &mut dyn Read,
    ttl: Duration,
    recovery_id: &str,
    recovery_capsule: &str,
) -> Result<Created> {
    service.upload(
        &NoCancel,
        Upload {
            ttl,
            body: Some(body),
            recovery_id,
            recovery_capsule,
        },
    )
}

struct LegacyFixture<'a> {
    disk: &'a Disk,
    vault: &'a dyn Vault,
    now: Timestamp,
    ttl: Duration,
    name: &'a str,
    password: &'a str,
    body: &'a [u8],
    size_override: Option<i64>,
}

fn legacy_upload_on(fixture: LegacyFixture<'_>) -> Result<Created> {
    let id = cryptobox::id();
    let secret = cryptobox::id();
    let (key, envelope) = fixture.vault.new_key(&id, fixture.password)?;
    let key = Zeroizing::new(key);
    let mut temp = fixture.disk.temp()?;
    fixture
        .vault
        .encrypt(temp.file_mut(), &mut Cursor::new(fixture.body), &key, &id)?;
    temp.file_mut()
        .seek(SeekFrom::Start(0))
        .expect("rewind fixture");
    let hash = Sha256::digest(secret.as_bytes());
    let record = FileRecord {
        id: id.clone(),
        name: fixture.name.to_string(),
        size: fixture.size_override.unwrap_or(fixture.body.len() as i64),
        created_at: fixture.now,
        expires_at: fixture.now + fixture.ttl,
        envelope,
        delete_hash: hash.to_vec(),
        ..FileRecord::default()
    };
    let result = fixture.disk.put(record.clone(), temp.file_mut());
    temp.discard();
    result?;
    Ok(Created {
        file: record,
        delete_token: secret,
    })
}

fn legacy_upload(env: &Env, name: &str, password: &str, body: &[u8]) -> Result<Created> {
    legacy_upload_sized(env, name, password, body, None)
}

fn legacy_upload_sized(
    env: &Env,
    name: &str,
    password: &str,
    body: &[u8],
    size_override: Option<i64>,
) -> Result<Created> {
    let vault = env.vault.as_ref().expect("vault for fixture");
    legacy_upload_on(LegacyFixture {
        disk: &env.disk,
        vault: vault.as_ref(),
        now: env.now(),
        ttl: env.service.limits().default_ttl,
        name,
        password,
        body,
        size_override,
    })
}

fn seed_legacy(
    disk: &Arc<Disk>,
    vault: &Arc<dyn Vault>,
    name: &str,
    password: &str,
    body: &[u8],
) -> Created {
    legacy_upload_on(LegacyFixture {
        disk,
        vault: vault.as_ref(),
        now: OffsetDateTime::now_utc(),
        ttl: Duration::from_secs(3600),
        name,
        password,
        body,
        size_override: None,
    })
    .expect("legacy fixture")
}

fn valid_recovery_id() -> &'static str {
    "abcdefghijklmnopqrstuvwxyz123456"
}

fn valid_capsule() -> String {
    format!(
        "1.{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([0x8du8; 153])
    )
}

struct DeleteOnOpen {
    inner: Arc<Disk>,
}

impl Repository for DeleteOnOpen {
    fn put(&self, file: FileRecord, src: &mut dyn Read) -> Result<()> {
        self.inner.put(file, src)
    }
    fn get(&self, id: &str) -> Result<FileRecord> {
        self.inner.get(id)
    }
    fn open(&self, id: &str) -> Result<File> {
        let file = self.inner.open(id)?;
        let _ = self.inner.delete(id);
        Ok(file)
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.inner.delete(id)
    }
    fn cleanup(&self, now: Timestamp) -> Result<()> {
        self.inner.cleanup(now)
    }
}

struct FallbackRepo {
    inner: Arc<Disk>,
}

impl Repository for FallbackRepo {
    fn put(&self, file: FileRecord, src: &mut dyn Read) -> Result<()> {
        self.inner.put(file, src)
    }
    fn get(&self, id: &str) -> Result<FileRecord> {
        self.inner.get(id)
    }
    fn open(&self, id: &str) -> Result<File> {
        self.inner.open(id)
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.inner.delete(id)
    }
    fn cleanup(&self, now: Timestamp) -> Result<()> {
        self.inner.cleanup(now)
    }
}

struct CancelOnOpen {
    inner: Arc<Disk>,
    flag: Arc<AtomicBool>,
}

impl Repository for CancelOnOpen {
    fn put(&self, file: FileRecord, src: &mut dyn Read) -> Result<()> {
        self.inner.put(file, src)
    }
    fn get(&self, id: &str) -> Result<FileRecord> {
        self.inner.get(id)
    }
    fn open(&self, id: &str) -> Result<File> {
        let file = self.inner.open(id)?;
        self.flag.store(true, Ordering::SeqCst);
        Ok(file)
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.inner.delete(id)
    }
    fn cleanup(&self, now: Timestamp) -> Result<()> {
        self.inner.cleanup(now)
    }
}

#[test]
fn service_construction_validates_config_and_limits() {
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), 1 << 20, 100).expect("disk"));
    let repo: Arc<dyn Repository> = disk.clone();
    let invalid = [
        Config {
            max_size: 0,
            ..standard_config()
        },
        Config {
            max_size: -1,
            ..standard_config()
        },
        Config {
            max_size: (1 << 40) + 1,
            ..standard_config()
        },
        Config {
            max_ttl: Duration::ZERO,
            ..standard_config()
        },
        Config {
            default_ttl: Duration::ZERO,
            ..standard_config()
        },
        Config {
            default_ttl: Duration::from_secs(3601),
            ..standard_config()
        },
        Config {
            token_ttl: Duration::ZERO,
            ..standard_config()
        },
        Config {
            concurrency: 0,
            ..standard_config()
        },
    ];
    for cfg in invalid {
        let error = match Service::new(repo.clone(), None, temp_factory(&disk), random_id(), cfg) {
            Ok(_) => panic!("invalid config accepted"),
            Err(error) => error,
        };
        assert_eq!(error.to_string(), "invalid application configuration");
    }
    let valid = Config {
        max_size: 1 << 40,
        max_ttl: Duration::from_secs(1),
        default_ttl: Duration::from_secs(1),
        token_ttl: Duration::from_secs(1),
        concurrency: 1,
    };
    let service =
        Service::new(repo, None, temp_factory(&disk), random_id(), valid).expect("boundary config");
    assert_eq!(service.limits(), valid);
}

#[test]
fn expiry_and_legacy_grants() {
    let fixed_now = fixed(1_700_000_000);
    let (env, slot) = make_fixed_env(standard_config(), Some(vault()), fixed_now);
    let password = "correct horse battery staple";
    let created = legacy_upload(&env, "x.bin", password, b"secret").expect("legacy upload");
    let access = env
        .service
        .unlock(&NoCancel, &created.file.id, password)
        .expect("unlock");
    assert_eq!(access.expires_at, fixed_now + time::Duration::seconds(60));
    let vault = env.vault.as_ref().expect("vault");
    let grant_data = vault.open_token(&access.token).expect("token");
    let grant: serde_json::Value = serde_json::from_slice(&grant_data).expect("grant json");
    assert_eq!(grant["id"], created.file.id);
    assert_eq!(
        grant["expires"],
        (fixed_now + time::Duration::seconds(60)).unix_timestamp()
    );
    let returned_key = base64::engine::general_purpose::STANDARD
        .decode(grant["key"].as_str().expect("key text"))
        .expect("key base64");
    let original_key = vault
        .open_key(&created.file.id, password, created.file.envelope.clone())
        .expect("open key");
    assert_eq!(returned_key, original_key);

    let other = legacy_upload(&env, "y.bin", password, b"").expect("other upload");
    assert_eq!(
        env.service
            .download(&NoCancel, &other.file.id, &access.token)
            .expect_err("cross-file grant")
            .domain(),
        Some(DomainError::Unauthorized)
    );

    *slot.lock().expect("clock") = fixed_now + time::Duration::seconds(60);
    assert_eq!(
        env.service
            .download(&NoCancel, &created.file.id, &access.token)
            .expect_err("expired grant at boundary")
            .domain(),
        Some(DomainError::Unauthorized)
    );
    *slot.lock().expect("clock") = fixed_now + time::Duration::seconds(3600);
    assert_eq!(
        env.service.metadata(&created.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    env.service.cleanup().expect("cleanup");
    env.service.cleanup().expect("cleanup again");
}

#[test]
fn concurrent_operations_are_bounded() {
    let env = make_env(standard_config(), Some(vault()), None);
    let created = legacy_upload(&env, "x", "", b"data").expect("upload");
    let mut first = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("first");
    let mut second = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("second");
    assert_eq!(
        env.service
            .download(&NoCancel, &created.file.id, "")
            .expect_err("busy")
            .domain(),
        Some(DomainError::Busy)
    );
    first.close();
    first.close();
    second.close();
    let mut handles = Vec::new();
    for _ in 0..8 {
        let service = Arc::clone(&env.service);
        let id = created.file.id.clone();
        handles.push(thread::spawn(move || {
            match service.download(&NoCancel, &id, "") {
                Ok(mut download) => {
                    download.close();
                    Ok(())
                }
                Err(error) if error.domain() == Some(DomainError::Busy) => Ok(()),
                Err(error) => Err(error.domain()),
            }
        }));
    }
    for handle in handles {
        assert_eq!(handle.join().expect("join"), Ok(()));
    }
}

#[test]
fn tampered_legacy_blob_is_rejected_and_temp_removed() {
    let env = make_env(standard_config(), Some(vault()), None);
    let created = legacy_upload(&env, "x", "", b"data").expect("upload");
    let blob = env
        .root
        .path()
        .join("files")
        .join(&created.file.id)
        .join("blob");
    let mut data = fs::read(&blob).expect("blob");
    let last = data.len() - 1;
    data[last] ^= 1;
    fs::write(&blob, data).expect("tamper");
    assert!(env
        .service
        .download(&NoCancel, &created.file.id, "")
        .is_err());
    assert_eq!(env.staging_entries(), 0);
    assert_eq!(
        env.service
            .download(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );
}

#[test]
fn e2ee_requires_no_server_vault() {
    let fixed_now = fixed(1_700_000_000);
    let (env, slot) = make_fixed_env(standard_config(), None, fixed_now);
    let payload = e2ee_payload(0x89);
    let created = upload_bytes(&env.service, &payload).expect("upload");
    assert!(created.file.client_encrypted);
    assert!(created.file.name.is_empty());
    assert!(created.file.envelope.wrapped.is_empty());
    assert_eq!(created.file.envelope.version, 0);
    assert_eq!(created.file.size, payload.len() as i64);
    assert!(!env.disk.has_legacy_files());
    let stored = env.disk.open(&created.file.id).expect("open blob");
    let mut actual = Vec::new();
    let mut stored = stored;
    stored.read_to_end(&mut actual).expect("read blob");
    assert_eq!(actual, payload);

    let mut download = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("download");
    let mut content = Vec::new();
    download.read_to_end(&mut content).expect("read download");
    download.close();
    download.close();
    assert_eq!(content, payload);
    assert_eq!(
        env.service
            .unlock(&NoCancel, &created.file.id, "password")
            .unwrap_err()
            .domain(),
        Some(DomainError::Invalid)
    );
    assert_eq!(
        env.service
            .delete(&created.file.id, "wrong")
            .unwrap_err()
            .domain(),
        Some(DomainError::Unauthorized)
    );
    *slot.lock().expect("clock") = fixed_now + time::Duration::hours(2);
    assert_eq!(
        env.service.metadata(&created.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    env.service.cleanup().expect("cleanup");
}

#[test]
fn upload_rejects_invalid_oversize_and_accepts_boundaries() {
    let env = make_env(standard_config(), None, None);
    let missing = Upload {
        body: None,
        ..Upload::default()
    };
    assert_eq!(
        env.service
            .upload(&NoCancel, missing)
            .expect_err("missing body")
            .domain(),
        Some(DomainError::Invalid)
    );
    for invalid in [
        b"plaintext".to_vec(),
        b"abc".to_vec(),
        Vec::new(),
        CIPHERTEXT_MAGIC.as_bytes().to_vec(),
        {
            let mut body = b"BADMAGIC".to_vec();
            body.extend_from_slice(&[0u8; 40]);
            body
        },
    ] {
        assert_eq!(
            upload_bytes(&env.service, &invalid)
                .expect_err("invalid")
                .domain(),
            Some(DomainError::Invalid)
        );
    }
    let min_payload: Vec<u8> = {
        let mut body = CIPHERTEXT_MAGIC.as_bytes().to_vec();
        body.resize(MIN_CIPHERTEXT_SIZE as usize, 0);
        body
    };
    let min = upload_bytes(&env.service, &min_payload).expect("min accepted");
    assert_eq!(min.file.size, MIN_CIPHERTEXT_SIZE);

    let cap = (standard_config().max_size + CIPHERTEXT_OVERHEAD) as usize;
    let exact = vec![0x11u8; cap];
    let mut exact_body = exact.clone();
    exact_body[..8].copy_from_slice(CIPHERTEXT_MAGIC.as_bytes());
    let exact_created = upload_bytes(&env.service, &exact_body).expect("exact cap");
    assert_eq!(exact_created.file.size, cap as i64);

    let oversize = {
        let mut body = exact_body;
        body.push(0);
        body
    };
    assert_eq!(
        upload_bytes(&env.service, &oversize)
            .expect_err("oversize")
            .domain(),
        Some(DomainError::TooLarge)
    );
    assert_eq!(env.staging_entries(), 0);
}

#[test]
fn upload_ttl_defaults_bounds_and_cancellation() {
    let fixed_now = fixed(1_700_000_000);
    let (env, _slot) = make_fixed_env(standard_config(), None, fixed_now);
    let payload = e2ee_payload(1);
    let default = upload_bytes(&env.service, &payload).expect("default ttl");
    assert_eq!(
        default.file.expires_at,
        fixed_now + standard_config().default_ttl
    );
    let mut body = Cursor::new(&payload);
    assert_eq!(
        upload_with(&env.service, &mut body, Duration::from_secs(59), "", "")
            .expect_err("short ttl")
            .domain(),
        Some(DomainError::Invalid)
    );
    let mut body = Cursor::new(&payload);
    assert_eq!(
        upload_with(&env.service, &mut body, Duration::from_secs(3601), "", "")
            .expect_err("long ttl")
            .domain(),
        Some(DomainError::Invalid)
    );
    let mut body = Cursor::new(&payload);
    let minute =
        upload_with(&env.service, &mut body, Duration::from_secs(60), "", "").expect("minute ttl");
    assert_eq!(
        minute.file.expires_at,
        fixed_now + time::Duration::seconds(60)
    );

    let short_default = Config {
        default_ttl: Duration::from_secs(30),
        ..standard_config()
    };
    let env_short = make_env(short_default, None, None);
    assert_eq!(
        upload_bytes(&env_short.service, &payload)
            .expect_err("default below minute")
            .domain(),
        Some(DomainError::Invalid)
    );

    struct CancelAfterMagic {
        data: Vec<u8>,
        pos: usize,
        flag: Arc<AtomicBool>,
    }
    impl Read for CancelAfterMagic {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = std::cmp::min(buf.len(), self.data.len() - self.pos);
            if n == 0 {
                return Ok(0);
            }
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            if self.pos >= CIPHERTEXT_MAGIC.len() {
                self.flag.store(true, Ordering::SeqCst);
            }
            Ok(n)
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let mut reader = CancelAfterMagic {
        data: payload.clone(),
        pos: 0,
        flag: Arc::clone(&flag),
    };
    let cancel = move || flag.load(Ordering::SeqCst);
    let error = env
        .service
        .upload(
            &cancel,
            Upload {
                body: Some(&mut reader),
                ..Upload::default()
            },
        )
        .expect_err("cancelled after magic");
    assert!(matches!(error, Error::Cancelled));

    struct CancelOnEof {
        data: Vec<u8>,
        pos: usize,
        flag: Arc<AtomicBool>,
    }
    impl Read for CancelOnEof {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos < self.data.len() {
                let n = std::cmp::min(buf.len(), self.data.len() - self.pos);
                buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            self.flag.store(true, Ordering::SeqCst);
            Ok(0)
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let mut reader = CancelOnEof {
        data: payload.clone(),
        pos: 0,
        flag: Arc::clone(&flag),
    };
    let cancel = move || flag.load(Ordering::SeqCst);
    let error = env
        .service
        .upload(
            &cancel,
            Upload {
                body: Some(&mut reader),
                ..Upload::default()
            },
        )
        .expect_err("cancelled after copy");
    assert!(matches!(error, Error::Cancelled));

    struct FailingAfterMagic {
        stage: u8,
    }
    impl Read for FailingAfterMagic {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.stage == 0 {
                let magic = CIPHERTEXT_MAGIC.as_bytes();
                let n = std::cmp::min(buf.len(), magic.len());
                buf[..n].copy_from_slice(&magic[..n]);
                self.stage = 1;
                return Ok(n);
            }
            if self.stage == 1 {
                self.stage = 2;
                return Err(std::io::Error::other("body failed"));
            }
            Ok(0)
        }
    }
    let mut reader = FailingAfterMagic { stage: 0 };
    let error = env
        .service
        .upload(
            &NoCancel,
            Upload {
                body: Some(&mut reader),
                ..Upload::default()
            },
        )
        .expect_err("body error");
    assert!(matches!(error, Error::Io(_)));

    struct FailImmediately;
    impl Read for FailImmediately {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("header failed"))
        }
    }
    let mut reader = FailImmediately;
    assert_eq!(
        env.service
            .upload(
                &NoCancel,
                Upload {
                    body: Some(&mut reader),
                    ..Upload::default()
                },
            )
            .expect_err("header error")
            .domain(),
        Some(DomainError::Invalid)
    );
    let cancel = || true;
    assert_eq!(
        env.service
            .upload(
                &cancel,
                Upload {
                    body: Some(&mut Cursor::new(&payload)),
                    ..Upload::default()
                },
            )
            .expect_err("cancelled before magic")
            .domain(),
        Some(DomainError::Invalid)
    );
}

#[test]
fn upload_recovery_pair_validation_and_persistence() {
    let fixed_now = fixed(1_700_000_000);
    let (env, slot) = make_fixed_env(standard_config(), Some(vault()), fixed_now);
    let payload = e2ee_payload(0x84);
    let capsule = valid_capsule();
    assert_eq!(capsule.len(), 206);
    let created = upload_with(
        &env.service,
        &mut Cursor::new(&payload),
        Duration::ZERO,
        valid_recovery_id(),
        &capsule,
    )
    .expect("recovery upload");
    assert_eq!(created.file.id, valid_recovery_id());
    assert_eq!(created.file.recovery_capsule, capsule);
    assert_eq!(
        env.service.recovery(&created.file.id).expect("recovery"),
        capsule
    );
    assert_eq!(
        env.service
            .metadata(&created.file.id)
            .expect("metadata")
            .recovery_capsule,
        capsule
    );

    let bad_capsule_205 = format!("1.{}", "A".repeat(203));
    let bad_capsule_prefix = format!("2.{}", &capsule[2..]);
    let bad_capsule_b64 = format!("1.{}*", &capsule[2..204]);
    let short_suffix = format!(
        "1.{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([1u8; 152])
    );
    let invalid_capsule_char = format!("1.{}!", &capsule[2..205]);
    let invalid_pairs: &[(&str, String)] = &[
        ("!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!", capsule.clone()),
        (valid_recovery_id(), invalid_capsule_char),
        (valid_recovery_id(), String::new()),
        ("", capsule.clone()),
        ("short", capsule.clone()),
        ("abcdefghijklmnopqrstuvwxyz12345!", capsule.clone()),
        ("abcdefghijklmnopqrstuvwxyz1234567", capsule.clone()),
        (valid_recovery_id(), bad_capsule_205),
        (valid_recovery_id(), bad_capsule_prefix),
        (valid_recovery_id(), bad_capsule_b64),
        (valid_recovery_id(), short_suffix),
    ];
    for (id, cap) in invalid_pairs {
        let err = upload_with(
            &env.service,
            &mut Cursor::new(&payload),
            Duration::ZERO,
            id,
            cap,
        )
        .expect_err("invalid recovery pair");
        assert_eq!(
            err.domain(),
            Some(DomainError::Invalid),
            "for {id:?}/{cap:?}"
        );
    }
    assert_eq!(env.staging_entries(), 0);

    let no_capsule = upload_bytes(&env.service, &payload).expect("plain upload");
    assert_eq!(
        env.service
            .recovery(&no_capsule.file.id)
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );
    let legacy = legacy_upload(&env, "legacy", "", b"x").expect("legacy");
    assert_eq!(
        env.service.recovery(&legacy.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    *slot.lock().expect("clock") = fixed_now + time::Duration::hours(2);
    assert_eq!(
        env.service.recovery(&created.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
}

#[test]
fn unlock_validation_grants_and_missing_vault() {
    let fixed_now = fixed(1_700_000_000);
    let (env, slot) = make_fixed_env(standard_config(), Some(vault()), fixed_now);
    let long_password = "a".repeat(MAX_PASSWORD_BYTES + 1);
    assert_eq!(
        env.service
            .unlock(&NoCancel, "missing", &long_password)
            .expect_err("password cap")
            .domain(),
        Some(DomainError::Invalid)
    );
    let created = legacy_upload(&env, "x", "pw", b"secret").expect("upload");
    assert_eq!(
        env.service
            .unlock(&NoCancel, "missing", "pw")
            .expect_err("missing")
            .domain(),
        Some(DomainError::NotFound)
    );
    assert_eq!(
        env.service
            .unlock(&NoCancel, &created.file.id, "wrong")
            .expect_err("wrong password")
            .domain(),
        Some(DomainError::Unauthorized)
    );
    let cancel = || true;
    let error = env
        .service
        .unlock(&cancel, &created.file.id, "pw")
        .expect_err("cancelled");
    assert!(matches!(error, Error::Cancelled));

    let access = env
        .service
        .unlock(&NoCancel, &created.file.id, "pw")
        .expect("unlock");
    let json = serde_json::to_value(&access).expect("access json");
    assert!(json["token"].as_str().is_some());
    assert!(json["expires_at"].as_str().expect("time").ends_with('Z'));

    let e2ee = upload_bytes(&env.service, &e2ee_payload(3)).expect("e2ee");
    assert_eq!(
        env.service
            .unlock(&NoCancel, &e2ee.file.id, "pw")
            .expect_err("policy file")
            .domain(),
        Some(DomainError::Invalid)
    );

    *slot.lock().expect("clock") = fixed_now + time::Duration::hours(2);
    assert_eq!(
        env.service
            .unlock(&NoCancel, &created.file.id, "pw")
            .expect_err("expired")
            .domain(),
        Some(DomainError::NotFound)
    );

    let expiry_cfg = Config {
        default_ttl: Duration::from_secs(60),
        token_ttl: Duration::from_secs(300),
        ..standard_config()
    };
    let (expiry_env, _expiry_slot) = make_fixed_env(expiry_cfg, Some(vault()), fixed_now);
    let file = legacy_upload(&expiry_env, "x", "", b"x").expect("upload");
    let access = expiry_env
        .service
        .unlock(&NoCancel, &file.file.id, "")
        .expect("unlock");
    assert_eq!(access.expires_at, fixed_now + time::Duration::seconds(60));
    assert_eq!(
        expiry_env
            .disk
            .get(&file.file.id)
            .expect("record")
            .expires_at,
        fixed_now + time::Duration::seconds(60)
    );
}

#[test]
fn legacy_operations_fail_cleanly_without_vault() {
    let env = make_env(standard_config(), Some(vault()), None);
    let legacy = legacy_upload(&env, "x", "", b"secret").expect("upload");
    let repo: Arc<dyn Repository> = env.disk.clone();
    let service = Service::new(
        repo,
        None,
        temp_factory(&env.disk),
        random_id(),
        standard_config(),
    )
    .expect("service");
    let error = service
        .unlock(&NoCancel, &legacy.file.id, "")
        .expect_err("unlock no vault");
    assert!(matches!(error, Error::Internal(_)));
    let error = service
        .download(&NoCancel, &legacy.file.id, "")
        .expect_err("download no vault");
    assert!(matches!(error, Error::Internal(_)));
    assert_eq!(env.staging_entries(), 0);

    let e2ee = upload_bytes(&service, &e2ee_payload(5)).expect("e2ee without vault");
    assert!(service.metadata(&e2ee.file.id).is_ok());
    assert!(matches!(
        service.unlock(&NoCancel, &e2ee.file.id, "pw"),
        Err(Error::Domain(DomainError::Invalid))
    ));
    assert!(service.metadata(&legacy.file.id).is_ok());
}

#[test]
fn e2ee_download_streams_directly_and_releases_slots() {
    let env = make_env(standard_config(), None, None);
    let payload = e2ee_payload(0x8a);
    let created = upload_bytes(&env.service, &payload).expect("upload");
    assert_eq!(env.staging_entries(), 0);
    let mut download = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("download");
    assert_eq!(env.staging_entries(), 0);
    let mut content = Vec::new();
    download.read_to_end(&mut content).expect("read");
    assert_eq!(content, payload);
    download.close();
    download.close();
    let mut after_close = [0u8; 1];
    assert_eq!(download.read(&mut after_close).expect("read closed"), 0);
    assert_eq!(env.staging_entries(), 0);
    let stored = env.disk.open(&created.file.id).expect("stored blob");
    drop(stored);

    let cancel = || true;
    assert!(matches!(
        env.service.download(&cancel, &created.file.id, ""),
        Err(Error::Cancelled)
    ));
    assert_eq!(env.staging_entries(), 0);
    let mut first = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("slot released after cancel");
    let mut second = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("second slot");
    assert_eq!(
        env.service
            .download(&NoCancel, &created.file.id, "")
            .unwrap_err()
            .domain(),
        Some(DomainError::Busy)
    );
    first.close();
    second.close();

    let blob = env
        .root
        .path()
        .join("files")
        .join(&created.file.id)
        .join("blob");
    let original = fs::read(&blob).expect("blob");
    fs::write(&blob, &original[..original.len() - 1]).expect("truncate");
    assert!(env
        .service
        .download(&NoCancel, &created.file.id, "")
        .is_err());
    assert_eq!(env.staging_entries(), 0);
    fs::write(&blob, &original).expect("restore");
    let mut a = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("slot free a");
    let mut b = env
        .service
        .download(&NoCancel, &created.file.id, "")
        .expect("slot free b");
    a.close();
    b.close();

    fs::remove_file(&blob).expect("remove blob");
    fs::create_dir(&blob).expect("directory blob");
    assert!(env
        .service
        .download(&NoCancel, &created.file.id, "")
        .is_err());
    assert_eq!(env.staging_entries(), 0);
}

#[test]
fn e2ee_download_rechecks_metadata_after_open() {
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), 1 << 20, 100).expect("disk"));
    let repo: Arc<dyn Repository> = Arc::new(DeleteOnOpen {
        inner: Arc::clone(&disk),
    });
    let cfg = Config {
        concurrency: 1,
        ..standard_config()
    };
    let service = Service::new(repo, None, temp_factory(&disk), random_id(), cfg).expect("service");
    let created = upload_bytes(&service, &e2ee_payload(0x6c)).expect("upload");
    assert_eq!(
        service
            .download(&NoCancel, &created.file.id, "")
            .expect_err("deleted during open")
            .domain(),
        Some(DomainError::NotFound)
    );
    assert_eq!(
        fs::read_dir(root.path().join("staging"))
            .expect("staging")
            .count(),
        0
    );
    assert_eq!(
        service
            .download(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );
}

#[test]
fn legacy_download_temp_cleanup_and_protected_grants() {
    let fixed_now = fixed(1_700_000_000);
    let (env, slot) = make_fixed_env(standard_config(), Some(vault()), fixed_now);

    let legacy = legacy_upload(&env, "legacy.txt", "", b"legacy content").expect("legacy upload");
    let mut download = env
        .service
        .download(&NoCancel, &legacy.file.id, "")
        .expect("legacy download");
    assert_eq!(env.staging_entries(), 1);
    let mut content = Vec::new();
    download.read_to_end(&mut content).expect("read legacy");
    assert_eq!(content, b"legacy content");
    download.close();
    download.close();
    assert_eq!(env.staging_entries(), 0);
    assert!(env.disk.open(&legacy.file.id).is_ok());

    let protected = legacy_upload(&env, "secret.txt", "pw", b"secret").expect("protected upload");
    let other = legacy_upload(&env, "other.txt", "pw", b"other").expect("other upload");
    for token in ["", "wrong"] {
        assert_eq!(
            env.service
                .download(&NoCancel, &protected.file.id, token)
                .expect_err("unauthorized")
                .domain(),
            Some(DomainError::Unauthorized)
        );
    }
    let access = env
        .service
        .unlock(&NoCancel, &protected.file.id, "pw")
        .expect("unlock");
    assert_eq!(
        env.service
            .download(&NoCancel, &other.file.id, &access.token)
            .expect_err("cross file")
            .domain(),
        Some(DomainError::Unauthorized)
    );
    let mut download = env
        .service
        .download(&NoCancel, &protected.file.id, &access.token)
        .expect("grant download");
    let mut content = Vec::new();
    download.read_to_end(&mut content).expect("read protected");
    assert_eq!(content, b"secret");
    download.close();

    let vault = env.vault.as_ref().expect("vault");
    let key = vault
        .open_key(&protected.file.id, "pw", protected.file.envelope.clone())
        .expect("key");
    let key_b64 = base64::engine::general_purpose::STANDARD.encode(&key);
    let now_unix = fixed_now.unix_timestamp();
    let malformed = [
            vault.seal_token(b"not json").expect("token"),
            vault.seal_token(b"{}").expect("token"),
            vault
                .seal_token(
                    serde_json::json!({"id": "other", "key": key_b64, "expires": now_unix + 100})
                        .to_string()
                        .as_bytes(),
                )
                .expect("token"),
            vault
                .seal_token(
                    serde_json::json!({"id": protected.file.id, "key": key_b64, "expires": now_unix})
                        .to_string()
                        .as_bytes(),
                )
                .expect("token"),
            vault
                .seal_token(
                    serde_json::json!({"id": protected.file.id, "key": base64::engine::general_purpose::STANDARD.encode([0u8; 31]), "expires": now_unix + 100})
                        .to_string()
                        .as_bytes(),
                )
                .expect("token"),
            vault
                .seal_token(
                    serde_json::json!({"id": protected.file.id, "key": "***", "expires": now_unix + 100})
                        .to_string()
                        .as_bytes(),
                )
                .expect("token"),
        ];
    for token in malformed {
        assert_eq!(
            env.service
                .download(&NoCancel, &protected.file.id, &token)
                .expect_err("malformed grant")
                .domain(),
            Some(DomainError::Unauthorized)
        );
    }
    assert_eq!(env.staging_entries(), 0);

    let manual = vault
        .seal_token(
            serde_json::json!({"id": protected.file.id, "key": key_b64, "expires": now_unix + 60})
                .to_string()
                .as_bytes(),
        )
        .expect("token");
    let mut download = env
        .service
        .download(&NoCancel, &protected.file.id, &manual)
        .expect("manual grant");
    download.close();

    *slot.lock().expect("clock") = fixed_now + time::Duration::seconds(60);
    assert_eq!(
        env.service
            .download(&NoCancel, &protected.file.id, &manual)
            .expect_err("grant expired")
            .domain(),
        Some(DomainError::Unauthorized)
    );
}

#[test]
fn legacy_download_size_mismatch_cancellation_and_metadata_recheck() {
    let env = make_env(standard_config(), Some(vault()), None);
    let mismatch = legacy_upload_sized(&env, "x", "", b"secret", Some(10)).expect("upload");
    assert!(env
        .service
        .download(&NoCancel, &mismatch.file.id, "")
        .is_err());
    assert_eq!(env.staging_entries(), 0);
    assert_eq!(
        env.service
            .download(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );

    let other_root = TempRoot::private();
    let other_disk = Arc::new(Disk::new(other_root.path(), 1 << 20, 100).expect("disk"));
    let seed_vault = vault();
    let legacy = seed_legacy(&other_disk, &seed_vault, "x", "", b"legacy");

    let flag = Arc::new(AtomicBool::new(false));
    let repo: Arc<dyn Repository> = Arc::new(CancelOnOpen {
        inner: Arc::clone(&other_disk),
        flag: Arc::clone(&flag),
    });
    let service = Service::new(
        repo,
        Some(seed_vault),
        temp_factory(&other_disk),
        random_id(),
        Config {
            concurrency: 1,
            ..standard_config()
        },
    )
    .expect("service");
    let cancel = {
        let flag = Arc::clone(&flag);
        move || flag.load(Ordering::SeqCst)
    };
    assert!(service.download(&cancel, &legacy.file.id, "").is_err());
    assert_eq!(
        fs::read_dir(other_root.path().join("staging"))
            .expect("staging")
            .count(),
        0
    );
    assert_eq!(
        service
            .download(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );

    let recheck_root = TempRoot::private();
    let recheck_disk = Arc::new(Disk::new(recheck_root.path(), 1 << 20, 100).expect("disk"));
    let seed_vault = vault();
    let legacy = seed_legacy(&recheck_disk, &seed_vault, "x", "", b"legacy");
    let repo: Arc<dyn Repository> = Arc::new(DeleteOnOpen {
        inner: Arc::clone(&recheck_disk),
    });
    let service = Service::new(
        repo,
        Some(seed_vault),
        temp_factory(&recheck_disk),
        random_id(),
        standard_config(),
    )
    .expect("service");
    assert_eq!(
        service
            .download(&NoCancel, &legacy.file.id, "")
            .expect_err("metadata recheck")
            .domain(),
        Some(DomainError::NotFound)
    );
    assert_eq!(
        fs::read_dir(recheck_root.path().join("staging"))
            .expect("staging")
            .count(),
        0
    );
}

#[test]
fn upload_uses_repository_fallback_and_cleans_temp_on_failure() {
    let root = TempRoot::private();
    let disk = Arc::new(Disk::new(root.path(), 1 << 20, 100).expect("disk"));
    let repo: Arc<dyn Repository> = Arc::new(FallbackRepo {
        inner: Arc::clone(&disk),
    });
    let service = Service::new(
        repo,
        None,
        temp_factory(&disk),
        random_id(),
        standard_config(),
    )
    .expect("service");
    let created = upload_bytes(&service, &e2ee_payload(7)).expect("fallback upload");
    assert_eq!(
        fs::read_dir(root.path().join("staging"))
            .expect("staging")
            .count(),
        0
    );
    assert!(disk.get(&created.file.id).is_ok());

    let quota_root = TempRoot::private();
    let quota_disk = Arc::new(Disk::new(quota_root.path(), 1, 100).expect("disk"));
    let repo: Arc<dyn Repository> = quota_disk.clone();
    let service = Service::new(
        repo,
        None,
        temp_factory(&quota_disk),
        random_id(),
        standard_config(),
    )
    .expect("service");
    let error = upload_bytes(&service, &e2ee_payload(7)).expect_err("publish quota");
    assert_eq!(error.domain(), Some(DomainError::Quota));
    assert_eq!(
        fs::read_dir(quota_root.path().join("staging"))
            .expect("staging")
            .count(),
        0
    );
    assert_eq!(
        service
            .metadata(&format!("{:032}", 1))
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );

    let fallback_quota_root = TempRoot::private();
    let fallback_disk = Arc::new(Disk::new(fallback_quota_root.path(), 1, 100).expect("disk"));
    let repo: Arc<dyn Repository> = Arc::new(FallbackRepo {
        inner: Arc::clone(&fallback_disk),
    });
    let service = Service::new(
        repo,
        None,
        temp_factory(&fallback_disk),
        random_id(),
        standard_config(),
    )
    .expect("service");
    assert_eq!(
        upload_bytes(&service, &e2ee_payload(7))
            .expect_err("fallback quota")
            .domain(),
        Some(DomainError::Quota)
    );
    assert_eq!(
        fs::read_dir(fallback_quota_root.path().join("staging"))
            .expect("staging")
            .count(),
        0
    );
}

#[test]
fn delete_authorization_cleanup_and_recovery_removal() {
    let fixed_now = fixed(1_700_000_000);
    let (env, slot) = make_fixed_env(standard_config(), None, fixed_now);
    let payload = e2ee_payload(9);
    let capsule = valid_capsule();
    let created = upload_with(
        &env.service,
        &mut Cursor::new(&payload),
        Duration::ZERO,
        valid_recovery_id(),
        &capsule,
    )
    .expect("upload");
    assert_eq!(
        env.service.delete("missing", "token").unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    assert_eq!(
        env.service
            .delete(&created.file.id, "")
            .unwrap_err()
            .domain(),
        Some(DomainError::Unauthorized)
    );
    assert_eq!(
        env.service
            .delete(&created.file.id, "wrong")
            .unwrap_err()
            .domain(),
        Some(DomainError::Unauthorized)
    );
    env.service
        .delete(&created.file.id, &created.delete_token)
        .expect("delete");
    assert_eq!(
        env.service.metadata(&created.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
    assert_eq!(
        env.service.recovery(&created.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );

    let bad_hash = FileRecord {
        id: format!("{:032}", 9),
        size: 1,
        created_at: fixed_now,
        expires_at: fixed_now + time::Duration::hours(1),
        client_encrypted: true,
        delete_hash: vec![1, 2],
        ..FileRecord::default()
    };
    env.disk
        .put(bad_hash.clone(), &mut Cursor::new(b"x"))
        .expect("put bad hash");
    assert_eq!(
        env.service
            .delete(&bad_hash.id, "anything")
            .unwrap_err()
            .domain(),
        Some(DomainError::Unauthorized)
    );
    let expired = upload_bytes(&env.service, &payload).expect("expired candidate");
    *slot.lock().expect("clock") = fixed_now + time::Duration::hours(2);
    assert_eq!(
        env.service
            .delete(&expired.file.id, &expired.delete_token)
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );
    env.service.cleanup().expect("cleanup");
    assert_eq!(
        env.service.metadata(&expired.file.id).unwrap_err().domain(),
        Some(DomainError::NotFound)
    );
}

#[test]
fn upload_holds_gate_until_completion_or_error() {
    struct PausedAfterMagic {
        started: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
        sent: bool,
    }
    impl Read for PausedAfterMagic {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if !self.sent {
                self.sent = true;
                let magic = CIPHERTEXT_MAGIC.as_bytes();
                let n = std::cmp::min(buf.len(), magic.len());
                buf[..n].copy_from_slice(&magic[..n]);
                let _ = self.started.send(());
                let _ = self.resume.recv();
                return Ok(n);
            }
            Ok(0)
        }
    }
    let cfg = Config {
        concurrency: 1,
        ..standard_config()
    };
    let env = make_env(cfg, None, None);
    let (started_tx, started_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let service = Arc::clone(&env.service);
    let handle = thread::spawn(move || {
        let mut reader = PausedAfterMagic {
            started: started_tx,
            resume: resume_rx,
            sent: false,
        };
        service.upload(
            &NoCancel,
            Upload {
                body: Some(&mut reader),
                ..Upload::default()
            },
        )
    });
    started_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("started");
    assert_eq!(
        env.service
            .download(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::Busy)
    );
    assert_eq!(
        env.service
            .unlock(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::Busy)
    );
    resume_tx.send(()).expect("resume");
    let error = handle.join().expect("join").expect_err("short body");
    assert_eq!(error.domain(), Some(DomainError::Invalid));
    assert_eq!(
        env.service
            .download(&NoCancel, "missing", "")
            .unwrap_err()
            .domain(),
        Some(DomainError::NotFound)
    );
}
