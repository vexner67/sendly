use base64::Engine as _;
use sendly_backend::config::*;
use sendly_backend::Result;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

fn load(pairs: &[(&str, &str)]) -> Result<Config> {
    let map: HashMap<&str, &str> = pairs.iter().copied().collect();
    Config::from_lookup(|key| map.get(key).copied().unwrap_or("").to_string())
}

fn master_key_bytes() -> Vec<u8> {
    (0u8..32).collect()
}

fn master_key_base64() -> String {
    base64::engine::general_purpose::STANDARD.encode(master_key_bytes())
}

#[test]
fn defaults_and_environment_loading() {
    let defaults = load(&[]).expect("defaults");
    assert_eq!(defaults.addr, "127.0.0.1:8080");
    assert_eq!(defaults.public_url.base_url, "http://localhost:8080");
    assert_eq!(defaults.public_url.origin, "http://localhost:8080");
    assert!(!defaults.public_url.is_secure());
    assert_eq!(defaults.data_dir, "data");
    assert!(defaults.master_key.is_none());
    assert_eq!(defaults.quota, 10_737_418_240);
    assert_eq!(defaults.max_files, 10_000);
    assert!(defaults.trusted_proxies.is_empty());
    assert_eq!(defaults.app.max_size, 104_857_600);
    assert_eq!(defaults.app.concurrency, 4);
    assert_eq!(defaults.app.max_ttl, Duration::from_secs(14 * 24 * 3600));
    assert_eq!(defaults.app.default_ttl, Duration::from_secs(24 * 3600));
    assert_eq!(defaults.app.token_ttl, Duration::from_secs(5 * 60));

    let empty_strings = load(&[
        ("SENDLY_ADDR", ""),
        ("SENDLY_PUBLIC_URL", ""),
        ("SENDLY_DATA_DIR", ""),
        ("SENDLY_MASTER_KEY", ""),
        ("SENDLY_MAX_FILE_BYTES", ""),
        ("SENDLY_QUOTA_BYTES", ""),
        ("SENDLY_MAX_FILES", ""),
        ("SENDLY_CONCURRENCY", ""),
    ])
    .expect("empty strings use defaults");
    assert_eq!(empty_strings.addr, defaults.addr);
    assert!(empty_strings.master_key.is_none());

    let custom = load(&[
        ("SENDLY_ADDR", "0.0.0.0:9000"),
        ("SENDLY_PUBLIC_URL", "https://files.example.test/"),
        ("SENDLY_DATA_DIR", "/var/lib/sendly"),
        ("SENDLY_MASTER_KEY", &master_key_base64()),
        ("SENDLY_MAX_FILE_BYTES", "1048576"),
        ("SENDLY_QUOTA_BYTES", "2097152"),
        ("SENDLY_MAX_FILES", "25"),
        ("SENDLY_CONCURRENCY", "8"),
        ("SENDLY_TRUSTED_PROXIES", "10.0.0.1"),
    ])
    .expect("custom config");
    assert_eq!(custom.addr, "0.0.0.0:9000");
    assert_eq!(custom.public_url.base_url, "https://files.example.test");
    assert_eq!(custom.public_url.origin, "https://files.example.test");
    assert!(custom.public_url.is_secure());
    assert_eq!(custom.data_dir, "/var/lib/sendly");
    assert_eq!(
        custom.master_key.as_deref().map(|key| key.as_slice()),
        Some(master_key_bytes().as_slice())
    );
    assert_eq!(custom.quota, 2_097_152);
    assert_eq!(custom.max_files, 25);
    assert_eq!(custom.app.max_size, 1_048_576);
    assert_eq!(custom.app.concurrency, 8);
    assert_eq!(custom.trusted_proxies.len(), 1);
}

#[test]
fn master_key_validation() {
    let wrong_length = base64::engine::general_purpose::STANDARD.encode([0u8; 31]);
    let too_long = base64::engine::general_purpose::STANDARD.encode([0u8; 33]);
    for value in ["!!!".to_string(), wrong_length, too_long] {
        let error = load(&[("SENDLY_MASTER_KEY", &value)]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "SENDLY_MASTER_KEY must be a base64-encoded 32-byte legacy secret"
        );
    }
}

#[test]
fn numeric_bounds_are_enforced() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "SENDLY_MAX_FILE_BYTES",
            &["-1", "bogus", "0", "1073741825"],
            &["1", "1073741824"],
        ),
        (
            "SENDLY_QUOTA_BYTES",
            &["-1", "bogus", "0", "1125899906842625"],
            &["1", "1125899906842624"],
        ),
        (
            "SENDLY_MAX_FILES",
            &["0", "-5", "1000001", "x"],
            &["1", "1000000"],
        ),
        (
            "SENDLY_CONCURRENCY",
            &["0", "-1", "33", "1.5"],
            &["1", "32"],
        ),
    ];
    for (key, invalid, valid) in cases {
        for value in *invalid {
            let error = load(&[(key, value)]).unwrap_err();
            assert!(error.to_string().contains(key), "expected {key} in {error}");
        }
        for value in *valid {
            let mut pairs = vec![(*key, *value)];
            if *key == "SENDLY_QUOTA_BYTES" {
                pairs.push(("SENDLY_MAX_FILE_BYTES", "1"));
            }
            load(&pairs).unwrap_or_else(|err| {
                panic!("valid {key}={value} rejected: {err}");
            });
        }
    }
    let too_small_quota = load(&[
        ("SENDLY_MAX_FILE_BYTES", "100"),
        ("SENDLY_QUOTA_BYTES", "99"),
    ])
    .unwrap_err();
    assert_eq!(
        too_small_quota.to_string(),
        "quota must be at least maximum file size"
    );
    load(&[
        ("SENDLY_MAX_FILE_BYTES", "100"),
        ("SENDLY_QUOTA_BYTES", "100"),
    ])
    .expect("equal quota allowed");
}

#[test]
fn trusted_proxy_parsing() {
    let cfg = load(&[("SENDLY_TRUSTED_PROXIES", "   ,  ")]).expect("blank list");
    assert!(cfg.trusted_proxies.is_empty());

    let cfg = load(&[(
        "SENDLY_TRUSTED_PROXIES",
        " 127.0.0.1, 172.18.0.0/16, ::1, ::ffff:192.0.2.1/128, 2001:db8::/32 , ",
    )])
    .expect("trusted proxies");
    let displays: Vec<String> = cfg
        .trusted_proxies
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        displays,
        vec![
            "127.0.0.1/32",
            "172.18.0.0/16",
            "::1/128",
            "192.0.2.1/32",
            "2001:db8::/32",
        ]
    );

    let masked = load(&[("SENDLY_TRUSTED_PROXIES", "172.18.9.9/16")]).expect("masked prefix");
    assert_eq!(
        masked.trusted_proxies[0],
        IpPrefix::V4 {
            network: Ipv4Addr::new(172, 18, 0, 0),
            bits: 16
        }
    );
    let bare_mapped =
        load(&[("SENDLY_TRUSTED_PROXIES", "::ffff:192.0.2.5")]).expect("bare mapped address");
    assert_eq!(
        bare_mapped.trusted_proxies[0],
        IpPrefix::V4 {
            network: Ipv4Addr::new(192, 0, 2, 5),
            bits: 32
        }
    );
    let mapped_96 = load(&[("SENDLY_TRUSTED_PROXIES", "::ffff:192.0.2.5/96")]).expect("mapped /96");
    assert_eq!(
        mapped_96.trusted_proxies[0],
        IpPrefix::V4 {
            network: Ipv4Addr::new(0, 0, 0, 0),
            bits: 0
        }
    );
    let mapped_wide =
        load(&[("SENDLY_TRUSTED_PROXIES", "::ffff:192.0.2.5/90")]).expect("mapped /90");
    assert!(matches!(
        mapped_wide.trusted_proxies[0],
        IpPrefix::V6 { bits: 90, .. }
    ));
    let mapped_95 = load(&[("SENDLY_TRUSTED_PROXIES", "::ffff:192.0.2.5/95")]).expect("mapped /95");
    assert!(matches!(
        mapped_95.trusted_proxies[0],
        IpPrefix::V6 { bits: 95, .. }
    ));
    let all_v6 = load(&[("SENDLY_TRUSTED_PROXIES", "::/0")]).expect("all ipv6");
    assert_eq!(
        all_v6.trusted_proxies[0],
        IpPrefix::V6 {
            network: Ipv6Addr::UNSPECIFIED,
            bits: 0
        }
    );

    for invalid in [
        "not-an-address",
        "10.0.0.0/33",
        "10.0.0.1, bad",
        "10.0.0.0/-1",
        "10.0.0.0/",
        "10.0.0.0/8/8",
        "2001:db8::/129",
        "bad/24",
        "10.0.0.0/x",
    ] {
        let error = load(&[("SENDLY_TRUSTED_PROXIES", invalid)]).unwrap_err();
        assert!(
            error.to_string().contains("SENDLY_TRUSTED_PROXIES"),
            "unexpected error {error}"
        );
    }
}

#[test]
fn ip_prefix_contains_and_display() {
    let v4 = IpPrefix::V4 {
        network: Ipv4Addr::new(172, 18, 0, 0),
        bits: 16,
    };
    assert_eq!(v4.to_string(), "172.18.0.0/16");
    assert!(v4.contains(IpAddr::V4(Ipv4Addr::new(172, 18, 5, 4))));
    assert!(!v4.contains(IpAddr::V4(Ipv4Addr::new(172, 19, 0, 1))));
    assert!(!v4.contains(IpAddr::V6("::1".parse().expect("addr"))));
    assert!(v4.contains(IpAddr::V4(Ipv4Addr::new(172, 18, 0, 0))));

    let v6 = IpPrefix::V6 {
        network: "2001:db8::".parse::<Ipv6Addr>().expect("addr"),
        bits: 32,
    };
    assert_eq!(v6.to_string(), "2001:db8::/32");
    assert!(v6.contains(IpAddr::V6("2001:db8::1".parse().expect("addr"))));
    assert!(!v6.contains(IpAddr::V6("2001:db9::1".parse().expect("addr"))));
    assert!(!v6.contains(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));

    let mapped_v6 = IpPrefix::V6 {
        network: "::ffff:c000:0".parse::<Ipv6Addr>().expect("addr"),
        bits: 95,
    };
    assert_eq!(mapped_v6.to_string(), "::ffff:192.0.0.0/95");
    let mapped_v4 = IpPrefix::V4 {
        network: Ipv4Addr::new(192, 0, 2, 1),
        bits: 32,
    };
    assert_eq!(mapped_v4.to_string(), "192.0.2.1/32");
}

#[test]
fn public_url_validation() {
    let valid = [
        (
            "http://localhost:8080",
            "http://localhost:8080",
            "http://localhost:8080",
            false,
        ),
        (
            "http://localhost:8080/",
            "http://localhost:8080",
            "http://localhost:8080",
            false,
        ),
        (
            "http://127.0.0.1:9000",
            "http://127.0.0.1:9000",
            "http://127.0.0.1:9000",
            false,
        ),
        (
            "http://127.0.0.1",
            "http://127.0.0.1",
            "http://127.0.0.1",
            false,
        ),
        (
            "http://[::1]:8080",
            "http://[::1]:8080",
            "http://[::1]:8080",
            false,
        ),
        ("http://[::1]", "http://[::1]", "http://[::1]", false),
        (
            "https://[::1]:8443/",
            "https://[::1]:8443",
            "https://[::1]:8443",
            true,
        ),
        (
            "https://example.com",
            "https://example.com",
            "https://example.com",
            true,
        ),
        (
            "https://example.com/",
            "https://example.com",
            "https://example.com",
            true,
        ),
        (
            "https://example.com:8443/",
            "https://example.com:8443",
            "https://example.com:8443",
            true,
        ),
        (
            "HTTPS://Example.com/",
            "HTTPS://Example.com",
            "https://Example.com",
            true,
        ),
    ];
    for (raw, base, origin, secure) in valid {
        let cfg = load(&[("SENDLY_PUBLIC_URL", raw)])
            .unwrap_or_else(|err| panic!("rejected {raw}: {err}"));
        assert_eq!(cfg.public_url.base_url, base, "base for {raw}");
        assert_eq!(cfg.public_url.origin, origin, "origin for {raw}");
        assert_eq!(cfg.public_url.is_secure(), secure, "secure for {raw}");
    }

    let absolute_error = "PUBLIC_URL must be an absolute HTTP(S) origin";
    for raw in [
        "not a url",
        "ftp://example.com",
        "http://",
        "http://user@example.com",
        "http://example.com?x=1",
        "http://example.com#fragment",
        "http://example.com/path",
        "https://example.com//",
        "http://localhost:bad",
        "//localhost:8080",
        "http://localhost:8080?",
        "https://bad host",
        "https://host:",
        "https://[::1",
        "https://[::1]x",
        "https://[bad]",
        "https://host:123x",
        "https://[::1]:bad",
    ] {
        let error = load(&[("SENDLY_PUBLIC_URL", raw)]).unwrap_err();
        assert_eq!(error.to_string(), absolute_error, "for {raw}");
    }
    for raw in ["http://example.com", "http://example.com:80"] {
        let error = load(&[("SENDLY_PUBLIC_URL", raw)]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "PUBLIC_URL requires HTTPS outside localhost"
        );
    }
    for raw in ["http://LOCALHOST:8080", "http://[::2]:8080"] {
        let error = load(&[("SENDLY_PUBLIC_URL", raw)]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "PUBLIC_URL requires HTTPS outside localhost"
        );
    }
}

#[test]
fn load_reads_process_environment() {
    std::env::set_var("SENDLY_ADDR", "127.0.0.1:18080");
    std::env::set_var("SENDLY_DATA_DIR", "env-data");
    std::env::set_var("SENDLY_MAX_FILES", "7");
    let cfg = Config::load().expect("env load");
    std::env::remove_var("SENDLY_ADDR");
    std::env::remove_var("SENDLY_DATA_DIR");
    std::env::remove_var("SENDLY_MAX_FILES");
    assert_eq!(cfg.addr, "127.0.0.1:18080");
    assert_eq!(cfg.data_dir, "env-data");
    assert_eq!(cfg.max_files, 7);
}
