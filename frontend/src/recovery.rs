use crate::crypto::{
    aes_gcm_decrypt, aes_gcm_encrypt, decode_base64url, derive_pbkdf2_sha256, encode_base64url,
    os_fill, parse_link, password_within_limits,
};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

pub const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
pub const CODE_LENGTH: usize = 10;

const SALT_LENGTH: usize = 16;
const NONCE_LENGTH: usize = 12;
const TAG_LENGTH: usize = 16;
const PROTECTED_FRAGMENT_LENGTH: usize = 109;
const CAPSULE_BYTES: usize = SALT_LENGTH + NONCE_LENGTH + PROTECTED_FRAGMENT_LENGTH + TAG_LENGTH;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryError {
    InvalidCode,
    InvalidLink,
    RecoveryFailed,
}

impl RecoveryError {
    pub fn code(self) -> &'static str {
        match self {
            RecoveryError::InvalidCode => "invalid_code",
            RecoveryError::InvalidLink => "invalid_link",
            RecoveryError::RecoveryFailed => "recovery_failed",
        }
    }
}

impl fmt::Display for RecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for RecoveryError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pub code: String,
    pub id: String,
    pub capsule: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedRecovery {
    pub id: String,
    pub fragment: String,
}

pub fn normalize_code(value: &str) -> Result<String, RecoveryError> {
    let normalized: String = value
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .map(|character| character.to_ascii_uppercase())
        .collect();
    if normalized.len() != CODE_LENGTH || !normalized.bytes().all(|byte| ALPHABET.contains(&byte)) {
        return Err(RecoveryError::InvalidCode);
    }
    Ok(normalized)
}

fn derive_code_id(normalized_code: &str) -> String {
    let digest = Sha256::digest(format!("sendly/code/v1/{normalized_code}").as_bytes());
    encode_base64url(&digest[..24])
}

pub fn code_id(value: &str) -> Result<String, RecoveryError> {
    let normalized = normalize_code(value)?;
    Ok(derive_code_id(&normalized))
}

fn fill_random<R: FnMut(&mut [u8]) -> Result<(), ()>>(
    source: &mut R,
    buffer: &mut [u8],
) -> Result<(), RecoveryError> {
    source(buffer).map_err(|_| RecoveryError::RecoveryFailed)
}

pub fn create_recovery(fragment: &str, password: &str) -> Result<Recovery, RecoveryError> {
    create_recovery_with_rng(fragment, password, os_fill)
}

pub fn create_recovery_with_rng<R: FnMut(&mut [u8]) -> Result<(), ()>>(
    fragment: &str,
    password: &str,
    mut rng: R,
) -> Result<Recovery, RecoveryError> {
    let mut link = parse_link(fragment).map_err(|_| RecoveryError::InvalidLink)?;
    let protection = ensure_protected_link(&link);
    link.zeroize();
    protection?;
    if fragment.len() != PROTECTED_FRAGMENT_LENGTH || !password_within_limits(password) {
        return Err(RecoveryError::RecoveryFailed);
    }
    let mut code_bytes = [0u8; CODE_LENGTH];
    fill_random(&mut rng, &mut code_bytes)?;
    let normalized: String = code_bytes
        .iter()
        .map(|byte| ALPHABET[(byte & 31) as usize] as char)
        .collect();
    let id = derive_code_id(&normalized);
    let mut salt = [0u8; SALT_LENGTH];
    fill_random(&mut rng, &mut salt)?;
    let mut nonce = [0u8; NONCE_LENGTH];
    fill_random(&mut rng, &mut nonce)?;

    let key = Zeroizing::new(derive_recovery_key(password, &salt, &normalized));
    let aad = format!("sendly/recovery/v1/{id}");
    let plaintext = Zeroizing::new(fragment.as_bytes().to_vec());
    let encrypted = aes_gcm_encrypt(&key, &nonce, aad.as_bytes(), plaintext.as_slice());
    let mut capsule_bytes = Zeroizing::new(Vec::with_capacity(CAPSULE_BYTES));
    capsule_bytes.extend_from_slice(&salt);
    capsule_bytes.extend_from_slice(&nonce);
    capsule_bytes.extend_from_slice(&encrypted);
    let capsule = format!("1.{}", encode_base64url(capsule_bytes.as_slice()));
    Ok(Recovery {
        code: format!("{}-{}", &normalized[..5], &normalized[5..]),
        id,
        capsule,
    })
}

fn ensure_protected_link(link: &crate::crypto::Link) -> Result<(), RecoveryError> {
    if link.protected {
        Ok(())
    } else {
        Err(RecoveryError::RecoveryFailed)
    }
}

fn derive_recovery_key(password: &str, salt: &[u8], normalized_code: &str) -> [u8; 32] {
    let mut salt_input = Vec::with_capacity(salt.len() + 20 + normalized_code.len());
    salt_input.extend_from_slice(salt);
    salt_input.extend_from_slice(b"sendly/recovery/v1/");
    salt_input.extend_from_slice(normalized_code.as_bytes());
    let key = derive_pbkdf2_sha256(password.as_bytes(), &salt_input);
    salt_input.zeroize();
    key
}

pub fn open_recovery(
    code: &str,
    password: &str,
    capsule: &str,
) -> Result<OpenedRecovery, RecoveryError> {
    let normalized = normalize_code(code)?;
    let id = derive_code_id(&normalized);
    let encoded = capsule
        .strip_prefix("1.")
        .ok_or(RecoveryError::RecoveryFailed)?;
    let capsule_bytes =
        decode_base64url(encoded, CAPSULE_BYTES).ok_or(RecoveryError::RecoveryFailed)?;
    let capsule_bytes = Zeroizing::new(capsule_bytes);
    if !password_within_limits(password) {
        return Err(RecoveryError::RecoveryFailed);
    }
    let salt = &capsule_bytes[..SALT_LENGTH];
    let nonce = &capsule_bytes[SALT_LENGTH..SALT_LENGTH + NONCE_LENGTH];
    let ciphertext = &capsule_bytes[SALT_LENGTH + NONCE_LENGTH..];
    let key = Zeroizing::new(derive_recovery_key(password, salt, &normalized));
    let aad = format!("sendly/recovery/v1/{id}");
    let plaintext = aes_gcm_decrypt(&key, nonce, aad.as_bytes(), ciphertext)
        .ok_or(RecoveryError::RecoveryFailed)?;
    let plaintext = Zeroizing::new(plaintext);
    let fragment =
        std::str::from_utf8(plaintext.as_slice()).map_err(|_| RecoveryError::RecoveryFailed)?;
    let mut link = parse_link(fragment).map_err(|_| RecoveryError::RecoveryFailed)?;
    let protection = ensure_protected_link(&link);
    link.zeroize();
    protection?;
    Ok(OpenedRecovery {
        id,
        fragment: fragment.to_string(),
    })
}
