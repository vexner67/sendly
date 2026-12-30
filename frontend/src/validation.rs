use crate::crypto::{parse_link, MAX_FILES, MAX_TOTAL_SIZE};
use std::fmt;

pub use crate::crypto::valid_file_name;

pub const PASSWORD_MAX_CHARS: usize = 32;

pub const TTL_SECONDS: [u64; 6] = [3600, 43200, 86400, 259200, 604800, 1209600];

const TTL_LABELS: [&str; 6] = ["1 час", "12 часов", "1 день", "3 дня", "7 дней", "14 дней"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    TooManyFiles,
    InvalidFileName,
    SelectionTooLarge,
    PasswordTooLong { max_chars: usize },
    InvalidReceiveLink,
}

impl ValidationError {
    pub fn code(&self) -> &'static str {
        match self {
            ValidationError::TooManyFiles => "too_many_files",
            ValidationError::InvalidFileName => "invalid_input",
            ValidationError::SelectionTooLarge => "file_too_large",
            ValidationError::PasswordTooLong { .. } => "invalid_input",
            ValidationError::InvalidReceiveLink => "invalid_link",
        }
    }

    pub fn message(&self) -> String {
        match self {
            ValidationError::TooManyFiles => "Можно выбрать до 10 файлов".to_string(),
            ValidationError::InvalidFileName => {
                "Измените имя файла: без служебных символов, до 240 байт".to_string()
            }
            ValidationError::SelectionTooLarge => {
                "Общий размер файлов превышает допустимый лимит".to_string()
            }
            ValidationError::PasswordTooLong { max_chars } => {
                format!("Пароль должен содержать до {max_chars} символов")
            }
            ValidationError::InvalidReceiveLink => {
                "Вставьте полную ссылку на файл с этого сайта".to_string()
            }
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for ValidationError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Upload,
    UploadCode,
    Receive,
    ReceiveCode,
    File { id: String, fragment: String },
    NotFound,
}

pub fn validate_selection(
    names_sizes: &[(String, u64)],
    max_size_bytes: u64,
) -> Result<(), ValidationError> {
    if names_sizes.len() > MAX_FILES {
        return Err(ValidationError::TooManyFiles);
    }
    if names_sizes.iter().any(|(name, _)| !valid_file_name(name)) {
        return Err(ValidationError::InvalidFileName);
    }
    let limit = max_size_bytes.min(MAX_TOTAL_SIZE as u64);
    let total = names_sizes
        .iter()
        .fold(0u64, |sum, (_, size)| sum.saturating_add(*size));
    if total > limit {
        return Err(ValidationError::SelectionTooLarge);
    }
    Ok(())
}

pub fn validate_password(password: &str, max_chars: usize) -> Result<(), ValidationError> {
    if password.chars().count() > max_chars {
        return Err(ValidationError::PasswordTooLong { max_chars });
    }
    Ok(())
}

pub fn ttl_label(seconds: u64) -> Option<&'static str> {
    TTL_SECONDS
        .iter()
        .position(|candidate| *candidate == seconds)
        .map(|index| TTL_LABELS[index])
}

pub fn ttl_options(max_ttl_seconds: u64, default_ttl_seconds: u64) -> (Vec<(u64, String)>, usize) {
    let options: Vec<(u64, String)> = TTL_SECONDS
        .iter()
        .zip(TTL_LABELS.iter())
        .filter(|(seconds, _)| **seconds <= max_ttl_seconds)
        .map(|(seconds, label)| (*seconds, (*label).to_string()))
        .collect();
    let default_index = options
        .iter()
        .position(|(seconds, _)| *seconds == default_ttl_seconds)
        .or_else(|| options.iter().position(|(seconds, _)| *seconds == 86_400))
        .unwrap_or(0);
    (options, default_index)
}

fn format_hundredths(hundredths: u128) -> String {
    let whole = hundredths / 100;
    let fraction = hundredths % 100;
    if fraction == 0 {
        whole.to_string()
    } else if fraction % 10 == 0 {
        format!("{whole},{}", fraction / 10)
    } else {
        format!("{whole},{fraction:02}")
    }
}

pub fn format_size(bytes: u64) -> String {
    let (unit, value) = if bytes < 1024 {
        (0, bytes.to_string())
    } else if bytes < 1_048_576 {
        let scaled = (u128::from(bytes) * 25 + 128) / 256;
        (1, format_hundredths(scaled))
    } else {
        let scaled = (u128::from(bytes) * 25 + 131_072) / 262_144;
        (2, format_hundredths(scaled))
    };
    let units = ["Б", "КБ", "МБ"];
    format!("{value} {}", units[unit])
}

pub fn format_expiry_parts(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> String {
    let month_name = match month {
        1 => "января",
        2 => "февраля",
        3 => "марта",
        4 => "апреля",
        5 => "мая",
        6 => "июня",
        7 => "июля",
        8 => "августа",
        9 => "сентября",
        10 => "октября",
        11 => "ноября",
        12 => "декабря",
        _ => return String::new(),
    };
    format!("{day} {month_name} {year:04}, {hour:02}:{minute:02}")
}

pub fn parse_app_url(url: &str) -> Route {
    let (before_hash, fragment) = match url.find('#') {
        Some(index) => (&url[..index], &url[index..]),
        None => (url, ""),
    };
    if before_hash.contains('?') {
        return Route::NotFound;
    }
    let path = match extract_path(before_hash) {
        Some(path) => path,
        None => return Route::NotFound,
    };
    if path == "/" {
        return match fragment {
            "#send-code" => Route::UploadCode,
            "#receive" => Route::Receive,
            "#receive-code" => Route::ReceiveCode,
            _ => Route::Upload,
        };
    }
    if let Some(id) = path.strip_prefix("/f/") {
        if is_file_id(id) {
            return Route::File {
                id: id.to_string(),
                fragment: fragment.to_string(),
            };
        }
    }
    Route::NotFound
}

fn extract_path(before_hash: &str) -> Option<&str> {
    if before_hash.starts_with('/') {
        if before_hash.starts_with("//") {
            return None;
        }
        return Some(before_hash);
    }
    let index = before_hash.find("://")?;
    let scheme = &before_hash[..index];
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let rest = &before_hash[index + 3..];
    let (authority, path) = match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(path)
}

fn is_file_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn split_http_origin(value: &str) -> Option<(&str, &str)> {
    let index = value.find("://")?;
    let scheme = &value[..index];
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        Some((scheme, &value[index + 3..]))
    } else {
        None
    }
}

fn origin_matches(scheme: &str, authority: &str, expected_origin: &str) -> bool {
    let expected = expected_origin.trim().trim_end_matches('/');
    let index = match expected.find("://") {
        Some(index) => index,
        None => return false,
    };
    let expected_scheme = &expected[..index];
    let expected_authority = &expected[index + 3..];
    scheme.eq_ignore_ascii_case(expected_scheme)
        && authority.eq_ignore_ascii_case(expected_authority)
}

pub fn parse_receive_link(input: &str, expected_origin: &str) -> Result<String, ValidationError> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(ValidationError::InvalidReceiveLink);
    }
    let path_with_hash = if let Some((scheme, rest)) = split_http_origin(trimmed) {
        let (authority, remainder) = match rest.find('/') {
            Some(slash) => (&rest[..slash], &rest[slash..]),
            None => (rest, "/"),
        };
        if authority.is_empty()
            || authority.contains('@')
            || !origin_matches(scheme, authority, expected_origin)
        {
            return Err(ValidationError::InvalidReceiveLink);
        }
        remainder.to_string()
    } else if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        trimmed.to_string()
    } else {
        return Err(ValidationError::InvalidReceiveLink);
    };
    match parse_app_url(&path_with_hash) {
        Route::File { id, fragment } => {
            if !fragment.is_empty() && parse_link(&fragment).is_err() {
                return Err(ValidationError::InvalidReceiveLink);
            }
            Ok(format!("/f/{id}{fragment}"))
        }
        _ => Err(ValidationError::InvalidReceiveLink),
    }
}
