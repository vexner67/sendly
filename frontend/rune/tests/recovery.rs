mod common;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use common::{deterministic_rng, encode_url_safe, fixtures};
use pbkdf2::pbkdf2_hmac;
use sendly_web::crypto::{decrypt_file, Decrypted, MAX_TOTAL_SIZE};
use sendly_web::recovery::{
    code_id, create_recovery, create_recovery_with_rng, normalize_code, open_recovery,
    RecoveryError, ALPHABET,
};
use sha2::{Digest, Sha256};

fn craft_capsule(code: &str, password: &str, plaintext: &[u8]) -> String {
    let normalized = normalize_code(code).unwrap();
    let id = code_id(&normalized).unwrap();
    let salt = [1u8; 16];
    let iv = [2u8; 12];
    let mut salt_input = salt.to_vec();
    salt_input.extend_from_slice(format!("sendly/recovery/v1/{normalized}").as_bytes());
    let mut key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt_input, 600_000, &mut key);
    let cipher = Aes256Gcm::new(&key.into());
    let aad = format!("sendly/recovery/v1/{id}");
    let encrypted = cipher
        .encrypt(
            Nonce::from_slice(&iv),
            Payload {
                msg: plaintext,
                aad: aad.as_bytes(),
            },
        )
        .unwrap();
    let mut capsule_bytes = Vec::new();
    capsule_bytes.extend_from_slice(&salt);
    capsule_bytes.extend_from_slice(&iv);
    capsule_bytes.extend_from_slice(&encrypted);
    format!("1.{}", encode_url_safe(&capsule_bytes))
}

#[test]
fn recovery_error_codes_and_display() {
    for (error, code) in [
        (RecoveryError::InvalidCode, "invalid_code"),
        (RecoveryError::InvalidLink, "invalid_link"),
        (RecoveryError::RecoveryFailed, "recovery_failed"),
    ] {
        assert_eq!(error.code(), code);
        assert_eq!(error.to_string(), code);
        let _: &dyn std::error::Error = &error;
    }
    assert_eq!(ALPHABET, b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ");
}

#[test]
fn normalize_code_rules() {
    assert_eq!(normalize_code("abcde-fghjk").unwrap(), "ABCDEFGHJK");
    assert_eq!(normalize_code("9zrh9-zrh9z").unwrap(), "9ZRH9ZRH9Z");
    assert_eq!(normalize_code(" 9ZRH9 - ZRH9Z \n").unwrap(), "9ZRH9ZRH9Z");
    assert_eq!(
        normalize_code("\u{00A0}9ZRH9\u{2003}ZRH9Z\t").unwrap(),
        "9ZRH9ZRH9Z"
    );
    for invalid in [
        "",
        "12345-67890",
        "ABCDE",
        "ABCDEFGHJKX",
        "ABCDE/FGHJK",
        "АБВГД-ЕЖЗИК",
        "00000-00000",
        "abcde-fghji",
        "abcde-fghj0",
        "abcde-fghjo",
        "A".repeat(100).as_str(),
    ] {
        assert_eq!(
            normalize_code(invalid).unwrap_err(),
            RecoveryError::InvalidCode,
            "code {invalid:?}"
        );
    }
}

#[test]
fn code_id_matches_fixture_and_rejects_invalid() {
    let data = fixtures();
    let input = data["codeId"]["input"].as_str().unwrap();
    let expected = data["codeId"]["id"].as_str().unwrap();
    assert_eq!(code_id(input).unwrap(), expected);
    assert_eq!(code_id(&normalize_code(input).unwrap()).unwrap(), expected);
    assert_eq!(
        code_id("not a code").unwrap_err(),
        RecoveryError::InvalidCode
    );
    let digest = Sha256::digest("sendly/code/v1/ABCDEFGHJK".as_bytes());
    assert_eq!(expected, encode_url_safe(&digest[..24]));
}

#[test]
fn fixture_recovery_create_and_open_are_compatible() {
    let data = fixtures();
    let fragment = data["recovery"]["fragment"].as_str().unwrap();
    let password = data["recovery"]["password"].as_str().unwrap();

    let created = create_recovery_with_rng(fragment, password, deterministic_rng(44)).unwrap();
    assert_eq!(created.code, data["recovery"]["code"].as_str().unwrap());
    assert_eq!(created.id, data["recovery"]["id"].as_str().unwrap());
    assert_eq!(
        created.capsule,
        data["recovery"]["capsule"].as_str().unwrap()
    );
    assert_eq!(created.capsule.len(), 206);
    assert!(created.capsule.starts_with("1."));

    let variant = data["recovery"]["code"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .replace('-', " \t");
    let opened = open_recovery(&variant, password, &created.capsule).unwrap();
    assert_eq!(opened.id, created.id);
    assert_eq!(opened.fragment, fragment);

    let decrypted = decrypt_file(
        &common::decode_standard(data["protectedSingle"]["body"].as_str().unwrap()),
        fragment,
        password,
        MAX_TOTAL_SIZE,
    )
    .unwrap();
    match decrypted {
        Decrypted::Single { name, .. } => {
            assert_eq!(name, data["protectedSingle"]["name"].as_str().unwrap())
        }
        Decrypted::Multiple { .. } => panic!("expected single"),
    }
}

#[test]
fn random_recovery_roundtrip_and_validation() {
    let data = fixtures();
    let fragment = data["recovery"]["fragment"].as_str().unwrap();
    let password = data["recovery"]["password"].as_str().unwrap();

    let first = create_recovery(fragment, password).unwrap();
    let second = create_recovery(fragment, password).unwrap();
    assert_eq!(first.code.len(), 11);
    assert_eq!(&first.code[5..6], "-");
    for character in first.code.chars().filter(|c| *c != '-') {
        assert!(ALPHABET.contains(&(character as u8)));
    }
    assert_eq!(first.id.len(), 32);
    assert_eq!(first.id, code_id(&first.code).unwrap());
    assert_eq!(first.capsule.len(), 206);
    assert_ne!(first.capsule, second.capsule);
    let opened = open_recovery(&first.code, password, &first.capsule).unwrap();
    assert_eq!(opened.fragment, fragment);
    assert_eq!(opened.id, first.id);

    let unprotected = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    assert_eq!(
        create_recovery_with_rng(unprotected, password, deterministic_rng(1)).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    assert_eq!(
        create_recovery_with_rng("#v=1&p=bad", password, deterministic_rng(1)).unwrap_err(),
        RecoveryError::InvalidLink
    );
    assert_eq!(
        create_recovery_with_rng("", password, deterministic_rng(1)).unwrap_err(),
        RecoveryError::InvalidLink
    );
    assert_eq!(
        create_recovery_with_rng(fragment, "", deterministic_rng(1)).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    let too_long = "a".repeat(33);
    assert_eq!(
        create_recovery_with_rng(fragment, &too_long, deterministic_rng(1)).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    // Fragment without leading mark is not the canonical 109-byte protected form.
    assert_eq!(
        create_recovery_with_rng(
            fragment.trim_start_matches('#'),
            password,
            deterministic_rng(1)
        )
        .unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    assert_eq!(
        create_recovery_with_rng(fragment, password, |_| Err(())).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
}

#[test]
fn open_recovery_rejects_bad_codes_passwords_and_capsules() {
    let data = fixtures();
    let fragment = data["recovery"]["fragment"].as_str().unwrap();
    let code = data["recovery"]["code"].as_str().unwrap();
    let password = data["recovery"]["password"].as_str().unwrap();
    let capsule = data["recovery"]["capsule"].as_str().unwrap();

    assert_eq!(
        open_recovery("bad", password, capsule).unwrap_err(),
        RecoveryError::InvalidCode
    );
    assert_eq!(
        open_recovery(code, "wrong password", capsule).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    assert_eq!(
        open_recovery(code, "", capsule).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    let too_long = "a".repeat(33);
    assert_eq!(
        open_recovery(code, &too_long, capsule).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    assert_eq!(
        open_recovery("23456-789AB", password, capsule).unwrap_err(),
        RecoveryError::RecoveryFailed
    );

    let stored = URL_SAFE_NO_PAD.decode(&capsule[2..]).unwrap();
    assert_eq!(stored.len(), 153);
    let _hash = Sha256::digest(b"sendly/code/v1/ABCDEFGHJK");
    let _ = fragment;

    for index in [0, 16, 28, stored.len() - 1] {
        let mut damaged = stored.clone();
        damaged[index] ^= 1;
        let damaged_capsule = format!("1.{}", encode_url_safe(&damaged));
        assert_eq!(
            open_recovery(code, password, &damaged_capsule).unwrap_err(),
            RecoveryError::RecoveryFailed,
            "damage at {index}"
        );
    }

    for malformed in [
        String::new(),
        capsule[..capsule.len() - 1].to_string(),
        format!("{capsule}A"),
        capsule.replacen("1.", "2.", 1),
        format!("1.{}", "A".repeat(203)),
        format!("1.{}", "A".repeat(205)),
        format!("1.{}", "*".repeat(204)),
        format!("1.{}", encode_url_safe(&stored[..152])),
    ] {
        assert_eq!(
            open_recovery(code, password, &malformed).unwrap_err(),
            RecoveryError::RecoveryFailed,
            "capsule {malformed:?}"
        );
    }

    let unprotected = data["unprotectedSingle"]["fragment"].as_str().unwrap();
    let capsule_for_unprotected = craft_capsule(code, password, unprotected.as_bytes());
    assert_eq!(
        open_recovery(code, password, &capsule_for_unprotected).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    let invalid_link = "x".repeat(109);
    let capsule_for_invalid_link = craft_capsule(code, password, invalid_link.as_bytes());
    assert_eq!(
        open_recovery(code, password, &capsule_for_invalid_link).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    let capsule_for_bad_utf8 = craft_capsule(code, password, &[0xff; 109]);
    assert_eq!(
        open_recovery(code, password, &capsule_for_bad_utf8).unwrap_err(),
        RecoveryError::RecoveryFailed
    );
    let _ = fragment;
}
