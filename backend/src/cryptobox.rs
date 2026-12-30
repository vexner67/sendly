//! Legacy authenticated envelope, token, and framed blob formatting.
//!
//! Wire compatibility matches the Go implementation:
//! - random AES-256-GCM nonce framing is `nonce(12) || ciphertext || tag(16)`;
//! - envelopes version 1 wrap a random 32-byte key with the master key or
//!   PBKDF2-HMAC-SHA256(password, salt, 600000, 32) using AAD
//!   `sendly/key/v1/<id>`;
//! - tokens use AAD `sendly/token/v1` and base64url no-pad, with a 2048-byte
//!   token length bound;
//! - frames are 4-byte big-endian length prefixes followed by sealed 64 KiB
//!   chunks with AAD `sendly/blob/v1/<id> || u64be(index) || u32be(length)`,
//!   ending in a mandatory authenticated zero-length terminator.
//!
//! Authentication failures are reported as [`Error::Authentication`].

use std::io::{ErrorKind, Read, Write};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use pbkdf2::pbkdf2_hmac;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::domain::{Envelope, Error, Result};

/// Plaintext bytes carried by each authenticated frame.
pub const CHUNK_SIZE: usize = 64 * 1024;
/// PBKDF2-HMAC-SHA256 iteration count for password envelopes.
pub const ITERATIONS: u32 = 600_000;

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// Legacy vault holding the 32-byte master key in zeroized memory.
#[derive(Debug)]
pub struct Vault {
    master: Zeroizing<[u8; 32]>,
}

impl Vault {
    /// Creates a vault from exactly 32 master key bytes.
    pub fn new(master: &[u8]) -> Result<Self> {
        let key: [u8; 32] = master
            .try_into()
            .map_err(|_| Error::Internal("master key must contain 32 bytes".to_string()))?;
        Ok(Self {
            master: Zeroizing::new(key),
        })
    }
}

fn aead(key: &[u8]) -> Result<Aes256Gcm> {
    if key.len() != 32 {
        return Err(Error::Internal("key must contain 32 bytes".to_string()));
    }
    Ok(Aes256Gcm::new_from_slice(key).expect("validated key length"))
}

fn seal_with(cipher: &Aes256Gcm, data: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let nonce_bytes = random(NONCE_LEN);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let sealed = cipher
        .encrypt(nonce, Payload { msg: data, aad })
        .expect("AES-GCM encryption cannot fail");
    let mut output = Vec::with_capacity(NONCE_LEN + sealed.len());
    output.extend_from_slice(&nonce_bytes);
    output.extend_from_slice(&sealed);
    Ok(output)
}

fn seal(key: &[u8], data: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let cipher = aead(key)?;
    seal_with(&cipher, data, aad)
}

fn open(key: &[u8], data: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    let cipher = aead(key)?;
    if data.len() < NONCE_LEN + TAG_LEN {
        return Err(Error::Authentication);
    }
    let (nonce_bytes, ciphertext) = data.split_at(NONCE_LEN);
    cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| Error::Authentication)
}

fn block_aad(id: &str, index: u64, length: u32) -> Vec<u8> {
    let mut aad = Vec::with_capacity(b"sendly/blob/v1/".len() + id.len() + 12);
    aad.extend_from_slice(b"sendly/blob/v1/");
    aad.extend_from_slice(id.as_bytes());
    aad.extend_from_slice(&index.to_be_bytes());
    aad.extend_from_slice(&length.to_be_bytes());
    aad
}

fn derive_key(password: &str, salt: &[u8]) -> Zeroizing<Vec<u8>> {
    let mut key = Zeroizing::new(vec![0u8; 32]);
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, ITERATIONS, &mut key[..]);
    key
}

fn master_vec(vault: &Vault) -> Zeroizing<Vec<u8>> {
    Zeroizing::new(vault.master.to_vec())
}

fn read_full_or_auth(src: &mut dyn Read, buffer: &mut [u8]) -> Result<()> {
    let mut offset = 0;
    while offset < buffer.len() {
        match src.read(&mut buffer[offset..]) {
            Ok(0) => return Err(Error::Authentication),
            Ok(count) => offset += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(Error::Authentication),
        }
    }
    Ok(())
}

fn read_chunk(src: &mut dyn Read, buffer: &mut [u8]) -> Result<(usize, bool)> {
    let mut offset = 0;
    while offset < buffer.len() {
        match src.read(&mut buffer[offset..]) {
            Ok(0) => return Ok((offset, true)),
            Ok(count) => offset += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::Io(error)),
        }
    }
    Ok((offset, false))
}

fn write_frame(
    dst: &mut dyn Write,
    cipher: &Aes256Gcm,
    plain: &[u8],
    id: &str,
    index: u64,
) -> Result<()> {
    let length =
        u32::try_from(plain.len()).map_err(|_| Error::Internal("frame too large".to_string()))?;
    let aad = block_aad(id, index, length);
    let sealed = seal_with(cipher, plain, &aad)?;
    let mut frame = Vec::with_capacity(4 + sealed.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&sealed);
    dst.write_all(&frame).map_err(Error::Io)
}

/// Generates `n` bytes from the operating system CSPRNG.
pub fn random(n: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; n];
    getrandom::getrandom(&mut bytes).expect("operating system random source failed");
    bytes
}

/// Generates a 32-character URL-safe file identifier.
pub fn id() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random(24))
}

impl crate::app::Vault for Vault {
    fn new_key(&self, id: &str, password: &str) -> Result<(Vec<u8>, Envelope)> {
        let mut envelope = Envelope {
            version: 1,
            ..Envelope::default()
        };
        let wrapping = if password.is_empty() {
            master_vec(self)
        } else {
            envelope.salt = random(32);
            derive_key(password, &envelope.salt)
        };
        let key = random(32);
        let aad = format!("sendly/key/v1/{id}");
        envelope.wrapped = seal(&wrapping, &key, aad.as_bytes())?;
        Ok((key, envelope))
    }

    fn open_key(&self, id: &str, password: &str, envelope: Envelope) -> Result<Vec<u8>> {
        if envelope.version != 1 || (!envelope.salt.is_empty() && envelope.salt.len() != 32) {
            return Err(Error::Authentication);
        }
        let wrapping = if envelope.salt.is_empty() {
            master_vec(self)
        } else {
            derive_key(password, &envelope.salt)
        };
        let aad = format!("sendly/key/v1/{id}");
        let key = open(&wrapping, &envelope.wrapped, aad.as_bytes())?;
        if key.len() != 32 {
            return Err(Error::Authentication);
        }
        Ok(key)
    }

    fn encrypt(&self, dst: &mut dyn Write, src: &mut dyn Read, key: &[u8], id: &str) -> Result<()> {
        let cipher = aead(key)?;
        let mut plain = Zeroizing::new(vec![0u8; CHUNK_SIZE]);
        let mut index = 0u64;
        loop {
            let (count, eof) = read_chunk(src, &mut plain)?;
            if count > 0 {
                write_frame(dst, &cipher, &plain[..count], id, index)?;
                index += 1;
            }
            if eof {
                return write_frame(dst, &cipher, &[], id, index);
            }
        }
    }

    fn decrypt(
        &self,
        dst: &mut dyn Write,
        src: &mut dyn Read,
        key: &[u8],
        id: &str,
        max: i64,
    ) -> Result<()> {
        let cipher = aead(key)?;
        let mut header = [0u8; 4];
        let mut sealed = vec![0u8; CHUNK_SIZE + NONCE_LEN + TAG_LEN];
        let mut total = 0i64;
        let mut index = 0u64;
        loop {
            read_full_or_auth(src, &mut header)?;
            let length = u32::from_be_bytes(header);
            if length as usize > CHUNK_SIZE {
                return Err(Error::Authentication);
            }
            let frame_len = length as usize + NONCE_LEN + TAG_LEN;
            read_full_or_auth(src, &mut sealed[..frame_len])?;
            let (nonce_bytes, ciphertext) = sealed[..frame_len].split_at(NONCE_LEN);
            let aad = block_aad(id, index, length);
            let plain = Zeroizing::new(
                cipher
                    .decrypt(
                        Nonce::from_slice(nonce_bytes),
                        Payload {
                            msg: ciphertext,
                            aad: &aad,
                        },
                    )
                    .map_err(|_| Error::Authentication)?,
            );
            total += plain.len() as i64;
            if total > max {
                return Err(Error::Authentication);
            }
            if length == 0 {
                let mut extra = [0u8; 1];
                match src.read(&mut extra) {
                    Ok(0) => return Ok(()),
                    _ => return Err(Error::Authentication),
                }
            }
            dst.write_all(&plain).map_err(Error::Io)?;
            index += 1;
        }
    }

    fn seal_token(&self, data: &[u8]) -> Result<String> {
        let sealed = seal(&*self.master, data, b"sendly/token/v1")?;
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sealed))
    }

    fn open_token(&self, token: &str) -> Result<Vec<u8>> {
        if token.len() > 2048 {
            return Err(Error::Authentication);
        }
        let sealed = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(token)
            .map_err(|_| Error::Authentication)?;
        open(&*self.master, &sealed, b"sendly/token/v1")
    }
}
