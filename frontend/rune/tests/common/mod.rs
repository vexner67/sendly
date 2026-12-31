#![allow(dead_code)]

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::Value;

pub fn fixtures() -> Value {
    serde_json::from_str(include_str!("../fixtures.json")).expect("valid fixtures")
}

pub fn decode_standard(value: &str) -> Vec<u8> {
    STANDARD.decode(value).expect("valid base64 fixture")
}

/// Mirrors the deterministic RNG used to generate the legacy JavaScript fixtures.
pub fn deterministic_rng(seed: u8) -> impl FnMut(&mut [u8]) -> Result<(), ()> {
    let mut counter: u32 = 0;
    move |buffer: &mut [u8]| {
        for (index, byte) in buffer.iter_mut().enumerate() {
            let value = (u32::from(seed) * 131 + counter * 17 + index as u32 * 7 + 3) & 255;
            *byte = value as u8;
            counter += 1;
        }
        Ok(())
    }
}

pub fn encode_url_safe(bytes: &[u8]) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn encrypt_fixture_plaintext(key: &[u8; 32], iv: &[u8; 12], plaintext: &[u8]) -> Vec<u8> {
    use aes_gcm::aead::{Aead, Payload};
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    let cipher = Aes256Gcm::new(key.into());
    let encrypted = cipher
        .encrypt(
            Nonce::from_slice(iv),
            Payload {
                msg: plaintext,
                aad: sendly_web::crypto::MAGIC,
            },
        )
        .expect("encrypt crafted plaintext");
    let mut body = Vec::with_capacity(8 + 12 + encrypted.len());
    body.extend_from_slice(sendly_web::crypto::MAGIC);
    body.extend_from_slice(iv);
    body.extend_from_slice(&encrypted);
    body
}

pub fn plaintext_with_metadata(metadata: &[u8], data: &[u8]) -> Vec<u8> {
    let mut plaintext = Vec::with_capacity(4 + metadata.len() + data.len());
    plaintext.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
    plaintext.extend_from_slice(metadata);
    plaintext.extend_from_slice(data);
    plaintext
}
