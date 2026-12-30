use crate::crypto::ENCRYPTION;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub max_file_size: u64,
    pub max_ciphertext_size: u64,
    pub default_ttl_seconds: u64,
    pub max_ttl_seconds: u64,
    pub max_password_characters: usize,
    pub encryption: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMetadata {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub created_at: String,
    pub expires_at: String,
    pub password_protected: bool,
    pub encryption: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UploadResponse {
    pub file: FileMetadata,
    pub share_url: String,
    pub delete_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryResponse {
    pub capsule: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnlockResponse {
    pub token: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: Option<u16>,
    pub code: Option<String>,
    pub retry_after: Option<u64>,
}

const MESSAGE_ABORTED: &str = "Операция отменена или время ожидания истекло";
const MESSAGE_FALLBACK: &str = "Не удалось завершить операцию. Попробуйте снова";

pub fn config_available(config: &Config) -> bool {
    config.encryption == ENCRYPTION
}

fn invalid_timestamp() -> String {
    "invalid RFC3339 timestamp".to_string()
}

fn parse_digits(slice: &[u8]) -> Option<i64> {
    let mut value = 0i64;
    for byte in slice {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + i64::from(byte - b'0');
    }
    Some(value)
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    const DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let base = DAYS[(month - 1) as usize];
    if month == 2 && is_leap_year(year) {
        29
    } else {
        base
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let adjusted_year = if month <= 2 { year - 1 } else { year };
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn parse_fraction_millis(bytes: &[u8], start: usize) -> Result<(usize, i64), String> {
    let mut index = start;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == start {
        return Err(invalid_timestamp());
    }
    let fraction = &bytes[start..index];
    let mut milliseconds = 0i64;
    for position in 0..3 {
        let digit = match fraction.get(position) {
            Some(byte) => i64::from(byte - b'0'),
            None => 0,
        };
        milliseconds = milliseconds * 10 + digit;
    }
    Ok((index, milliseconds))
}

fn parse_timezone_offset(bytes: &[u8], index: usize) -> Result<(usize, i64), String> {
    match bytes[index] {
        b'Z' => Ok((index + 1, 0)),
        sign @ (b'+' | b'-') => {
            if bytes.len() != index + 6 || bytes[index + 3] != b':' {
                return Err(invalid_timestamp());
            }
            let hours = parse_digits(&bytes[index + 1..index + 3]).ok_or_else(invalid_timestamp)?;
            let minutes =
                parse_digits(&bytes[index + 4..index + 6]).ok_or_else(invalid_timestamp)?;
            if hours > 23 || minutes > 59 {
                return Err(invalid_timestamp());
            }
            let direction = if sign == b'+' { 1 } else { -1 };
            Ok((index + 6, direction * (hours * 3600 + minutes * 60)))
        }
        _ => Err(invalid_timestamp()),
    }
}

pub fn parse_rfc3339_millis(value: &str) -> Result<i64, String> {
    let bytes = value.as_bytes();
    if bytes.len() < 20 {
        return Err(invalid_timestamp());
    }
    let year = parse_digits(&bytes[0..4]).ok_or_else(invalid_timestamp)?;
    if bytes[4] != b'-' {
        return Err(invalid_timestamp());
    }
    let month = parse_digits(&bytes[5..7]).ok_or_else(invalid_timestamp)?;
    if bytes[7] != b'-' {
        return Err(invalid_timestamp());
    }
    let day = parse_digits(&bytes[8..10]).ok_or_else(invalid_timestamp)?;
    if bytes[10] != b'T' {
        return Err(invalid_timestamp());
    }
    let hour = parse_digits(&bytes[11..13]).ok_or_else(invalid_timestamp)?;
    if bytes[13] != b':' {
        return Err(invalid_timestamp());
    }
    let minute = parse_digits(&bytes[14..16]).ok_or_else(invalid_timestamp)?;
    if bytes[16] != b':' {
        return Err(invalid_timestamp());
    }
    let second = parse_digits(&bytes[17..19]).ok_or_else(invalid_timestamp)?;

    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(invalid_timestamp());
    }

    let mut index = 19;
    let mut milliseconds = 0;
    if bytes[index] == b'.' {
        let (next, fraction) = parse_fraction_millis(bytes, index + 1)?;
        index = next;
        milliseconds = fraction;
    }
    if index >= bytes.len() {
        return Err(invalid_timestamp());
    }
    let (end, offset_seconds) = parse_timezone_offset(bytes, index)?;
    if end != bytes.len() {
        return Err(invalid_timestamp());
    }

    let days = days_from_civil(year, month, day);
    let local_seconds = days * 86_400 + hour * 3600 + minute * 60 + second;
    let utc_seconds = local_seconds - offset_seconds;
    Ok(utc_seconds * 1000 + milliseconds)
}

pub fn map_error(code: Option<&str>, _status: Option<u16>, retry_after: Option<u64>) -> String {
    let message = match code {
        Some("invalid_code") => "Введите код из 10 символов",
        Some("recovery_failed") => "Неверный пароль или код получения",
        Some("code_conflict") => "Не удалось создать код. Повторите отправку",
        Some("access_denied") => "Неверный пароль или поврежден ключ в ссылке",
        Some("crypto_unavailable") => {
            "Браузер не поддерживает шифрование. Откройте сайт по https в современном браузере"
        }
        Some("invalid_link") => {
            "Ссылка неполная или повреждена. Скопируйте её целиком, включая часть после #"
        }
        Some("decryption_failed") => {
            "Не удалось расшифровать файл: неверный ключ или файл поврежден"
        }
        Some("encryption_mismatch") => "Формат файла не соответствует зашифрованной ссылке",
        Some("not_found") => "Файл удален или срок ссылки истек",
        Some("invalid_input") => "Проверьте имя файла, пароль и срок хранения",
        Some("file_too_large") => "Файл слишком большой",
        Some("storage_full") => "Хранилище заполнено",
        Some("busy") => "Сервис занят. Повторите позже",
        Some("rate_limited") => "Слишком много запросов",
        Some("origin_denied") => "Адрес сайта не соответствует настройкам сервера",
        Some("aborted") | Some("cancelled") | Some("AbortError") => MESSAGE_ABORTED,
        _ => MESSAGE_FALLBACK,
    };
    if message == MESSAGE_ABORTED {
        return message.to_string();
    }
    match retry_after {
        Some(seconds) => format!("{message}. Повторите через {seconds} с"),
        None => message.to_string(),
    }
}

pub fn error_message(error: &ApiError) -> String {
    map_error(error.code.as_deref(), error.status, error.retry_after)
}
