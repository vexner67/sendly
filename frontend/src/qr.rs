use qrcode::{Color, EcLevel, QrCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrError {
    Empty,
    EncodeFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub width: usize,
    pub rows: Vec<Vec<bool>>,
}

impl QrMatrix {
    pub fn runs_per_row(&self) -> Vec<Vec<(bool, usize)>> {
        self.rows
            .iter()
            .map(|row| {
                let mut runs: Vec<(bool, usize)> = Vec::new();
                for dark in row {
                    match runs.last_mut() {
                        Some((color, count)) if color == dark => *count += 1,
                        _ => runs.push((*dark, 1)),
                    }
                }
                runs
            })
            .collect()
    }
}

pub fn generate_qr(data: &str) -> Result<QrMatrix, QrError> {
    if data.is_empty() {
        return Err(QrError::Empty);
    }
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M)
        .map_err(|_| QrError::EncodeFailed)?;
    let width = code.width();
    let rows = code
        .to_colors()
        .chunks(width)
        .map(|row| row.iter().map(|color| *color == Color::Dark).collect())
        .collect();
    Ok(QrMatrix { width, rows })
}
