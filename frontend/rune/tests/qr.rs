mod common;

use common::fixtures;
use sendly_web::qr::{generate_qr, QrError, QrMatrix};

fn finder_ok(matrix: &QrMatrix, left: usize, top: usize) -> bool {
    for dy in 0..7 {
        for dx in 0..7 {
            let distance = dx.min(dy).min(6 - dx).min(6 - dy);
            let expected_dark = distance != 1;
            let actual = matrix.rows[top + dy][left + dx];
            if actual != expected_dark {
                return false;
            }
        }
    }
    true
}

#[test]
fn qr_matrix_has_expected_layout_for_share_url() {
    let data = fixtures();
    let url = format!(
        "https://sendly.example/f/abcdefghijklmnopqrstuvwxyzABCDEF{}",
        data["protectedSingle"]["fragment"].as_str().unwrap()
    );
    let matrix = generate_qr(&url).unwrap();
    assert_eq!(matrix.rows.len(), matrix.width);
    assert!(matrix.width >= 21);
    assert_eq!(matrix.width % 4, 1);
    assert!(matrix.rows.iter().all(|row| row.len() == matrix.width));
    assert!(matrix.rows.iter().any(|row| row.iter().any(|dark| *dark)));
    assert!(matrix.rows.iter().any(|row| row.iter().any(|dark| !*dark)));
    assert!(finder_ok(&matrix, 0, 0));
    assert!(finder_ok(&matrix, matrix.width - 7, 0));
    assert!(finder_ok(&matrix, 0, matrix.width - 7));
    for x in 8..matrix.width - 8 {
        assert_eq!(matrix.rows[6][x], x % 2 == 0);
        assert_eq!(matrix.rows[x][6], x % 2 == 0);
    }
    assert_eq!(generate_qr(&url).unwrap(), matrix);

    let different = generate_qr("https://sendly.example/f/other").unwrap();
    assert_ne!(different, matrix);
}

#[test]
fn qr_runs_per_row_reconstruct_modules() {
    let matrix = generate_qr("https://sendly.example/f/abcdefghijklmnopqrstuvwxyzABCDEF").unwrap();
    let runs = matrix.runs_per_row();
    assert_eq!(runs.len(), matrix.width);
    for (row, row_runs) in matrix.rows.iter().zip(runs.iter()) {
        let mut expanded = Vec::new();
        let mut expected_color = row[0];
        for (color, count) in row_runs {
            assert_eq!(*color, expected_color);
            assert!(*count > 0);
            expanded.extend(std::iter::repeat(*color).take(*count));
            expected_color = !expected_color;
        }
        assert_eq!(&expanded, row);
    }
    let empty = QrMatrix {
        width: 0,
        rows: Vec::new(),
    };
    assert!(empty.runs_per_row().is_empty());
    let single = QrMatrix {
        width: 3,
        rows: vec![vec![true, true, false]],
    };
    assert_eq!(single.runs_per_row(), vec![vec![(true, 2), (false, 1)]]);
}

#[test]
fn qr_handles_unicode_and_rejects_empty_or_oversized_payloads() {
    let matrix = generate_qr("https://sendly.example/f/файл").unwrap();
    assert_eq!(matrix.width % 4, 1);
    assert_eq!(generate_qr("").unwrap_err(), QrError::Empty);
    let large = "a".repeat(5000);
    assert_eq!(generate_qr(&large).unwrap_err(), QrError::EncodeFailed);
}
