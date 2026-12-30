use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use pbkdf2::pbkdf2_hmac;
use serde::Serialize;
use sha2::Sha256;
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

pub const ENCRYPTION: &str = "e2ee_aes_256_gcm_v1";
pub const MAX_FILES: usize = 10;
pub const MAX_TOTAL_SIZE: usize = 100 * 1024 * 1024;
pub const CIPHERTEXT_OVERHEAD: usize = 16384;
pub const MAGIC: &[u8; 8] = b"SDENC001";
pub const MAX_METADATA_SIZE: usize = 8192;
pub const PASSWORD_MAX_CHARS: usize = 32;

const WRAP_AAD: &[u8] = b"sendly/key/v1";
const PBKDF2_ITERATIONS: u32 = 600_000;
const KEY_LENGTH: usize = 32;
const NONCE_LENGTH: usize = 12;
const SALT_LENGTH: usize = 16;
const TAG_LENGTH: usize = 16;
const WRAPPED_KEY_LENGTH: usize = KEY_LENGTH + TAG_LENGTH;
const PROTECTED_LINK_BYTES: usize = SALT_LENGTH + NONCE_LENGTH + WRAPPED_KEY_LENGTH;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoError {
    InvalidInput,
    FileTooLarge,
    InvalidLink,
    AccessDenied,
    DecryptionFailed,
    CryptoUnavailable,
}

impl CryptoError {
    pub fn code(self) -> &'static str {
        match self {
            CryptoError::InvalidInput => "invalid_input",
            CryptoError::FileTooLarge => "file_too_large",
            CryptoError::InvalidLink => "invalid_link",
            CryptoError::AccessDenied => "access_denied",
            CryptoError::DecryptionFailed => "decryption_failed",
            CryptoError::CryptoUnavailable => "crypto_unavailable",
        }
    }
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for CryptoError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub protected: bool,
    pub bytes: Vec<u8>,
}

impl Link {
    pub fn zeroize(&mut self) {
        self.bytes.zeroize();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encrypted {
    pub body: Vec<u8>,
    pub fragment: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFile {
    pub name: String,
    pub bytes: Vec<u8>,
    pub size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decrypted {
    Single {
        name: String,
        bytes: Vec<u8>,
        size: usize,
    },
    Multiple {
        files: Vec<DecodedFile>,
        size: usize,
    },
}

#[derive(Serialize)]
struct MetadataEntry<'a> {
    name: &'a str,
    size: u64,
}

#[derive(Serialize)]
struct MetadataManifest<'a> {
    files: Vec<MetadataEntry<'a>>,
}

pub fn is_forbidden_name_char(character: char) -> bool {
    if character.is_control() {
        return true;
    }
    matches!(
        character,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

pub fn valid_file_name(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.trim() != name || name.len() > 240 {
        return false;
    }
    name.chars().all(|character| {
        !is_forbidden_name_char(character) && !matches!(character, '/' | '\\' | ':')
    })
}

pub(crate) fn password_within_limits(password: &str) -> bool {
    !password.is_empty() && password.chars().count() <= PASSWORD_MAX_CHARS
}

pub(crate) fn encode_base64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Strict canonical unpadded base64url decoding for a fixed byte length.
pub(crate) fn decode_base64url(value: &str, length: usize) -> Option<Vec<u8>> {
    let expected_length = (length * 4).div_ceil(3);
    if value.len() != expected_length {
        return None;
    }
    let mut decoded = Vec::with_capacity(length);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in value.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        } as u32;
        buffer = (buffer << 6) | digit;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            decoded.push((buffer >> bits) as u8);
            buffer &= (1u32 << bits) - 1;
        }
    }
    if bits > 0 && buffer != 0 {
        return None;
    }
    Some(decoded)
}

pub(crate) fn derive_pbkdf2_sha256(password: &[u8], salt: &[u8]) -> [u8; KEY_LENGTH] {
    let mut key = [0u8; KEY_LENGTH];
    pbkdf2_hmac::<Sha256>(password, salt, PBKDF2_ITERATIONS, &mut key);
    key
}

pub(crate) fn aes_gcm_encrypt(
    key: &[u8; KEY_LENGTH],
    iv: &[u8],
    aad: &[u8],
    plaintext: &[u8],
) -> Vec<u8> {
    let cipher = Aes256Gcm::new(key.into());
    cipher
        .encrypt(
            Nonce::from_slice(iv),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .expect("AES-256-GCM encryption cannot fail")
}

pub(crate) fn aes_gcm_decrypt(
    key: &[u8; KEY_LENGTH],
    iv: &[u8],
    aad: &[u8],
    ciphertext: &[u8],
) -> Option<Vec<u8>> {
    let cipher = Aes256Gcm::new(key.into());
    cipher
        .decrypt(
            Nonce::from_slice(iv),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .ok()
}

pub fn parse_link(fragment: &str) -> Result<Link, CryptoError> {
    let raw = fragment.strip_prefix('#').unwrap_or(fragment);
    let mut version_seen = false;
    let mut key_value = None;
    let mut protected_value = None;
    for part in raw.split('&') {
        let (name, value) = part.split_once('=').ok_or(CryptoError::InvalidLink)?;
        match name {
            "v" => {
                if version_seen || value != "1" {
                    return Err(CryptoError::InvalidLink);
                }
                version_seen = true;
            }
            "k" => {
                if key_value.is_some() {
                    return Err(CryptoError::InvalidLink);
                }
                key_value = Some(value);
            }
            "p" => {
                if protected_value.is_some() {
                    return Err(CryptoError::InvalidLink);
                }
                protected_value = Some(value);
            }
            _ => return Err(CryptoError::InvalidLink),
        }
    }
    if !version_seen {
        return Err(CryptoError::InvalidLink);
    }
    let (protected, encoded, length) = match (key_value, protected_value) {
        (Some(key), None) => (false, key, KEY_LENGTH),
        (None, Some(protected)) => (true, protected, PROTECTED_LINK_BYTES),
        _ => return Err(CryptoError::InvalidLink),
    };
    let bytes = decode_base64url(encoded, length).ok_or(CryptoError::InvalidLink)?;
    Ok(Link { protected, bytes })
}

fn fill_random<R: FnMut(&mut [u8]) -> Result<(), ()>>(
    source: &mut R,
    buffer: &mut [u8],
) -> Result<(), CryptoError> {
    source(buffer).map_err(|_| CryptoError::CryptoUnavailable)
}

pub(crate) fn os_fill(buffer: &mut [u8]) -> Result<(), ()> {
    getrandom::getrandom(buffer).map_err(drop)
}

pub fn encrypt_files(
    files: &[InputFile],
    password: &str,
    max_size: usize,
) -> Result<Encrypted, CryptoError> {
    encrypt_files_with_rng(files, password, max_size, os_fill)
}

pub fn encrypt_file(
    bytes: &[u8],
    name: &str,
    password: &str,
    max_size: usize,
) -> Result<Encrypted, CryptoError> {
    let files = [InputFile {
        name: name.to_string(),
        bytes: bytes.to_vec(),
    }];
    encrypt_files(&files, password, max_size)
}

pub fn encrypt_files_with_rng<R: FnMut(&mut [u8]) -> Result<(), ()>>(
    files: &[InputFile],
    password: &str,
    max_size: usize,
    mut rng: R,
) -> Result<Encrypted, CryptoError> {
    validate_files_for_encryption(files, password, max_size)?;
    // File count and name limits bound the serialized manifest below MAX_METADATA_SIZE.
    let metadata = build_metadata(files)?;

    let mut raw_key = Zeroizing::new([0u8; KEY_LENGTH]);
    fill_random(&mut rng, raw_key.as_mut_slice())?;

    let fragment = if password.is_empty() {
        format!("#v=1&k={}", encode_base64url(raw_key.as_slice()))
    } else {
        let mut salt = [0u8; SALT_LENGTH];
        fill_random(&mut rng, &mut salt)?;
        let mut wrap_iv = [0u8; NONCE_LENGTH];
        fill_random(&mut rng, &mut wrap_iv)?;
        let wrapping_key = Zeroizing::new(derive_pbkdf2_sha256(password.as_bytes(), &salt));
        let wrapped = aes_gcm_encrypt(&wrapping_key, &wrap_iv, WRAP_AAD, raw_key.as_slice());
        let mut payload = [0u8; PROTECTED_LINK_BYTES];
        payload[..SALT_LENGTH].copy_from_slice(&salt);
        payload[SALT_LENGTH..SALT_LENGTH + NONCE_LENGTH].copy_from_slice(&wrap_iv);
        payload[SALT_LENGTH + NONCE_LENGTH..].copy_from_slice(&wrapped);
        format!("#v=1&p={}", encode_base64url(&payload))
    };

    let total: usize = files.iter().map(|file| file.bytes.len()).sum();
    let mut plaintext = Zeroizing::new(Vec::with_capacity(4 + metadata.len() + total));
    plaintext.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
    plaintext.extend_from_slice(&metadata);
    for file in files {
        plaintext.extend_from_slice(&file.bytes);
    }

    let mut content_iv = [0u8; NONCE_LENGTH];
    fill_random(&mut rng, &mut content_iv)?;
    let encrypted = aes_gcm_encrypt(&raw_key, &content_iv, MAGIC, plaintext.as_slice());
    let mut body = Vec::with_capacity(MAGIC.len() + NONCE_LENGTH + encrypted.len());
    body.extend_from_slice(MAGIC);
    body.extend_from_slice(&content_iv);
    body.extend_from_slice(&encrypted);
    Ok(Encrypted { body, fragment })
}

fn validate_files_for_encryption(
    files: &[InputFile],
    password: &str,
    max_size: usize,
) -> Result<(), CryptoError> {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(CryptoError::InvalidInput);
    }
    if files.iter().any(|file| !valid_file_name(&file.name)) {
        return Err(CryptoError::InvalidInput);
    }
    let total: u64 = files.iter().map(|file| file.bytes.len() as u64).sum();
    if total > max_size.min(MAX_TOTAL_SIZE) as u64 {
        return Err(CryptoError::FileTooLarge);
    }
    if !password.is_empty() && !password_within_limits(password) {
        return Err(CryptoError::InvalidInput);
    }
    Ok(())
}

fn build_metadata(files: &[InputFile]) -> Result<Vec<u8>, CryptoError> {
    let entries: Vec<MetadataEntry<'_>> = files
        .iter()
        .map(|file| MetadataEntry {
            name: &file.name,
            size: file.bytes.len() as u64,
        })
        .collect();
    let serialized = if entries.len() == 1 {
        serde_json::to_vec(&entries[0])
    } else {
        serde_json::to_vec(&MetadataManifest { files: entries })
    };
    serialized.map_err(|_| CryptoError::InvalidInput)
}

pub fn decrypt_file(
    body: &[u8],
    fragment: &str,
    password: &str,
    max_size: usize,
) -> Result<Decrypted, CryptoError> {
    let mut link = parse_link(fragment)?;
    let result = decrypt_with_link(&link, body, password, max_size);
    link.zeroize();
    result
}

fn decrypt_with_link(
    link: &Link,
    body: &[u8],
    password: &str,
    max_size: usize,
) -> Result<Decrypted, CryptoError> {
    let raw_key = extract_raw_key(link, password)?;

    if body.len() < MAGIC.len() + NONCE_LENGTH + TAG_LENGTH + 4
        || body.len() > max_size.saturating_add(CIPHERTEXT_OVERHEAD)
    {
        return Err(CryptoError::DecryptionFailed);
    }
    if &body[..MAGIC.len()] != MAGIC.as_slice() {
        return Err(CryptoError::DecryptionFailed);
    }
    let decrypted = aes_gcm_decrypt(
        &raw_key,
        &body[MAGIC.len()..MAGIC.len() + NONCE_LENGTH],
        MAGIC,
        &body[MAGIC.len() + NONCE_LENGTH..],
    )
    .ok_or(CryptoError::DecryptionFailed)?;
    let plaintext = Zeroizing::new(decrypted);
    parse_plaintext(plaintext.as_slice(), max_size)
}

fn extract_raw_key(
    link: &Link,
    password: &str,
) -> Result<Zeroizing<[u8; KEY_LENGTH]>, CryptoError> {
    let mut raw_key = Zeroizing::new([0u8; KEY_LENGTH]);
    if link.protected {
        if !password_within_limits(password) {
            return Err(CryptoError::AccessDenied);
        }
        let salt = &link.bytes[..SALT_LENGTH];
        let wrap_iv = &link.bytes[SALT_LENGTH..SALT_LENGTH + NONCE_LENGTH];
        let wrapped = &link.bytes[SALT_LENGTH + NONCE_LENGTH..];
        let wrapping_key = Zeroizing::new(derive_pbkdf2_sha256(password.as_bytes(), salt));
        let wrapped_key = aes_gcm_decrypt(&wrapping_key, wrap_iv, WRAP_AAD, wrapped)
            .ok_or(CryptoError::AccessDenied)?;
        let wrapped_key = Zeroizing::new(wrapped_key);
        raw_key.copy_from_slice(&wrapped_key);
    } else {
        raw_key.copy_from_slice(&link.bytes);
    }
    Ok(raw_key)
}

fn parse_plaintext(plaintext: &[u8], max_size: usize) -> Result<Decrypted, CryptoError> {
    let metadata_length =
        u32::from_be_bytes([plaintext[0], plaintext[1], plaintext[2], plaintext[3]]) as usize;
    if metadata_length < 1
        || metadata_length > MAX_METADATA_SIZE
        || metadata_length > plaintext.len() - 4
    {
        return Err(CryptoError::DecryptionFailed);
    }
    let metadata_bytes = &plaintext[4..4 + metadata_length];
    let metadata_text =
        std::str::from_utf8(metadata_bytes).map_err(|_| CryptoError::DecryptionFailed)?;
    let metadata: serde_json::Value =
        serde_json::from_str(metadata_text).map_err(|_| CryptoError::DecryptionFailed)?;
    let entries = parse_manifest_entries(&metadata)?;
    let total = validate_manifest_sizes(&entries, plaintext.len() - 4 - metadata_length, max_size)?;

    let data_start = 4 + metadata_length;
    if entries.len() == 1 {
        let (name, size) = entries[0];
        return Ok(Decrypted::Single {
            name: name.to_string(),
            bytes: plaintext[data_start..].to_vec(),
            size: size as usize,
        });
    }
    let mut files = Vec::with_capacity(entries.len());
    let mut offset = data_start;
    for (name, size) in entries {
        let end = offset + size as usize;
        files.push(DecodedFile {
            name: name.to_string(),
            bytes: plaintext[offset..end].to_vec(),
            size: size as usize,
        });
        offset = end;
    }
    Ok(Decrypted::Multiple {
        files,
        size: total as usize,
    })
}

fn parse_manifest_entries(metadata: &serde_json::Value) -> Result<Vec<(&str, u64)>, CryptoError> {
    let object = metadata.as_object().ok_or(CryptoError::DecryptionFailed)?;
    let entries = if let Some(files_value) = object.get("files") {
        let array = files_value
            .as_array()
            .ok_or(CryptoError::DecryptionFailed)?;
        if array.is_empty() || array.len() > MAX_FILES {
            return Err(CryptoError::DecryptionFailed);
        }
        let mut entries = Vec::with_capacity(array.len());
        for entry in array {
            entries.push(parse_metadata_entry(entry)?);
        }
        entries
    } else {
        vec![parse_metadata_entry(metadata)?]
    };
    Ok(entries)
}

fn parse_metadata_entry(entry: &serde_json::Value) -> Result<(&str, u64), CryptoError> {
    let object = entry.as_object().ok_or(CryptoError::DecryptionFailed)?;
    let name = object
        .get("name")
        .and_then(serde_json::Value::as_str)
        .ok_or(CryptoError::DecryptionFailed)?;
    let size = object
        .get("size")
        .and_then(serde_json::Value::as_u64)
        .ok_or(CryptoError::DecryptionFailed)?;
    if !valid_file_name(name) {
        return Err(CryptoError::DecryptionFailed);
    }
    Ok((name, size))
}

fn validate_manifest_sizes(
    entries: &[(&str, u64)],
    remaining: usize,
    max_size: usize,
) -> Result<u64, CryptoError> {
    let limit = max_size.min(MAX_TOTAL_SIZE) as u64;
    let mut total: u64 = 0;
    for (_, size) in entries {
        total = total.saturating_add(*size);
        if total > limit {
            return Err(CryptoError::DecryptionFailed);
        }
    }
    if total != remaining as u64 {
        return Err(CryptoError::DecryptionFailed);
    }
    Ok(total)
}
