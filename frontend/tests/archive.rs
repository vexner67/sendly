use sendly_web::archive::{archive_files, ArchiveEntry, ArchiveError};
use sendly_web::crypto::MAX_TOTAL_SIZE;
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

fn entry(name: &str, bytes: &[u8]) -> ArchiveEntry {
    ArchiveEntry {
        name: name.to_string(),
        bytes: bytes.to_vec(),
    }
}

fn python_zip(archive: &[u8]) -> Value {
    let script = r#"
import io, json, sys, zipfile
with zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read())) as archive:
    assert archive.testzip() is None
    print(json.dumps([
        {
            'name': item.filename,
            'bytes': list(archive.read(item)),
            'flag_bits': item.flag_bits,
            'compress_type': item.compress_type,
            'date_time': list(item.date_time),
        }
        for item in archive.infolist()
    ]))
"#;
    let mut child = Command::new("python3")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn python3");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(archive)
        .expect("write archive");
    let output = child.wait_with_output().expect("wait python3");
    assert!(
        output.status.success(),
        "python zipfile failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("valid zip json")
}

#[test]
fn zip_reader_verifies_crc_unicode_binary_empty_and_collisions() {
    let files = [
        entry("повтор.bin", b""),
        entry("повтор.bin", &[0, 255, 1, 2]),
        entry("повтор (2).bin", b"reserved"),
        entry("документ.txt", "привет\n".as_bytes()),
    ];
    let archive = archive_files(&files).unwrap();
    let entries = python_zip(&archive);
    let entries = entries.as_array().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|item| item["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec![
            "повтор.bin",
            "повтор (3).bin",
            "повтор (2).bin",
            "документ.txt"
        ]
    );
    for (item, original) in entries.iter().zip(files.iter()) {
        let bytes: Vec<u8> = item["bytes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_u64().unwrap() as u8)
            .collect();
        assert_eq!(bytes, original.bytes);
        assert_eq!(item["flag_bits"].as_u64().unwrap(), 0x0800);
        assert_eq!(item["compress_type"].as_u64().unwrap(), 0);
        assert_eq!(
            item["date_time"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap())
                .collect::<Vec<_>>(),
            vec![1980, 1, 1, 0, 0, 0]
        );
    }
}

fn archive_names(files: &[ArchiveEntry]) -> Vec<String> {
    let archive = archive_files(files).unwrap();
    let entries = python_zip(&archive);
    entries
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn collision_renaming_matches_legacy_rules() {
    assert_eq!(
        archive_names(&[entry("x", b"1"), entry("x", b"2"), entry("x", b"3")]),
        vec!["x", "x (2)", "x (3)"]
    );
    assert_eq!(
        archive_names(&[entry("a", b"1"), entry("a (2)", b"2"), entry("a", b"3")]),
        vec!["a", "a (2)", "a (3)"]
    );
    assert_eq!(
        archive_names(&[entry(".env", b"1"), entry(".env", b"2")]),
        vec![".env", ".env (2)"]
    );
    assert_eq!(
        archive_names(&[entry("a.tar.gz", b"1"), entry("a.tar.gz", b"2")]),
        vec!["a.tar.gz", "a.tar (2).gz"]
    );
    assert_eq!(
        archive_names(&[
            entry("dup.bin", b"1"),
            entry("dup (2).bin", b"2"),
            entry("dup.bin", b"3")
        ]),
        vec!["dup.bin", "dup (2).bin", "dup (3).bin"]
    );
    assert_eq!(
        archive_names(&[
            entry("x", b"a"),
            entry("x (2)", b"b"),
            entry("x", b"c"),
            entry("x", b"d")
        ]),
        vec!["x", "x (2)", "x (3)", "x (4)"]
    );
}

#[test]
fn empty_archive_and_single_entries() {
    let empty = archive_files(&[]).unwrap();
    assert_eq!(empty.len(), 22);
    assert_eq!(python_zip(&empty).as_array().unwrap().len(), 0);

    let single = archive_files(&[entry("one.txt", b"hello")]).unwrap();
    let parsed = python_zip(&single);
    let first = &parsed.as_array().unwrap()[0];
    assert_eq!(first["name"], "one.txt");
    assert_eq!(first["bytes"], serde_json::json!([104, 101, 108, 108, 111]));

    let ten: Vec<ArchiveEntry> = (0..10)
        .map(|index| {
            entry(
                &format!("file-{index}.txt"),
                format!("data-{index}").as_bytes(),
            )
        })
        .collect();
    let archive = archive_files(&ten).unwrap();
    let entries = python_zip(&archive);
    assert_eq!(entries.as_array().unwrap().len(), 10);
    for (index, item) in entries.as_array().unwrap().iter().enumerate() {
        assert_eq!(item["name"], format!("file-{index}.txt"));
    }
}

#[test]
fn archive_enforces_limits() {
    let eleven: Vec<ArchiveEntry> = (0..11).map(|_| entry("x", b"")).collect();
    assert_eq!(
        archive_files(&eleven).unwrap_err(),
        ArchiveError::TooManyFiles
    );

    let oversized = [entry("big.bin", &vec![0u8; MAX_TOTAL_SIZE + 1])];
    assert_eq!(
        archive_files(&oversized).unwrap_err(),
        ArchiveError::TooLarge
    );

    let long_name = "a".repeat(65_536);
    assert_eq!(
        archive_files(&[entry(&long_name, b"")]).unwrap_err(),
        ArchiveError::InvalidInput
    );
    let max_name = "a".repeat(65_535);
    assert!(archive_files(&[entry(&max_name, b"")]).is_ok());
}
