mod common;

use common::{
    decode_standard, deterministic_rng, encode_url_safe, encrypt_fixture_plaintext, fixtures,
    plaintext_with_metadata,
};
use sendly_web::crypto::{
    decrypt_file, encrypt_file, encrypt_files, encrypt_files_with_rng, is_forbidden_name_char,
    parse_link, valid_file_name, CryptoError, Decrypted, InputFile, Link, CIPHERTEXT_OVERHEAD,
    ENCRYPTION, MAGIC, MAX_FILES, MAX_METADATA_SIZE, MAX_TOTAL_SIZE,
};

const FIXTURE_IV: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const FIXTURE_KEY: [u8; 32] = [7; 32];

fn key_fragment(key: &[u8; 32]) -> String {
    format!("#v=1&k={}", encode_url_safe(key))
}

fn single_file(name: &str, bytes: &[u8]) -> InputFile {
    InputFile {
        name: name.to_string(),
        bytes: bytes.to_vec(),
    }
}

#[test]
fn error_codes_and_display() {
    let cases = [
        (CryptoError::InvalidInput, "invalid_input"),
        (CryptoError::FileTooLarge, "file_too_large"),
        (CryptoError::InvalidLink, "invalid_link"),
        (CryptoError::AccessDenied, "access_denied"),
        (CryptoError::DecryptionFailed, "decryption_failed"),
        (CryptoError::CryptoUnavailable, "crypto_unavailable"),
    ];
    for (error, code) in cases {
        assert_eq!(error.code(), code);
        assert_eq!(error.to_string(), code);
        let _: &dyn std::error::Error = &error;
    }
    assert_eq!(ENCRYPTION, "e2ee_aes_256_gcm_v1");
    assert_eq!(MAX_FILES, 10);
    assert_eq!(MAX_TOTAL_SIZE, 100 * 1024 * 1024);
    assert_eq!(CIPHERTEXT_OVERHEAD, 16384);
    assert_eq!(MAGIC, b"SDENC001");
}

#[test]
fn file_name_rules() {
    assert!(valid_file_name("секретный-файл.txt"));
    assert!(valid_file_name("a"));
    assert!(valid_file_name(&"a".repeat(240)));
    assert!(valid_file_name("\""));
    assert!(!valid_file_name(""));
    assert!(!valid_file_name("."));
    assert!(!valid_file_name(".."));
    assert!(!valid_file_name(" leading"));
    assert!(!valid_file_name("trailing "));
    assert!(!valid_file_name("a/b"));
    assert!(!valid_file_name("a\\b"));
    assert!(!valid_file_name("a:b"));
    assert!(!valid_file_name(&"я".repeat(121)));
    assert!(valid_file_name(&"я".repeat(120)));

    let forbidden = [
        '\u{0000}',
        '\u{001f}',
        '\u{007f}',
        '\u{0080}',
        '\u{009f}',
        '\u{00AD}',
        '\u{0600}',
        '\u{0605}',
        '\u{061C}',
        '\u{06DD}',
        '\u{070F}',
        '\u{0890}',
        '\u{0891}',
        '\u{08E2}',
        '\u{180E}',
        '\u{200B}',
        '\u{200F}',
        '\u{202A}',
        '\u{202E}',
        '\u{2060}',
        '\u{2064}',
        '\u{2066}',
        '\u{206F}',
        '\u{FEFF}',
        '\u{FFF9}',
        '\u{FFFB}',
        '\u{110BD}',
        '\u{110CD}',
        '\u{13430}',
        '\u{1343F}',
        '\u{1BCA0}',
        '\u{1BCA3}',
        '\u{1D173}',
        '\u{1D17A}',
        '\u{E0001}',
        '\u{E0020}',
        '\u{E007F}',
    ];
    for character in forbidden {
        assert!(
            is_forbidden_name_char(character),
            "U+{:X}",
            character as u32
        );
    }
    for character in ['a', 'Z', '0', 'я', '中', '😀', ' ', '.', '-'] {
        assert!(!is_forbidden_name_char(character));
    }
    assert_eq!(
        sendly_web::validation::valid_file_name("ok"),
        valid_file_name("ok")
    );
}

#[test]
fn parse_link_accepts_canonical_links() {
    let data = fixtures();
    let unprotected = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    let protected = data["protectedSingle"]["fragment"].as_str().unwrap();

    let link = parse_link(unprotected).unwrap();
    assert!(!link.protected);
    assert_eq!(link.bytes.len(), 32);
    assert_eq!(
        parse_link(unprotected.trim_start_matches('#')).unwrap(),
        link
    );

    let link = parse_link(protected).unwrap();
    assert!(link.protected);
    assert_eq!(link.bytes.len(), 76);

    let swapped = format!("#p={}&v=1", protected.trim_start_matches("#v=1&p="));
    assert_eq!(parse_link(&swapped).unwrap(), link);
    let mut link = link;
    link.zeroize();
    assert!(link.bytes.is_empty());
    assert!(link.protected);
}

#[test]
fn parse_link_rejects_malformed_links() {
    let data = fixtures();
    let unprotected = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    let protected = data["protectedSingle"]["fragment"].as_str().unwrap();
    let key = &unprotected["#v=1&k=".len()..];
    let wrapped = &protected["#v=1&p=".len()..];

    let mut invalid_last = key.to_string();
    let last = invalid_last.pop().unwrap();
    let replacement = if last == 'B' { 'C' } else { 'B' };
    invalid_last.push(replacement);
    let non_canonical = format!("#v=1&k={invalid_last}");

    let mut bad_chars = key.to_string();
    bad_chars.replace_range(..1, "*");

    let encoded_short_key = encode_url_safe(&[0u8; 31]);
    let encoded_long_key = encode_url_safe(&[0u8; 33]);
    let padded = format!("{key}=");
    let special_key = encode_url_safe(&[0xfb; 32]);
    assert!(special_key.contains('-') && special_key.contains('_'));
    let standard_plus = special_key.replace('-', "+");
    let standard_slash = special_key.replace('_', "/");
    let wrong_wrapped_len = encode_url_safe(&[0u8; 75]);
    let long_wrapped = encode_url_safe(&[0u8; 77]);
    let data_url_key = format!("data:{key}");

    let cases = [
        String::new(),
        "#".to_string(),
        "v=1".to_string(),
        "k=".to_string(),
        format!("#v=2&k={key}"),
        format!("#k={key}"),
        format!("#p={wrapped}"),
        String::from("#v=1"),
        format!("#v=1&v=1"),
        format!("#v=1&k=x"),
        format!("#v=1&p=x"),
        format!("#v=1&k={key}&extra=y"),
        format!("#v=1&k={key}&p={wrapped}"),
        format!("#v=1&k={key}&k={key}"),
        format!("#v=1&p={wrapped}&p={wrapped}"),
        non_canonical,
        format!("#v=1&k={bad_chars}"),
        format!("#v=1&k={encoded_short_key}"),
        format!("#v=1&k={encoded_long_key}"),
        format!("#v=1&k={padded}"),
        format!("#v=1&k={standard_plus}"),
        format!("#v=1&k={standard_slash}"),
        format!("#v=1&p={wrong_wrapped_len}"),
        format!("#v=1&p={long_wrapped}"),
        format!("#v=1&k={key}#"),
        format!("#v=1&k={key} "),
        format!("#v=1&k={key}&\u{0430}"),
        format!("#v=1&k={data_url_key}"),
        format!("#v=1=2&k={key}"),
    ];
    for value in cases {
        assert_eq!(
            parse_link(&value).unwrap_err(),
            CryptoError::InvalidLink,
            "fragment {value:?} should be rejected"
        );
    }
    let _ = (&data_url_key, &key[..]);
}

#[test]
fn encrypt_and_decrypt_unprotected_single() {
    let payload = b"secret binary\0file\n".repeat(100);
    let name = "секретный-файл.txt";
    let encrypted = encrypt_file(&payload, name, "", MAX_TOTAL_SIZE).unwrap();
    assert!(encrypted.fragment.starts_with("#v=1&k="));
    assert!(!encrypted.body.windows(payload.len()).any(|w| w == payload));
    assert!(!encrypted
        .body
        .windows(name.len())
        .any(|w| w == name.as_bytes()));
    let link = parse_link(&encrypted.fragment).unwrap();
    assert!(!link.protected);

    let decrypted = decrypt_file(&encrypted.body, &encrypted.fragment, "", MAX_TOTAL_SIZE).unwrap();
    match decrypted {
        Decrypted::Single {
            name: got,
            bytes,
            size,
        } => {
            assert_eq!(got, name);
            assert_eq!(bytes, payload);
            assert_eq!(size, payload.len());
        }
        Decrypted::Multiple { .. } => panic!("expected single"),
    }

    let second = encrypt_file(&payload, name, "", MAX_TOTAL_SIZE).unwrap();
    assert_ne!(second.fragment, encrypted.fragment);
}

#[test]
fn encrypt_and_decrypt_protected_single() {
    let payload = b"private payload";
    let name = "file.bin";
    let password = "пароль % 123";
    let encrypted = encrypt_file(payload, name, password, MAX_TOTAL_SIZE).unwrap();
    assert!(encrypted.fragment.starts_with("#v=1&p="));
    let link = parse_link(&encrypted.fragment).unwrap();
    assert!(link.protected);
    assert_eq!(link.bytes.len(), 76);
    assert!(!encrypted.body.windows(payload.len()).any(|w| w == payload));
    assert!(!encrypted
        .body
        .windows(password.len())
        .any(|w| w == password.as_bytes()));

    let decrypted = decrypt_file(
        &encrypted.body,
        &encrypted.fragment,
        password,
        MAX_TOTAL_SIZE,
    )
    .unwrap();
    match decrypted {
        Decrypted::Single {
            name: got,
            bytes,
            size,
        } => {
            assert_eq!(got, name);
            assert_eq!(bytes, payload);
            assert_eq!(size, payload.len());
        }
        Decrypted::Multiple { .. } => panic!("expected single"),
    }
    assert_eq!(
        decrypt_file(
            &encrypted.body,
            &encrypted.fragment,
            "wrong",
            MAX_TOTAL_SIZE
        )
        .unwrap_err(),
        CryptoError::AccessDenied
    );
    assert_eq!(
        decrypt_file(&encrypted.body, &encrypted.fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::AccessDenied
    );
    let long = "a".repeat(33);
    assert_eq!(
        decrypt_file(&encrypted.body, &encrypted.fragment, &long, MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::AccessDenied
    );
}

#[test]
fn encrypt_and_decrypt_multiple_files() {
    let files = vec![
        single_file("повтор.bin", &[0, 255, 1, 2]),
        single_file("пустой.txt", b""),
        single_file("повтор.bin", "второй файл\n".as_bytes()),
        single_file("файл-4.bin", &[9; 300]),
    ];
    let total: usize = files.iter().map(|f| f.bytes.len()).sum();
    let encrypted = encrypt_files(&files, "", total).unwrap();
    let decrypted = decrypt_file(&encrypted.body, &encrypted.fragment, "", total).unwrap();
    match decrypted {
        Decrypted::Multiple { files: got, size } => {
            assert_eq!(size, total);
            assert_eq!(got.len(), files.len());
            for (entry, original) in got.iter().zip(files.iter()) {
                assert_eq!(entry.name, original.name);
                assert_eq!(entry.bytes, original.bytes);
                assert_eq!(entry.size, original.bytes.len());
            }
        }
        Decrypted::Single { .. } => panic!("expected multiple"),
    }
    let mut wrong_max = total - 1;
    assert_eq!(
        encrypt_files(&files, "", wrong_max).unwrap_err(),
        CryptoError::FileTooLarge
    );
    wrong_max = total;
    assert!(encrypt_files(&files, "", wrong_max).is_ok());
}

#[test]
fn ten_files_with_escaped_names_fit_metadata_limit() {
    let files: Vec<InputFile> = (0..MAX_FILES)
        .map(|_| single_file(&"\"".repeat(240), b""))
        .collect();
    let encrypted = encrypt_files(&files, "", MAX_TOTAL_SIZE).unwrap();
    let decrypted = decrypt_file(&encrypted.body, &encrypted.fragment, "", MAX_TOTAL_SIZE).unwrap();
    match decrypted {
        Decrypted::Multiple { files: got, size } => {
            assert_eq!(got.len(), MAX_FILES);
            assert_eq!(got[0].name, "\"".repeat(240));
            assert_eq!(size, 0);
        }
        Decrypted::Single { .. } => panic!("expected multiple"),
    }
}

#[test]
fn encryption_validates_files_limits_password_and_metadata() {
    assert_eq!(
        encrypt_files(&[], "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::InvalidInput
    );
    let many = vec![single_file("x", b"x"); MAX_FILES + 1];
    assert_eq!(
        encrypt_files(&many, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::InvalidInput
    );
    for bad_name in ["", ".", "..", " bad", "a/b", "a\\b", "a:b", "a\nb"] {
        let files = [single_file(bad_name, b"")];
        assert_eq!(
            encrypt_files(&files, "", MAX_TOTAL_SIZE).unwrap_err(),
            CryptoError::InvalidInput,
            "name {bad_name:?}"
        );
    }
    let long_name = "a".repeat(241);
    assert_eq!(
        encrypt_files(&[single_file(&long_name, b"")], "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::InvalidInput
    );
    let huge = [single_file("a", &[]), single_file("b", &[0; 2])];
    assert_eq!(
        encrypt_files(&huge, "", 1).unwrap_err(),
        CryptoError::FileTooLarge
    );
    let too_long_password = "a".repeat(33);
    assert_eq!(
        encrypt_files(&[single_file("a", b"")], &too_long_password, MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::InvalidInput
    );
    let ok_password = "я".repeat(32);
    assert!(encrypt_files(&[single_file("a", b"")], &ok_password, MAX_TOTAL_SIZE).is_ok());
    let encrypted = encrypt_files(&[single_file("a", b"")], "", MAX_TOTAL_SIZE).unwrap();
    assert_eq!(
        decrypt_file(&encrypted.body, "#v=1&k=bad", "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::InvalidLink
    );
}

#[test]
fn rng_failure_maps_to_crypto_unavailable() {
    let files = [single_file("a", b"x")];
    let error = encrypt_files_with_rng(&files, "", MAX_TOTAL_SIZE, |_| Err(())).unwrap_err();
    assert_eq!(error, CryptoError::CryptoUnavailable);
    let protected =
        encrypt_files_with_rng(&files, "password", MAX_TOTAL_SIZE, |_| Err(())).unwrap_err();
    assert_eq!(protected, CryptoError::CryptoUnavailable);
}

#[test]
fn fixture_decryption_is_byte_compatible() {
    let data = fixtures();

    let name = data["unprotectedSingle"]["name"].as_str().unwrap();
    let plaintext = decode_standard(data["unprotectedSingle"]["plaintext"].as_str().unwrap());
    for key in ["unprotectedSingle", "protectedSingle"] {
        let fragment = data[key]["fragment"].as_str().unwrap();
        let body = decode_standard(data[key]["body"].as_str().unwrap());
        let password = data[key]["password"].as_str().unwrap_or("");
        match decrypt_file(&body, fragment, password, MAX_TOTAL_SIZE).unwrap() {
            Decrypted::Single {
                name: got,
                bytes,
                size,
            } => {
                assert_eq!(got, name);
                assert_eq!(bytes, plaintext);
                assert_eq!(size, plaintext.len());
            }
            Decrypted::Multiple { .. } => panic!("expected single"),
        }
    }

    let multi_fragment = data["multiUnprotected"]["fragment"].as_str().unwrap();
    let multi_body = decode_standard(data["multiUnprotected"]["body"].as_str().unwrap());
    match decrypt_file(&multi_body, multi_fragment, "", MAX_TOTAL_SIZE).unwrap() {
        Decrypted::Multiple { files, size } => {
            let expected = data["multiUnprotected"]["files"].as_array().unwrap();
            assert_eq!(files.len(), expected.len());
            let mut total = 0;
            for (got, want) in files.iter().zip(expected) {
                let bytes = decode_standard(want["bytes"].as_str().unwrap());
                assert_eq!(got.name, want["name"].as_str().unwrap());
                assert_eq!(got.bytes, bytes);
                assert_eq!(got.size, bytes.len());
                total += bytes.len();
            }
            assert_eq!(size, total);
        }
        Decrypted::Single { .. } => panic!("expected multiple"),
    }
}

#[test]
fn fixture_reencryption_matches_exact_bytes() {
    let data = fixtures();

    let name = data["unprotectedSingle"]["name"].as_str().unwrap();
    let plaintext = decode_standard(data["unprotectedSingle"]["plaintext"].as_str().unwrap());
    let files = [single_file(name, &plaintext)];
    let encrypted =
        encrypt_files_with_rng(&files, "", MAX_TOTAL_SIZE, deterministic_rng(11)).unwrap();
    assert_eq!(
        encrypted.fragment,
        data["unprotectedSingle"]["fragment"].as_str().unwrap()
    );
    assert_eq!(
        encrypted.body,
        decode_standard(data["unprotectedSingle"]["body"].as_str().unwrap())
    );

    let password = data["protectedSingle"]["password"].as_str().unwrap();
    let encrypted =
        encrypt_files_with_rng(&files, password, MAX_TOTAL_SIZE, deterministic_rng(22)).unwrap();
    assert_eq!(
        encrypted.fragment,
        data["protectedSingle"]["fragment"].as_str().unwrap()
    );
    assert_eq!(
        encrypted.body,
        decode_standard(data["protectedSingle"]["body"].as_str().unwrap())
    );

    let multi: Vec<InputFile> = data["multiUnprotected"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            single_file(
                entry["name"].as_str().unwrap(),
                &decode_standard(entry["bytes"].as_str().unwrap()),
            )
        })
        .collect();
    let encrypted =
        encrypt_files_with_rng(&multi, "", MAX_TOTAL_SIZE, deterministic_rng(33)).unwrap();
    assert_eq!(
        encrypted.fragment,
        data["multiUnprotected"]["fragment"].as_str().unwrap()
    );
    assert_eq!(
        encrypted.body,
        decode_standard(data["multiUnprotected"]["body"].as_str().unwrap())
    );

    let encrypted = encrypt_file(&[], "x", "", MAX_TOTAL_SIZE).unwrap();
    assert!(decrypt_file(&encrypted.body, &encrypted.fragment, "", MAX_TOTAL_SIZE).is_ok());
}

#[test]
fn decrypt_rejects_tampering_and_size_violations() {
    let data = fixtures();
    let fragment = data["protectedSingle"]["fragment"].as_str().unwrap();
    let password = data["protectedSingle"]["password"].as_str().unwrap();
    let body = decode_standard(data["protectedSingle"]["body"].as_str().unwrap());

    let mut tampered_protected = body.clone();
    let last = tampered_protected.len() - 1;
    tampered_protected[last] ^= 1;
    assert_eq!(
        decrypt_file(&tampered_protected, fragment, password, MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );

    let mut link_bytes = parse_link(fragment).unwrap().bytes;
    for index in [0, 16, 28, link_bytes.len() - 1] {
        let mut tampered_link = link_bytes.clone();
        tampered_link[index] ^= 1;
        let tampered_fragment = format!("#v=1&p={}", encode_url_safe(&tampered_link));
        assert_eq!(
            decrypt_file(&body, &tampered_fragment, password, MAX_TOTAL_SIZE).unwrap_err(),
            CryptoError::AccessDenied,
            "link tamper at {index}"
        );
    }
    link_bytes[0] ^= 1;
    let _ = link_bytes;

    let unprotected_fragment = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    let unprotected_body = decode_standard(data["unprotectedSingle"]["body"].as_str().unwrap());
    for index in [
        0,
        7,
        8,
        19,
        20,
        unprotected_body.len() / 2,
        unprotected_body.len() - 1,
    ] {
        let mut tampered = unprotected_body.clone();
        tampered[index] ^= 1;
        assert_eq!(
            decrypt_file(&tampered, unprotected_fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
            CryptoError::DecryptionFailed,
            "tamper at {index}"
        );
    }
    assert_eq!(
        decrypt_file(
            &unprotected_body[..unprotected_body.len() - 1],
            unprotected_fragment,
            "",
            MAX_TOTAL_SIZE
        )
        .unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let mut appended = unprotected_body.clone();
    appended.push(1);
    assert_eq!(
        decrypt_file(&appended, unprotected_fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    assert_eq!(
        decrypt_file(&unprotected_body[..40], unprotected_fragment, "", 0).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    assert_eq!(
        decrypt_file(&unprotected_body, unprotected_fragment, "", 1).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let mut oversized = unprotected_body.clone();
    oversized.extend(std::iter::repeat(0).take(CIPHERTEXT_OVERHEAD));
    assert_eq!(
        decrypt_file(&oversized, unprotected_fragment, "", 0).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    assert_eq!(
        decrypt_file(&[], unprotected_fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let mut short_body = vec![0u8; 39];
    short_body[..8].copy_from_slice(MAGIC);
    assert_eq!(
        decrypt_file(&short_body, unprotected_fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let other = encrypt_file(b"x", "x", "", MAX_TOTAL_SIZE).unwrap();
    assert_eq!(
        decrypt_file(&unprotected_body, &other.fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let mut wrong_magic = unprotected_body.clone();
    wrong_magic[0] ^= 1;
    assert_eq!(
        decrypt_file(&wrong_magic, unprotected_fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
}

#[test]
fn decrypt_rejects_malformed_authenticated_manifests() {
    let fragment = key_fragment(&FIXTURE_KEY);
    let malformed_metadata: Vec<Vec<u8>> = vec![
        b"null".to_vec(),
        b"[]".to_vec(),
        b"{}".to_vec(),
        b"{\"files\":[]}".to_vec(),
        b"{\"files\":null}".to_vec(),
        b"{\"files\":{}}".to_vec(),
        b"{\"files\":[null]}".to_vec(),
        b"{\"files\":[{\"name\":\"x\"}]}".to_vec(),
        b"{\"files\":[{\"size\":0}]}".to_vec(),
        b"{\"files\":[{\"name\":1,\"size\":0}]}".to_vec(),
        b"{\"files\":[{\"name\":\"x\",\"size\":\"0\"}]}".to_vec(),
        b"{\"files\":[{\"name\":\"../bad\",\"size\":0}]}".to_vec(),
        b"{\"files\":[{\"name\":\"x\",\"size\":-1}]}".to_vec(),
        b"{\"files\":[{\"name\":\"x\",\"size\":0.5}]}".to_vec(),
        b"{\"files\":[{\"name\":\"x\",\"size\":0}]}".to_vec(), // size mismatch
        b"{\"name\":\"x\",\"size\":1}".to_vec(),               // size mismatch
        b"{\"name\":\"x\",\"size\":0}".to_vec(),               // trailing data mismatch
        serde_json::to_vec(&serde_json::json!({
            "files": vec![serde_json::json!({"name": "x", "size": 0}); MAX_FILES + 1]
        }))
        .unwrap(),
        b"{\"files\":[{\"name\":\"x\",\"size\":18446744073709551615}]}".to_vec(),
        b"{\"name\":\"x\",\"size\":0,\"extra\":".to_vec(),
        vec![0xff, 0xfe],
        Vec::new(),
    ];
    for metadata in malformed_metadata {
        let plaintext = if metadata == b"{\"name\":\"x\",\"size\":0}".to_vec() {
            plaintext_with_metadata(&metadata, b"trailing")
        } else if metadata == b"{\"files\":[{\"name\":\"x\",\"size\":0}]}".to_vec() {
            // Claimed size is zero, but one byte remains.
            plaintext_with_metadata(&metadata, b"x")
        } else if metadata.is_empty() {
            Vec::new()
        } else {
            plaintext_with_metadata(&metadata, b"")
        };
        let body = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &plaintext);
        assert_eq!(
            decrypt_file(&body, &fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
            CryptoError::DecryptionFailed,
            "metadata {:?}",
            String::from_utf8_lossy(&metadata)
        );
    }

    // Plaintext shorter than the 4-byte metadata length prefix.
    let too_short = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &[0, 0, 0]);
    assert_eq!(
        decrypt_file(&too_short, &fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );

    // Metadata length zero and beyond the plaintext bounds.
    let zero_length = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &[0, 0, 0, 0]);
    assert_eq!(
        decrypt_file(&zero_length, &fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let overlong_prefix =
        encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &[0, 0, 0, 20, b'{', b'}']);
    assert_eq!(
        decrypt_file(&overlong_prefix, &fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    let mut over_limit_metadata = Vec::new();
    over_limit_metadata.extend_from_slice(&((MAX_METADATA_SIZE + 1) as u32).to_be_bytes());
    over_limit_metadata.extend(std::iter::repeat(b' ').take(MAX_METADATA_SIZE + 1));
    let over_limit_body =
        encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &over_limit_metadata);
    assert_eq!(
        decrypt_file(&over_limit_body, &fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );

    // Metadata at the 8192-byte boundary is accepted; unknown fields are ignored.
    let base = b"{\"name\":\"x\",\"size\":0,\"pad\":\"";
    let suffix = b"\"}";
    let padding_len = MAX_METADATA_SIZE - base.len() - suffix.len();
    let mut metadata = Vec::new();
    metadata.extend_from_slice(base);
    metadata.extend(std::iter::repeat(b'a').take(padding_len));
    metadata.extend_from_slice(suffix);
    assert_eq!(metadata.len(), MAX_METADATA_SIZE);
    let plaintext = plaintext_with_metadata(&metadata, b"");
    let body = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &plaintext);
    match decrypt_file(&body, &fragment, "", MAX_TOTAL_SIZE).unwrap() {
        Decrypted::Single { name, size, .. } => {
            assert_eq!(name, "x");
            assert_eq!(size, 0);
        }
        Decrypted::Multiple { .. } => panic!("expected single"),
    }

    // A multi-file manifest may include unknown fields too.
    let metadata =
        br#"{"version":1,"files":[{"name":"a","size":1,"created":"x"},{"name":"b","size":1}]}"#;
    let plaintext = plaintext_with_metadata(metadata, b"yz");
    let body = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &plaintext);
    match decrypt_file(&body, &fragment, "", MAX_TOTAL_SIZE).unwrap() {
        Decrypted::Multiple { files, size } => {
            assert_eq!(files.len(), 2);
            assert_eq!(files[0].bytes, b"y");
            assert_eq!(files[1].bytes, b"z");
            assert_eq!(size, 2);
        }
        Decrypted::Single { .. } => panic!("expected multiple"),
    }

    // Multi-file total exceeding the requested max size is rejected.
    let metadata = br#"{"files":[{"name":"a","size":2},{"name":"b","size":2}]}"#;
    let plaintext = plaintext_with_metadata(metadata, b"abcd");
    let body = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &plaintext);
    assert_eq!(
        decrypt_file(&body, &fragment, "", 3).unwrap_err(),
        CryptoError::DecryptionFailed
    );
    assert!(decrypt_file(&body, &fragment, "", 4).is_ok());

    // Metadata length smaller than remaining plaintext, and declared data shorter than actual.
    let metadata = br#"{"name":"a","size":1}"#;
    let plaintext = plaintext_with_metadata(metadata, b"ab");
    let body = encrypt_fixture_plaintext(&FIXTURE_KEY, &FIXTURE_IV, &plaintext);
    assert_eq!(
        decrypt_file(&body, &fragment, "", MAX_TOTAL_SIZE).unwrap_err(),
        CryptoError::DecryptionFailed
    );
}

#[test]
fn link_drop_and_public_structs() {
    let data = fixtures();
    let fragment = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    let link = Link {
        protected: false,
        bytes: parse_link(fragment).unwrap().bytes,
    };
    assert_eq!(link.bytes.len(), 32);
}
