mod common;

use common::fixtures;
use sendly_web::crypto::{MAX_FILES, MAX_TOTAL_SIZE};
use sendly_web::validation::{
    format_expiry_parts, format_size, parse_app_url, parse_receive_link, ttl_label, ttl_options,
    valid_file_name, validate_password, validate_selection, Route, ValidationError, TTL_SECONDS,
};

const ID: &str = "abcdefghijklmnopqrstuvwxyzABCDEF";

fn pair(name: &str, size: u64) -> (String, u64) {
    (name.to_string(), size)
}

#[test]
fn validation_error_codes_and_messages() {
    let cases = [
        (
            ValidationError::TooManyFiles,
            "too_many_files",
            "Можно выбрать до 10 файлов",
        ),
        (
            ValidationError::InvalidFileName,
            "invalid_input",
            "Измените имя файла: без служебных символов, до 240 байт",
        ),
        (
            ValidationError::SelectionTooLarge,
            "file_too_large",
            "Общий размер файлов превышает допустимый лимит",
        ),
        (
            ValidationError::PasswordTooLong { max_chars: 32 },
            "invalid_input",
            "Пароль должен содержать до 32 символов",
        ),
        (
            ValidationError::PasswordTooLong { max_chars: 5 },
            "invalid_input",
            "Пароль должен содержать до 5 символов",
        ),
        (
            ValidationError::InvalidReceiveLink,
            "invalid_link",
            "Вставьте полную ссылку на файл с этого сайта",
        ),
    ];
    for (error, code, message) in cases {
        assert_eq!(error.code(), code);
        assert_eq!(error.message(), message);
        assert_eq!(error.to_string(), message);
        let _: &dyn std::error::Error = &error;
    }
}

#[test]
fn selection_validation() {
    assert!(validate_selection(&[], 100).is_ok());
    assert!(validate_selection(&[pair("a", 0)], 0).is_ok());
    assert!(validate_selection(&[pair("a", 100)], 100).is_ok());
    let ten = vec![pair("x", 0); MAX_FILES];
    assert!(validate_selection(&ten, 0).is_ok());
    assert_eq!(
        validate_selection(&vec![pair("x", 0); MAX_FILES + 1], 100).unwrap_err(),
        ValidationError::TooManyFiles
    );
    assert_eq!(
        validate_selection(&[pair("../bad", 0)], 100).unwrap_err(),
        ValidationError::InvalidFileName
    );
    assert_eq!(
        validate_selection(&[pair("ok", 0), pair("", 0)], 100).unwrap_err(),
        ValidationError::InvalidFileName
    );
    let long = "a".repeat(241);
    assert_eq!(
        validate_selection(&[pair(&long, 0)], 100).unwrap_err(),
        ValidationError::InvalidFileName
    );
    let max_name = "a".repeat(240);
    assert!(validate_selection(&[pair(&max_name, 0)], 0).is_ok());
    assert_eq!(
        validate_selection(&[pair("a", 101)], 100).unwrap_err(),
        ValidationError::SelectionTooLarge
    );
    assert_eq!(
        validate_selection(&[pair("a", MAX_TOTAL_SIZE as u64 + 1)], u64::MAX).unwrap_err(),
        ValidationError::SelectionTooLarge
    );
    assert_eq!(
        validate_selection(&[pair("a", u64::MAX), pair("b", 1)], u64::MAX).unwrap_err(),
        ValidationError::SelectionTooLarge
    );
    assert_eq!(
        validate_selection(&[pair("../bad", u64::MAX), pair("../bad", 1)], u64::MAX).unwrap_err(),
        ValidationError::InvalidFileName
    );
    assert!(valid_file_name("normal.txt"));
}

#[test]
fn password_validation() {
    assert!(validate_password("", 32).is_ok());
    assert!(validate_password("a", 32).is_ok());
    assert!(validate_password(&"я".repeat(32), 32).is_ok());
    assert!(validate_password(&"😀".repeat(32), 32).is_ok());
    let error = validate_password(&"a".repeat(33), 32).unwrap_err();
    assert_eq!(error, ValidationError::PasswordTooLong { max_chars: 32 });
    assert_eq!(error.message(), "Пароль должен содержать до 32 символов");
    assert_eq!(
        validate_password("ab", 1).unwrap_err().message(),
        "Пароль должен содержать до 1 символов"
    );
    assert!(validate_password("", 0).is_ok());
}

#[test]
fn ttl_options_and_labels() {
    assert_eq!(TTL_SECONDS, [3600, 43200, 86400, 259200, 604800, 1209600]);
    let expected = [
        (3600, "1 час"),
        (43200, "12 часов"),
        (86400, "1 день"),
        (259200, "3 дня"),
        (604800, "7 дней"),
        (1209600, "14 дней"),
    ];
    for (seconds, label) in expected {
        assert_eq!(ttl_label(seconds), Some(label));
    }
    assert_eq!(ttl_label(0), None);
    assert_eq!(ttl_label(7200), None);

    let (options, default) = ttl_options(259200, 259200);
    assert_eq!(default, 3);
    assert_eq!(
        options,
        expected[..4]
            .iter()
            .map(|(sec, label)| (*sec, label.to_string()))
            .collect::<Vec<_>>()
    );

    let (options, default) = ttl_options(1_209_600, 604800);
    assert_eq!(options.len(), 6);
    assert_eq!(default, 4);

    let (options, default) = ttl_options(1_209_600, 12345);
    assert_eq!(options.len(), 6);
    assert_eq!(default, 2);

    let (options, default) = ttl_options(3600, 86400);
    assert_eq!(options, vec![(3600, "1 час".to_string())]);
    assert_eq!(default, 0);

    let (options, default) = ttl_options(0, 86400);
    assert!(options.is_empty());
    assert_eq!(default, 0);
}

#[test]
fn size_formatting_is_deterministic_ru_locale() {
    assert_eq!(format_size(0), "0 Б");
    assert_eq!(format_size(1), "1 Б");
    assert_eq!(format_size(1023), "1023 Б");
    assert_eq!(format_size(1024), "1 КБ");
    assert_eq!(format_size(1280), "1,25 КБ");
    assert_eq!(format_size(1536), "1,5 КБ");
    assert_eq!(format_size(1126), "1,1 КБ");
    assert_eq!(format_size(1127), "1,1 КБ");
    assert_eq!(format_size(1048575), "1024 КБ");
    assert_eq!(format_size(1048576), "1 МБ");
    assert_eq!(format_size(1572864), "1,5 МБ");
    assert_eq!(format_size(1048576 + 10486), "1,01 МБ");
    assert_eq!(format_size(MAX_TOTAL_SIZE as u64), "100 МБ");
    assert!(format_size(u64::MAX).ends_with(" МБ"));
}

#[test]
fn expiry_formatting_uses_russian_genitive_months() {
    let months = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    for (index, month) in months.iter().enumerate() {
        let formatted = format_expiry_parts(2026, index as u32 + 1, 9, 7, 5);
        assert_eq!(formatted, format!("9 {month} 2026, 07:05"));
    }
    assert_eq!(
        format_expiry_parts(2026, 12, 31, 23, 59),
        "31 декабря 2026, 23:59"
    );
    assert_eq!(format_expiry_parts(5, 1, 1, 0, 0), "1 января 0005, 00:00");
    assert_eq!(format_expiry_parts(2026, 0, 1, 0, 0), "");
    assert_eq!(format_expiry_parts(2026, 13, 1, 0, 0), "");
}

#[test]
fn app_url_routing() {
    assert_eq!(parse_app_url("/"), Route::Upload);
    assert_eq!(parse_app_url("/#send-code"), Route::UploadCode);
    assert_eq!(parse_app_url("/#receive"), Route::Receive);
    assert_eq!(parse_app_url("/#receive-code"), Route::ReceiveCode);
    assert_eq!(parse_app_url("/#receive?x=1"), Route::Upload);
    assert_eq!(parse_app_url("/#send-code?x=1"), Route::Upload);
    assert_eq!(parse_app_url("/#receive-code?x=1"), Route::Upload);
    assert_eq!(parse_app_url("/#other"), Route::Upload);
    assert_eq!(parse_app_url("/#"), Route::Upload);
    assert_eq!(
        parse_app_url(&format!("/f/{ID}")),
        Route::File {
            id: ID.to_string(),
            fragment: String::new(),
        }
    );
    assert_eq!(
        parse_app_url(&format!("/f/{ID}#v=1&k=abc")),
        Route::File {
            id: ID.to_string(),
            fragment: "#v=1&k=abc".to_string(),
        }
    );
    assert_eq!(
        parse_app_url(&format!("/f/{ID}#")),
        Route::File {
            id: ID.to_string(),
            fragment: "#".to_string(),
        }
    );
    assert_eq!(
        parse_app_url(&format!("https://sendly.example/f/{ID}#v=1&k=abc")),
        Route::File {
            id: ID.to_string(),
            fragment: "#v=1&k=abc".to_string(),
        }
    );
    assert_eq!(parse_app_url("https://sendly.example/"), Route::Upload);
    assert_eq!(
        parse_app_url("https://sendly.example/#send-code"),
        Route::UploadCode
    );
    assert_eq!(
        parse_app_url("https://sendly.example/#receive"),
        Route::Receive
    );
    assert_eq!(
        parse_app_url("https://sendly.example/#receive-code"),
        Route::ReceiveCode
    );
    assert_eq!(parse_app_url("https://sendly.example"), Route::Upload);
    assert_eq!(
        parse_app_url("/f/abcdefghijklmnopqrstuvwxyzABCD-_"),
        Route::File {
            id: "abcdefghijklmnopqrstuvwxyzABCD-_".to_string(),
            fragment: String::new(),
        }
    );
    assert_eq!(
        parse_app_url("http://localhost:8080/#receive"),
        Route::Receive
    );
    assert_eq!(
        parse_app_url("http://localhost:8080/#send-code"),
        Route::UploadCode
    );
    assert_eq!(
        parse_app_url("http://localhost:8080/#receive-code"),
        Route::ReceiveCode
    );
    for invalid in [
        "",
        "f/abcdefghijklmnopqrstuvwxyzABCDEF",
        "//example.test/f/abcdefghijklmnopqrstuvwxyzABCDEF",
        "/f/short",
        "/f/abcdefghijklmnopqrstuvwxyzABCDEFG",
        "/f/abcdefghijklmnopqrstuvwxyzABCDE*",
        "/f/abcdefghijklmnopqrstuvwxyzABCDEF/",
        "/f/abcdefghijklmnopqrstuvwxyzABCDEF?x=1",
        "/?x=1",
        "/other",
        "ftp://example.test/f/abcdefghijklmnopqrstuvwxyzABCDEF",
        "https://user:pass@example.test/f/abcdefghijklmnopqrstuvwxyzABCDEF",
        "https://example.test//f/abcdefghijklmnopqrstuvwxyzABCDEF",
        "https://example.test/f/abcdefghijklmnopqrstuvwxyzABCDEF?q=1",
        "https:///f/abcdefghijklmnopqrstuvwxyzABCDEF",
    ] {
        assert_eq!(parse_app_url(invalid), Route::NotFound, "url {invalid:?}");
    }
}

#[test]
fn receive_link_parsing() {
    let data = fixtures();
    let fragment = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    let path = format!("/f/{ID}{fragment}");
    let origin = "https://sendly.example";

    assert_eq!(parse_receive_link(&path, origin).unwrap(), path);
    assert_eq!(
        parse_receive_link(&format!("https://sendly.example/f/{ID}{fragment}"), origin).unwrap(),
        path
    );
    assert_eq!(
        parse_receive_link(
            &format!("  HTTPS://SENDLY.EXAMPLE/f/{ID}{fragment}  "),
            "https://sendly.example/"
        )
        .unwrap(),
        path
    );
    let no_fragment = format!("/f/{ID}");
    assert_eq!(
        parse_receive_link(&no_fragment, origin).unwrap(),
        no_fragment
    );
    assert_eq!(
        parse_receive_link(&format!("https://sendly.example/f/{ID}"), origin).unwrap(),
        no_fragment
    );

    let protected = data["protectedSingle"]["fragment"].as_str().unwrap();
    let protected_path = format!("/f/{ID}{protected}");
    assert_eq!(
        parse_receive_link(&format!("https://sendly.example{protected_path}"), origin).unwrap(),
        protected_path
    );

    for invalid in [
        "",
        "   ",
        "not a link",
        "f/abcdefghijklmnopqrstuvwxyzABCDEF",
        &format!("https://evil.example/f/{ID}"),
        &format!("http://sendly.example/f/{ID}"),
        &format!("https://user@sendly.example/f/{ID}"),
        &format!("https://user:pass@sendly.example/f/{ID}"),
        &format!("https://sendly.example/f/{ID}?x=1"),
        &format!("https://sendly.example/f/{ID}#v=1&k=bad"),
        &format!("https://sendly.example/f/{ID}#bad"),
        &format!("https://sendly.example/x/{ID}"),
        &format!("https://sendly.example/f/short"),
        &format!("//sendly.example/f/{ID}"),
        &format!("https:///f/{ID}"),
        &format!("ftp://sendly.example/f/{ID}"),
        &format!("/f/{ID} extra"),
        "/",
        &format!("https://sendly.example"),
        &format!("https://sendly.example/"),
        &format!("https://sendly.example/f/{ID}#{fragment}"),
    ] {
        assert_eq!(
            parse_receive_link(invalid, origin).unwrap_err(),
            ValidationError::InvalidReceiveLink,
            "link {invalid:?}"
        );
    }
    assert_eq!(
        parse_receive_link(&format!("https://sendly.example/f/{ID}"), "not-an-origin").unwrap_err(),
        ValidationError::InvalidReceiveLink
    );
}
