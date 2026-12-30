use sendly_web::crypto::ENCRYPTION;
use sendly_web::model::{
    config_available, error_message, map_error, parse_rfc3339_millis, ApiError, Config, ErrorBody,
    FileMetadata, RecoveryResponse, UnlockResponse, UploadResponse,
};

fn sample_config() -> Config {
    serde_json::from_str(
        r#"{"max_file_size":104857600,"max_ciphertext_size":104874984,"default_ttl_seconds":86400,"max_ttl_seconds":1209600,"max_password_characters":32,"encryption":"e2ee_aes_256_gcm_v1"}"#,
    )
    .unwrap()
}

fn sample_metadata() -> FileMetadata {
    serde_json::from_str(
        r#"{"id":"abcdefghijklmnopqrstuvwxyzABCDEF","name":"file.txt","size":123,"created_at":"2026-12-29T10:00:00Z","expires_at":"2026-12-30T10:00:00.123456+03:00","password_protected":true,"encryption":"server_side_aes_256_gcm"}"#,
    )
    .unwrap()
}

#[test]
fn config_dto_and_availability() {
    let config = sample_config();
    assert_eq!(config.max_file_size, 104_857_600);
    assert_eq!(config.max_ciphertext_size, 104_874_984);
    assert_eq!(config.default_ttl_seconds, 86_400);
    assert_eq!(config.max_ttl_seconds, 1_209_600);
    assert_eq!(config.max_password_characters, 32);
    assert_eq!(config.encryption, ENCRYPTION);
    assert!(config_available(&config));

    let mut unavailable = config.clone();
    unavailable.encryption = "server_side_aes_256_gcm".to_string();
    assert!(!config_available(&unavailable));

    let encoded = serde_json::to_string(&config).unwrap();
    let decoded: Config = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, config);
    assert!(serde_json::from_str::<Config>("{}").is_err());
    assert!(serde_json::from_str::<Config>(
        r#"{"max_file_size":1,"max_ciphertext_size":1,"default_ttl_seconds":1,"max_ttl_seconds":1,"max_password_characters":1}"#
    )
    .is_err());
}

#[test]
fn file_metadata_and_response_dtos() {
    let metadata = sample_metadata();
    assert_eq!(metadata.id, "abcdefghijklmnopqrstuvwxyzABCDEF");
    assert_eq!(metadata.name, "file.txt");
    assert_eq!(metadata.size, 123);
    assert_eq!(metadata.created_at, "2026-12-29T10:00:00Z");
    assert_eq!(metadata.expires_at, "2026-12-30T10:00:00.123456+03:00");
    assert!(metadata.password_protected);
    assert_eq!(metadata.encryption, "server_side_aes_256_gcm");
    assert_eq!(
        serde_json::from_str::<FileMetadata>(&serde_json::to_string(&metadata).unwrap()).unwrap(),
        metadata
    );
    assert!(serde_json::from_str::<FileMetadata>(r#"{"id":"x"}"#).is_err());

    let upload: UploadResponse = serde_json::from_str(
        r#"{"file":{"id":"id","name":"n","size":1,"created_at":"a","expires_at":"b","password_protected":false,"encryption":"e2ee_aes_256_gcm_v1"},"share_url":"https://x/f/id","delete_token":"token"}"#,
    )
    .unwrap();
    assert_eq!(upload.file.id, "id");
    assert_eq!(upload.share_url, "https://x/f/id");
    assert_eq!(upload.delete_token, "token");
    assert_eq!(
        serde_json::from_str::<UploadResponse>(&serde_json::to_string(&upload).unwrap()).unwrap(),
        upload
    );

    let recovery: RecoveryResponse = serde_json::from_str(r#"{"capsule":"1.abc"}"#).unwrap();
    assert_eq!(recovery.capsule, "1.abc");
    assert_eq!(
        serde_json::from_str::<RecoveryResponse>(&serde_json::to_string(&recovery).unwrap())
            .unwrap(),
        recovery
    );

    let unlock: UnlockResponse =
        serde_json::from_str(r#"{"token":"tok","expires_at":"2026-12-29T12:00:00Z"}"#).unwrap();
    assert_eq!(unlock.token, "tok");
    assert_eq!(unlock.expires_at, "2026-12-29T12:00:00Z");
    assert_eq!(
        serde_json::from_str::<UnlockResponse>(&serde_json::to_string(&unlock).unwrap()).unwrap(),
        unlock
    );

    let error: ErrorBody = serde_json::from_str(r#"{"error":"not_found"}"#).unwrap();
    assert_eq!(error.error, "not_found");
    assert_eq!(
        serde_json::from_str::<ErrorBody>(&serde_json::to_string(&error).unwrap()).unwrap(),
        error
    );
}

#[test]
fn rfc3339_parsing_handles_fractions_offsets_and_leap_years() {
    let cases = [
        ("1970-01-01T00:00:00Z", 0),
        ("2026-12-29T12:34:56Z", 1_798_547_696_000),
        ("2024-02-29T00:00:00Z", 1_709_164_800_000),
        ("2026-12-29T12:34:56.123Z", 1_798_547_696_123),
        ("2026-12-29T12:34:56.123456789Z", 1_798_547_696_123),
        ("2026-12-29T12:34:56.5Z", 1_798_547_696_500),
        ("2026-12-29T12:34:56+03:00", 1_798_536_896_000),
        ("2026-12-29T12:34:56-05:30", 1_798_567_496_000),
        ("1969-12-31T23:59:59.500Z", -500),
        ("1900-01-01T00:00:00Z", -2_208_988_800_000),
        ("2000-02-29T12:00:00Z", 951_825_600_000),
        ("0001-01-01T00:00:00Z", -62_135_596_800_000),
        ("9999-12-31T23:59:59Z", 253_402_300_799_000),
        ("2026-12-29T12:34:56.1+00:00", 1_798_547_696_100),
    ];
    for (value, expected) in cases {
        assert_eq!(parse_rfc3339_millis(value).unwrap(), expected, "{value}");
    }

    for invalid in [
        "",
        "2026-12-29",
        "2026-12-29T12:34:56",
        "2026-12-29T12:34:56.1",
        "2026-12/29T12:34:56Z",
        "2026-12-29 12:34:56Z",
        "2026-12-29t12:34:56Z",
        "2026-12-29T12:34:56z",
        "2026-13-01T00:00:00Z",
        "2026-00-01T00:00:00Z",
        "2026-12-00T00:00:00Z",
        "2026-12-32T00:00:00Z",
        "2023-02-29T00:00:00Z",
        "1900-02-29T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "2026-12-29T24:00:00Z",
        "2026-12-29T12:60:00Z",
        "2026-12-29T12:34:60Z",
        "2026-12-29T12:34:56.Z",
        "2026-12-29T12:34:56.+03:00",
        "2026-12-29T12:34:56+24:00",
        "2026-12-29T12:34:56+03:60",
        "2026-12-29T12:34:56+0300",
        "2026-12-29T12:34:56+03-00",
        "2026-12-29T12:34:56+03",
        "2026-12-29T12:34:56Zx",
        "2026-12-29T12:34:5xZ",
        "2026-12-29T12:3x:56Z",
        "2026-12-29T1x:34:56Z",
        "2026-12-2xT12:34:56Z",
        "2026-1x-29T12:34:56Z",
        "202x-12-29T12:34:56Z",
        "2026-12-29T12:34:56.12xZ",
        "2026-12-29T12:34:56+0x:00",
        "2026-12-29T12:34:56+03:0x",
        "202-12-29T12:34:56Z",
        "2026-12-29T12:34:56.1Z ",
        "2026/12/29T12:34:56Z",
        "2026-12-29T12-34:56Z",
        "2026-12-29T12:34-56Z",
    ] {
        assert!(
            parse_rfc3339_millis(invalid).is_err(),
            "expected invalid timestamp: {invalid:?}"
        );
    }
}

#[test]
fn api_error_mapping_matches_product_copy() {
    let cases = [
        ("invalid_code", "Введите код из 10 символов"),
        ("recovery_failed", "Неверный пароль или код получения"),
        (
            "code_conflict",
            "Не удалось создать код. Повторите отправку",
        ),
        (
            "access_denied",
            "Неверный пароль или поврежден ключ в ссылке",
        ),
        (
            "crypto_unavailable",
            "Браузер не поддерживает шифрование. Откройте сайт по https в современном браузере",
        ),
        (
            "invalid_link",
            "Ссылка неполная или повреждена. Скопируйте её целиком, включая часть после #",
        ),
        (
            "decryption_failed",
            "Не удалось расшифровать файл: неверный ключ или файл поврежден",
        ),
        (
            "encryption_mismatch",
            "Формат файла не соответствует зашифрованной ссылке",
        ),
        ("not_found", "Файл удален или срок ссылки истек"),
        (
            "invalid_input",
            "Проверьте имя файла, пароль и срок хранения",
        ),
        ("file_too_large", "Файл слишком большой"),
        ("storage_full", "Хранилище заполнено"),
        ("busy", "Сервис занят. Повторите позже"),
        ("rate_limited", "Слишком много запросов"),
        (
            "origin_denied",
            "Адрес сайта не соответствует настройкам сервера",
        ),
    ];
    for (code, message) in cases {
        assert_eq!(map_error(Some(code), None, None), message);
        assert_eq!(
            map_error(Some(code), Some(400), Some(5)),
            format!("{message}. Повторите через 5 с")
        );
    }
    let fallback = "Не удалось завершить операцию. Попробуйте снова";
    assert_eq!(map_error(None, None, None), fallback);
    assert_eq!(map_error(Some("internal_error"), Some(500), None), fallback);
    assert_eq!(map_error(Some("expected_json"), Some(415), None), fallback);
    assert_eq!(
        map_error(Some("rate_limited"), Some(429), Some(60)),
        "Слишком много запросов. Повторите через 60 с"
    );
    assert_eq!(
        map_error(None, Some(404), Some(0)),
        "Не удалось завершить операцию. Попробуйте снова. Повторите через 0 с"
    );
    let aborted = "Операция отменена или время ожидания истекло";
    for code in ["aborted", "cancelled", "AbortError"] {
        assert_eq!(map_error(Some(code), None, None), aborted);
        assert_eq!(map_error(Some(code), None, Some(10)), aborted);
    }

    let error = ApiError {
        status: Some(404),
        code: Some("not_found".to_string()),
        retry_after: None,
    };
    assert_eq!(error_message(&error), "Файл удален или срок ссылки истек");
    let retried = ApiError {
        status: Some(429),
        code: Some("rate_limited".to_string()),
        retry_after: Some(60),
    };
    assert_eq!(
        error_message(&retried),
        "Слишком много запросов. Повторите через 60 с"
    );
    let aborted_error = ApiError {
        status: None,
        code: Some("aborted".to_string()),
        retry_after: Some(9),
    };
    assert_eq!(error_message(&aborted_error), aborted);
}
