use crate::crypto::{MAX_FILES, MAX_TOTAL_SIZE};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveError {
    TooManyFiles,
    TooLarge,
    InvalidInput,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub name: String,
    pub bytes: Vec<u8>,
}

const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
const VERSION: u16 = 20;
const UTF8_FLAG: u16 = 0x0800;
const DOS_DATE_1980_01_01: u16 = 33;

fn make_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 != 0 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
        }
        *entry = value;
    }
    table
}

fn crc32(bytes: &[u8], table: &[u32; 256]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        let index = ((crc ^ u32::from(*byte)) & 0xff) as usize;
        crc = (crc >> 8) ^ table[index];
    }
    crc ^ 0xffff_ffff
}

pub fn archive_files(files: &[ArchiveEntry]) -> Result<Vec<u8>, ArchiveError> {
    validate_entries(files)?;
    let original_names: HashSet<&str> = files.iter().map(|file| file.name.as_str()).collect();
    let mut used_names: HashSet<String> = HashSet::new();
    let crc_table = make_crc_table();
    let mut output = Vec::new();
    let mut directory = Vec::new();
    let mut local_offset = 0u32;
    let mut directory_size = 0u32;

    for file in files {
        let name = unique_name(&file.name, &original_names, &used_names);
        used_names.insert(name.clone());
        let filename = name.as_bytes();
        let size = file.bytes.len() as u32;
        let crc = crc32(&file.bytes, &crc_table);

        output.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
        output.extend_from_slice(&VERSION.to_le_bytes());
        output.extend_from_slice(&UTF8_FLAG.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        output.extend_from_slice(&crc.to_le_bytes());
        output.extend_from_slice(&size.to_le_bytes());
        output.extend_from_slice(&size.to_le_bytes());
        output.extend_from_slice(&(filename.len() as u16).to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(filename);
        output.extend_from_slice(&file.bytes);

        directory.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
        directory.extend_from_slice(&VERSION.to_le_bytes());
        directory.extend_from_slice(&VERSION.to_le_bytes());
        directory.extend_from_slice(&UTF8_FLAG.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        directory.extend_from_slice(&crc.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
        directory.extend_from_slice(&(filename.len() as u16).to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&local_offset.to_le_bytes());
        directory.extend_from_slice(filename);

        local_offset += 30 + filename.len() as u32 + size;
        directory_size += 46 + filename.len() as u32;
    }

    output.extend_from_slice(&directory);
    let count = files.len() as u16;
    output.extend_from_slice(&END_SIGNATURE.to_le_bytes());
    output.extend_from_slice(&0u16.to_le_bytes());
    output.extend_from_slice(&0u16.to_le_bytes());
    output.extend_from_slice(&count.to_le_bytes());
    output.extend_from_slice(&count.to_le_bytes());
    output.extend_from_slice(&directory_size.to_le_bytes());
    output.extend_from_slice(&local_offset.to_le_bytes());
    output.extend_from_slice(&0u16.to_le_bytes());
    Ok(output)
}

fn validate_entries(files: &[ArchiveEntry]) -> Result<(), ArchiveError> {
    if files.len() > MAX_FILES {
        return Err(ArchiveError::TooManyFiles);
    }
    let mut total: usize = 0;
    for file in files {
        if file.name.len() > usize::from(u16::MAX) {
            return Err(ArchiveError::InvalidInput);
        }
        total = total.saturating_add(file.bytes.len());
        if total > MAX_TOTAL_SIZE {
            return Err(ArchiveError::TooLarge);
        }
    }
    Ok(())
}

fn unique_name(
    original: &str,
    original_names: &HashSet<&str>,
    used_names: &HashSet<String>,
) -> String {
    if !used_names.contains(original) {
        return original.to_string();
    }
    let dot = original.rfind('.').unwrap_or(0);
    let (stem, extension) = if dot > 0 {
        (&original[..dot], &original[dot..])
    } else {
        (original, "")
    };
    let mut number = 2u32;
    loop {
        let candidate = format!("{stem} ({number}){extension}");
        if !used_names.contains(&candidate) && !original_names.contains(candidate.as_str()) {
            return candidate;
        }
        number += 1;
    }
}
