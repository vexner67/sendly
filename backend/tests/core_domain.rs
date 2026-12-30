use sendly_backend::domain::*;
use sendly_backend::Error;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use time::UtcOffset;

fn fixed(nanos: i128) -> Timestamp {
    Timestamp::from_unix_timestamp_nanos(nanos).expect("valid timestamp")
}

#[test]
fn ciphertext_container_magic_matches_sendly_contract() {
    assert_eq!(CIPHERTEXT_MAGIC, "SDENC001");
    assert_eq!(CIPHERTEXT_MAGIC.len(), 8);
}

#[test]
fn domain_error_maps_and_displays() {
    let cases = [
        (
            DomainError::Conflict,
            409,
            "code_conflict",
            "duplicate file ID",
        ),
        (DomainError::NotFound, 404, "not_found", "file not found"),
        (DomainError::Invalid, 400, "invalid_input", "invalid input"),
        (
            DomainError::Unauthorized,
            401,
            "access_denied",
            "access denied",
        ),
        (
            DomainError::Quota,
            507,
            "storage_full",
            "storage quota exceeded",
        ),
        (
            DomainError::TooLarge,
            413,
            "file_too_large",
            "file too large",
        ),
        (DomainError::Busy, 503, "busy", "service busy"),
    ];
    for (error, status, code, text) in cases {
        assert_eq!(error.http_status(), status);
        assert_eq!(error.code(), code);
        assert_eq!(error.to_string(), text);
        assert_eq!(
            error.retry_after_seconds(),
            if error == DomainError::Busy {
                Some(5)
            } else {
                None
            }
        );
    }
}

#[test]
fn error_domain_classification_display_and_source() {
    let conflict = Error::from(DomainError::Conflict);
    assert_eq!(conflict.domain(), Some(DomainError::Conflict));
    assert_eq!(conflict.to_string(), "duplicate file ID");
    assert!(std::error::Error::source(&conflict).is_none());

    let auth = Error::Authentication;
    assert_eq!(auth.domain(), None);
    assert_eq!(auth.to_string(), "authentication failed");
    assert!(std::error::Error::source(&auth).is_none());

    let cancelled = Error::Cancelled;
    assert_eq!(cancelled.domain(), None);
    assert_eq!(cancelled.to_string(), "operation cancelled");

    let internal = Error::Internal("inner detail".to_string());
    assert_eq!(internal.domain(), None);
    assert_eq!(internal.to_string(), "inner detail");

    let io_error = Error::from(std::io::Error::other("disk"));
    assert_eq!(io_error.domain(), None);
    assert_eq!(io_error.to_string(), "disk");
    assert!(std::error::Error::source(&io_error).is_some());
}

#[test]
fn file_record_json_matches_go_shape() {
    let record = FileRecord {
        id: "abcdefghijklmnopqrstuvwxyz123456".to_string(),
        name: String::new(),
        size: 40,
        created_at: fixed(120_000_000),
        expires_at: fixed(0),
        recovery_capsule: String::new(),
        client_encrypted: false,
        envelope: Envelope::default(),
        delete_hash: vec![1, 2, 3],
    };
    let value = serde_json::to_value(&record).expect("serialize");
    assert_eq!(
        value,
        serde_json::json!({
            "id": "abcdefghijklmnopqrstuvwxyz123456",
            "name": "",
            "size": 40,
            "created_at": "1970-01-01T00:00:00.12Z",
            "expires_at": "1970-01-01T00:00:00Z",
            "envelope": {"version": 0, "wrapped": null},
            "delete_hash": "AQID"
        })
    );
    let ordered = serde_json::to_string(&record).expect("serialize");
    assert_eq!(
            ordered,
            "{\"id\":\"abcdefghijklmnopqrstuvwxyz123456\",\"name\":\"\",\"size\":40,\"created_at\":\"1970-01-01T00:00:00.12Z\",\"expires_at\":\"1970-01-01T00:00:00Z\",\"envelope\":{\"version\":0,\"wrapped\":null},\"delete_hash\":\"AQID\"}"
        );
}

#[test]
fn file_record_reads_go_metadata_with_nulls_and_offsets() {
    let json = r#"{
            "id":"abcdefghijklmnopqrstuvwxyz123456",
            "name":"legacy.txt",
            "size":5,
            "created_at":"2025-01-02T03:04:05.123456789Z",
            "expires_at":"2025-01-02T05:04:05.1+02:00",
            "recovery_capsule":"capsule",
            "client_encrypted":true,
            "envelope":{"version":1,"salt":null,"wrapped":null},
            "delete_hash":null
        }"#;
    let record: FileRecord = serde_json::from_str(json).expect("deserialize");
    assert_eq!(record.name, "legacy.txt");
    assert_eq!(record.created_at, fixed(1_735_787_045_123_456_789));
    assert_eq!(record.expires_at, fixed(1_735_787_045_100_000_000));
    assert_eq!(record.expires_at.offset(), UtcOffset::UTC);
    assert!(record.recovery_capsule == "capsule");
    assert!(record.client_encrypted);
    assert!(record.envelope.salt.is_empty());
    assert!(record.envelope.wrapped.is_empty());
    assert!(record.delete_hash.is_empty());
    assert!(!record.protected());

    let minimal = r#"{
            "id":"abcdefghijklmnopqrstuvwxyz123456",
            "size":1,
            "created_at":"2025-01-02T03:04:05Z",
            "expires_at":"2025-01-02T04:04:05Z",
            "envelope":{"version":0,"wrapped":null}
        }"#;
    let record: FileRecord = serde_json::from_str(minimal).expect("deserialize");
    assert!(record.name.is_empty());
    assert!(!record.client_encrypted);
    assert!(!record.protected());
    assert!(record.envelope.salt.is_empty());
    assert!(record.delete_hash.is_empty());
}

#[test]
fn file_record_serializes_legacy_and_client_fields() {
    let record = FileRecord {
        id: "abcdefghijklmnopqrstuvwxyz123456".to_string(),
        name: "legacy.txt".to_string(),
        size: 5,
        created_at: fixed(0),
        expires_at: fixed(0),
        recovery_capsule: "cap".to_string(),
        client_encrypted: true,
        envelope: Envelope {
            version: 1,
            salt: vec![1],
            wrapped: vec![2, 3],
        },
        delete_hash: vec![4; 32],
    };
    assert!(record.protected());
    let value = serde_json::to_value(&record).expect("serialize");
    assert_eq!(value["envelope"]["salt"], "AQ==");
    assert_eq!(value["envelope"]["wrapped"], "AgM=");
    assert_eq!(value["recovery_capsule"], "cap");
    assert_eq!(value["client_encrypted"], true);
    assert_eq!(
        value["delete_hash"],
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, [4u8; 32])
    );
    let bad = serde_json::from_str::<FileRecord>(r#"{"created_at":"not-a-time"}"#);
    assert!(bad.is_err());
}

#[test]
fn file_info_exposes_public_fields_only() {
    let legacy = FileRecord {
        id: "abcdefghijklmnopqrstuvwxyz123456".to_string(),
        name: "legacy.txt".to_string(),
        size: 5,
        created_at: fixed(0),
        expires_at: fixed(0),
        recovery_capsule: "secret".to_string(),
        client_encrypted: false,
        envelope: Envelope {
            version: 1,
            salt: vec![1],
            wrapped: vec![2],
        },
        delete_hash: vec![3],
    };
    let info = FileInfo::from(&legacy);
    assert!(info.password_protected);
    assert_eq!(info.encryption, SERVER_ENCRYPTION);
    let value = serde_json::to_value(&info).expect("serialize");
    assert_eq!(value["password_protected"], true);
    assert_eq!(value["encryption"], SERVER_ENCRYPTION);
    assert!(value.get("envelope").is_none());
    assert!(value.get("recovery_capsule").is_none());
    assert!(value.get("delete_hash").is_none());

    let mut client = legacy.clone();
    client.client_encrypted = true;
    client.envelope = Envelope::default();
    let info = FileInfo::from(&client);
    assert!(!info.password_protected);
    assert_eq!(info.encryption, CLIENT_ENCRYPTION);
}

#[test]
fn file_record_reads_base64_strings_and_rejects_invalid() {
    let json = r#"{
        "id":"abcdefghijklmnopqrstuvwxyz123456",
        "size":1,
        "created_at":"1970-01-01T00:00:00Z",
        "expires_at":"1970-01-01T00:00:00Z",
        "envelope":{"version":1,"salt":"AQI=","wrapped":"AwQ="},
        "delete_hash":"BQY="
    }"#;
    let record: FileRecord = serde_json::from_str(json).expect("base64 strings");
    assert_eq!(record.envelope.salt, vec![1, 2]);
    assert_eq!(record.envelope.wrapped, vec![3, 4]);
    assert_eq!(record.delete_hash, vec![5, 6]);
    assert!(record.protected());
    let invalid = serde_json::from_str::<FileRecord>(
        r#"{"created_at":"1970-01-01T00:00:00Z","expires_at":"1970-01-01T00:00:00Z","delete_hash":"***"}"#,
    );
    assert!(invalid.is_err());
}

#[test]
fn cancel_port_checks_flags() {
    assert!(NoCancel.check().is_ok());
    let never = || false;
    assert!(never.check().is_ok());
    let always = || true;
    assert!(matches!(always.check(), Err(Error::Cancelled)));
}

#[test]
fn temp_file_wraps_and_discards_path() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir();
    let make = |suffix: &str| {
        let path = dir.join(format!(
            "sendly-domain-{}-{unique}-{suffix}",
            std::process::id()
        ));
        let file = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)
            .expect("create temp");
        (file, path)
    };

    let (file, path) = make("a");
    let mut temp = TempFile::new(file, path.clone());
    assert_eq!(temp.path(), path.as_path());
    temp.file_mut().write_all(b"abc").expect("write");
    assert_eq!(temp.file().metadata().expect("stat").len(), 3);
    let closed_path = temp.close();
    assert_eq!(closed_path, path);
    assert!(path.exists());
    std::fs::remove_file(&path).expect("cleanup");

    let (file, path) = make("b");
    let temp = TempFile::new(file, path.clone());
    let (handle, split_path) = temp.into_parts();
    assert_eq!(split_path, path);
    assert!(handle.metadata().is_ok());
    drop(handle);
    std::fs::remove_file(&path).expect("cleanup");

    let (file, path) = make("c");
    let temp = TempFile::new(file, path.clone());
    temp.discard();
    assert!(!path.exists());
}
