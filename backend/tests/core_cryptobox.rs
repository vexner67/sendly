use base64::Engine as _;
use sendly_backend::app::Vault as _;
use sendly_backend::cryptobox::*;
use sendly_backend::domain::{Envelope, Error, Result};
use std::io::{Cursor, Read, Write};

const TOKEN_FIXTURE: &str = "AAAAAAAAAAAAAAAAYtnSv9ZVrslnw8xbNUjw7bOZNXnBUIns0MJtIUeGd6Kq";
const PWKEY_FIXTURE: &str = "OC4gpq+4gJmHWKreR2SC6zQciMKfpHLeb1xfZQN/CGY=";
const PWSALT_FIXTURE: &str = "qILFOLHqFDBogoOcwwjCr/O/8Ia65+p15jYOe0bGqh0=";
const PWWRAPPED_FIXTURE: &str =
    "AAAAAAAAAAAAAAAABV3z/+mhTXMJcZWcQtekNxP1Mhqb15/nTe1LP9LNjm5KRch3PpNWNIKMvMXMqswq";
const NPKEY_FIXTURE: &str = "J0c0VhUWGs3gBV2T6JdsvbCVW/zNNwFqCzftypNBnKM=";
const NPWRAPPED_FIXTURE: &str =
    "AAAAAAAAAAAAAAAAKfuBiKA6mXDorfSm8Lv9JGLWDa/ltmFFi6leSVa+wfVlFu9gG0MacKVUdsZo6afN";
const FRAME_FIXTURE: &str = "AAAAEwAAAAAAAAAAAAAAAPj/n7s3RKVqVB+C/PcOVgYCQ/tpR74kYU1QjVh9HypmUvXpAAAAAAAAAAAAAAAAAAAAAHVHhZUyY/qA3gaCHm948pg=";
const EMPTYFRAME_FIXTURE: &str = "AAAAAAAAAAAAAAAAAAAAAL1sLSgEF8TX24n8YaOhoS0=";

fn master() -> Vec<u8> {
    (0u8..32).collect()
}

fn frame_key() -> Vec<u8> {
    (0u8..32).map(|value| 255 - value).collect()
}

fn seal_raw(key: &[u8], data: &[u8], aad: &[u8]) -> Vec<u8> {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use aes_gcm::{Aes256Gcm, Nonce};
    let cipher = Aes256Gcm::new_from_slice(key).expect("key");
    let nonce = [0u8; 12];
    let sealed = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: data, aad })
        .expect("seal");
    let mut output = nonce.to_vec();
    output.extend_from_slice(&sealed);
    output
}
fn vault() -> Vault {
    Vault::new(&master()).expect("vault")
}

fn std_b64(value: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(value)
        .expect("base64")
}

fn framed_encrypt(key: &[u8], data: &[u8], id: &str) -> Vec<u8> {
    let v = vault();
    let mut out = Vec::new();
    v.encrypt(&mut out, &mut Cursor::new(data), key, id)
        .expect("encrypt");
    out
}

fn framed_decrypt(blob: &[u8], key: &[u8], id: &str, max: i64) -> Result<Vec<u8>> {
    let v = vault();
    let mut out = Vec::new();
    v.decrypt(&mut out, &mut Cursor::new(blob), key, id, max)?;
    Ok(out)
}

#[test]
fn decrypts_sendly_generated_fixtures() {
    let v = vault();
    assert_eq!(
        v.open_token(TOKEN_FIXTURE).expect("token"),
        b"legacy-token-data"
    );

    let pw = Envelope {
        version: 1,
        salt: std_b64(PWSALT_FIXTURE),
        wrapped: std_b64(PWWRAPPED_FIXTURE),
    };
    let key = v
        .open_key("fixture-id", "password", pw)
        .expect("password envelope");
    assert_eq!(key, std_b64(PWKEY_FIXTURE));

    let np = Envelope {
        version: 1,
        salt: Vec::new(),
        wrapped: std_b64(NPWRAPPED_FIXTURE),
    };
    let key = v.open_key("fixture-id", "", np).expect("master envelope");
    assert_eq!(key, std_b64(NPKEY_FIXTURE));

    let plain = framed_decrypt(&std_b64(FRAME_FIXTURE), &frame_key(), "frame-id", 1024)
        .expect("frame fixture");
    assert_eq!(plain, b"hello framed legacy");

    let empty = framed_decrypt(&std_b64(EMPTYFRAME_FIXTURE), &frame_key(), "frame-id", 0)
        .expect("empty frame fixture");
    assert!(empty.is_empty());
}

#[test]
fn vault_and_random_helpers() {
    for bad in [vec![], vec![0u8; 31], vec![0u8; 33]] {
        let error = Vault::new(&bad).expect_err("reject length");
        assert_eq!(error.to_string(), "master key must contain 32 bytes");
    }
    assert!(random(0).is_empty());
    assert_eq!(random(17).len(), 17);
    let first = id();
    let second = id();
    assert_eq!(first.len(), 32);
    assert_ne!(first, second);
    assert!(first
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    assert_eq!(
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&first)
            .expect("id base64")
            .len(),
        24
    );
}

#[test]
fn frames_roundtrip_and_reject_damage() {
    let key = master();
    for size in [0, 1, CHUNK_SIZE, CHUNK_SIZE + 1, CHUNK_SIZE * 3] {
        let data = vec![42u8; size];
        let blob = framed_encrypt(&key, &data, "file");
        let chunks = size.div_ceil(CHUNK_SIZE);
        assert_eq!(blob.len(), size + 32 * (chunks + 1));
        assert_eq!(
            framed_decrypt(&blob, &key, "file", size as i64).expect("roundtrip"),
            data
        );
        for bad in [blob[..blob.len() - 1].to_vec(), {
            let mut appended = blob.clone();
            appended.push(0);
            appended
        }] {
            let error = framed_decrypt(&bad, &key, "file", size as i64).unwrap_err();
            assert!(matches!(error, Error::Authentication));
        }
        let mut tampered = blob.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(matches!(
            framed_decrypt(&tampered, &key, "file", size as i64),
            Err(Error::Authentication)
        ));
        assert!(matches!(
            framed_decrypt(&blob, &key, "other", size as i64),
            Err(Error::Authentication)
        ));
        let wrong_key = vec![7u8; 32];
        assert!(matches!(
            framed_decrypt(&blob, &wrong_key, "file", size as i64),
            Err(Error::Authentication)
        ));
    }
}

#[test]
fn frame_reordering_bound_and_malformed_inputs() {
    let key = master();
    let data = vec![7u8; 2 * CHUNK_SIZE];
    let blob = framed_encrypt(&key, &data, "id");
    let frame_size = 4 + CHUNK_SIZE + 28;
    let mut reordered = blob[frame_size..frame_size * 2].to_vec();
    reordered.extend_from_slice(&blob[..frame_size]);
    reordered.extend_from_slice(&blob[frame_size * 2..]);
    assert!(matches!(
        framed_decrypt(&reordered, &key, "id", data.len() as i64),
        Err(Error::Authentication)
    ));
    assert!(matches!(
        framed_decrypt(&blob, &key, "id", data.len() as i64 - 1),
        Err(Error::Authentication)
    ));
    assert!(framed_decrypt(&blob, &key, "id", data.len() as i64).is_ok());

    let empty = framed_encrypt(&key, &[], "id");
    assert!(matches!(
        framed_decrypt(&empty, &key, "id", -1),
        Err(Error::Authentication)
    ));
    assert!(matches!(
        framed_decrypt(&[0, 1, 0, 1], &key, "id", 100),
        Err(Error::Authentication)
    ));
    assert!(matches!(
        framed_decrypt(&[0, 0, 0, 1, 1, 2], &key, "id", 100),
        Err(Error::Authentication)
    ));
    let mut trailing = empty.clone();
    trailing.push(9);
    assert!(matches!(
        framed_decrypt(&trailing, &key, "id", 0),
        Err(Error::Authentication)
    ));
}

#[test]
fn encrypt_and_decrypt_propagate_io_and_key_errors() {
    struct FailingReader {
        data: Vec<u8>,
        pos: usize,
    }
    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos >= self.data.len() {
                return Err(std::io::Error::other("read failed"));
            }
            let n = std::cmp::min(buf.len(), self.data.len() - self.pos);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }
    struct FailingWriter;
    impl Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("write failed"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let v = vault();
    let key = master();
    let mut reader = FailingReader {
        data: b"abc".to_vec(),
        pos: 0,
    };
    let mut out = Vec::new();
    assert!(matches!(
        v.encrypt(&mut out, &mut reader, &key, "id"),
        Err(Error::Io(_))
    ));
    let mut empty = Cursor::new(Vec::new());
    assert!(matches!(
        v.encrypt(&mut FailingWriter, &mut empty, &key, "id"),
        Err(Error::Io(_))
    ));
    assert!(v
        .encrypt(
            &mut Vec::new(),
            &mut Cursor::new(Vec::new()),
            &[1u8; 31],
            "id"
        )
        .is_err());
    assert!(v
        .decrypt(
            &mut Vec::new(),
            &mut Cursor::new(Vec::new()),
            &[1u8; 31],
            "id",
            100
        )
        .is_err());

    let blob = framed_encrypt(&key, b"plaintext", "id");
    assert!(matches!(
        v.decrypt(&mut FailingWriter, &mut Cursor::new(blob), &key, "id", 100),
        Err(Error::Io(_))
    ));
}

#[test]
fn envelopes_roundtrip_and_reject_invalid_forms() {
    let v = vault();
    for password in ["", "correct horse battery staple"] {
        let (key, envelope) = v.new_key("id", password).expect("new key");
        assert_eq!(envelope.version, 1);
        assert_eq!(key.len(), 32);
        assert_eq!(
            envelope.salt.len(),
            if password.is_empty() { 0 } else { 32 }
        );
        assert!(!envelope.wrapped.is_empty());
        let opened = v
            .open_key("id", password, envelope.clone())
            .expect("open key");
        assert_eq!(opened, key);
        if !password.is_empty() {
            assert!(matches!(
                v.open_key("id", "wrong", envelope.clone()),
                Err(Error::Authentication)
            ));
        }
        assert!(matches!(
            v.open_key("other", password, envelope),
            Err(Error::Authentication)
        ));
    }
}

#[test]
fn open_key_rejects_bad_version_salt_wrapped_and_length() {
    let v = vault();
    let (_, valid) = v.new_key("id", "").expect("new key");

    let mut wrong_version = valid.clone();
    wrong_version.version = 2;
    assert!(matches!(
        v.open_key("id", "", wrong_version),
        Err(Error::Authentication)
    ));

    for salt_len in [1usize, 31, 33] {
        let mut bad_salt = valid.clone();
        bad_salt.salt = vec![0u8; salt_len];
        assert!(matches!(
            v.open_key("id", "pw", bad_salt),
            Err(Error::Authentication)
        ));
    }

    let mut tampered = valid.clone();
    tampered.wrapped[0] ^= 1;
    assert!(matches!(
        v.open_key("id", "", tampered),
        Err(Error::Authentication)
    ));

    let short_key = Envelope {
        version: 1,
        salt: Vec::new(),
        wrapped: seal_raw(&master(), &[7u8; 31], b"sendly/key/v1/id"),
    };
    assert!(matches!(
        v.open_key("id", "", short_key),
        Err(Error::Authentication)
    ));
    assert!(matches!(
        v.open_key("id", "", Envelope::default()),
        Err(Error::Authentication)
    ));
}

#[test]
fn tokens_roundtrip_and_reject_bad_forms() {
    let v = vault();
    let token = v.seal_token(b"key").expect("seal");
    assert_eq!(v.open_token(&token).expect("open"), b"key");

    let mut tampered = token.clone().into_bytes();
    tampered[0] = if tampered[0] == b'A' { b'B' } else { b'A' };
    let tampered = String::from_utf8(tampered).expect("utf8");
    assert!(matches!(
        v.open_token(&tampered),
        Err(Error::Authentication)
    ));
    assert!(matches!(
        v.open_token(&"A".repeat(2049)),
        Err(Error::Authentication)
    ));
    assert!(matches!(v.open_token("***"), Err(Error::Authentication)));
    assert!(matches!(v.open_token(""), Err(Error::Authentication)));

    let other = Vault::new(&[9u8; 32]).expect("other vault");
    assert!(matches!(
        other.open_token(&token),
        Err(Error::Authentication)
    ));
    let empty = v.seal_token(b"").expect("seal empty");
    assert_eq!(v.open_token(&empty).expect("open empty"), b"");
}
