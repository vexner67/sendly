use js_sys::{Array, Reflect, Uint8Array};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use crate::archive::{self, ArchiveEntry};
use crate::crypto::{self, DecodedFile, Decrypted, InputFile};
use crate::locale;
use crate::model;
use crate::recovery;
use crate::validation::{self, Route};

fn error(code: &str) -> JsValue {
    JsValue::from_str(code)
}

fn parse_input_files(names: &Array, contents: &Array) -> Result<Vec<InputFile>, JsValue> {
    if names.length() != contents.length() {
        return Err(error("invalid_input"));
    }
    let mut files = Vec::with_capacity(names.length() as usize);
    for index in 0..names.length() {
        let name = names
            .get(index)
            .as_string()
            .ok_or_else(|| error("invalid_input"))?;
        let value = contents.get(index);
        let bytes = value
            .dyn_ref::<Uint8Array>()
            .ok_or_else(|| error("invalid_input"))?
            .to_vec();
        files.push(InputFile { name, bytes });
    }
    Ok(files)
}

fn parse_archive_entries(names: &Array, contents: &Array) -> Result<Vec<ArchiveEntry>, JsValue> {
    Ok(parse_input_files(names, contents)?
        .into_iter()
        .map(|file| ArchiveEntry {
            name: file.name,
            bytes: file.bytes,
        })
        .collect())
}

#[wasm_bindgen(js_name = maxFiles)]
pub fn max_files() -> u32 {
    crypto::MAX_FILES as u32
}

#[wasm_bindgen(js_name = maxTotalSize)]
pub fn max_total_size() -> f64 {
    crypto::MAX_TOTAL_SIZE as f64
}

#[wasm_bindgen(js_name = passwordMaxChars)]
pub fn password_max_chars() -> u32 {
    crypto::PASSWORD_MAX_CHARS as u32
}

#[wasm_bindgen(js_name = encryption)]
pub fn encryption() -> String {
    crypto::ENCRYPTION.to_string()
}

#[wasm_bindgen(js_name = formatSize)]
pub fn format_size(bytes: f64) -> String {
    validation::format_size(bytes.max(0.0) as u64)
}

#[wasm_bindgen(js_name = formatExpiry)]
pub fn format_expiry(value: &str) -> String {
    let Ok(milliseconds) = model::parse_rfc3339_millis(value) else {
        return value.to_string();
    };
    let date = js_sys::Date::new(&JsValue::from_f64(milliseconds as f64));
    validation::format_expiry_parts(
        date.get_full_year() as i32,
        date.get_month() + 1,
        date.get_date(),
        date.get_hours(),
        date.get_minutes(),
    )
}

#[wasm_bindgen(js_name = validateFileName)]
pub fn validate_file_name(name: &str) -> bool {
    validation::valid_file_name(name)
}

#[wasm_bindgen(js_name = validateSelectionError)]
pub fn validate_selection_error(names: Array, sizes: Array, max_size: f64) -> String {
    let mut selection = Vec::with_capacity(names.length() as usize);
    for index in 0..names.length() {
        let name = names.get(index).as_string().unwrap_or_default();
        let size = sizes.get(index).as_f64().unwrap_or(0.0).max(0.0) as u64;
        selection.push((name, size));
    }
    validation::validate_selection(&selection, max_size.max(0.0) as u64)
        .err()
        .map(|failure| failure.message())
        .unwrap_or_default()
}

#[wasm_bindgen(js_name = validatePasswordError)]
pub fn validate_password_error(password: &str, max_chars: u32) -> String {
    validation::validate_password(password, max_chars as usize)
        .err()
        .map(|failure| failure.message())
        .unwrap_or_default()
}

#[wasm_bindgen(js_name = ttlOptions)]
pub fn ttl_options(max_ttl_seconds: f64, default_ttl_seconds: f64) -> String {
    let (options, default_index) = validation::ttl_options(
        max_ttl_seconds.max(0.0) as u64,
        default_ttl_seconds.max(0.0) as u64,
    );
    let entries: Vec<_> = options
        .into_iter()
        .map(|(seconds, label)| json!({ "seconds": seconds, "label": label }))
        .collect();
    json!({ "options": entries, "default_index": default_index }).to_string()
}

#[wasm_bindgen(js_name = parseAppUrl)]
pub fn parse_app_url(url: &str) -> String {
    let route = match validation::parse_app_url(url) {
        Route::Upload => json!({ "route": "upload" }),
        Route::UploadCode => json!({ "route": "upload_code" }),
        Route::Receive => json!({ "route": "receive" }),
        Route::ReceiveCode => json!({ "route": "receive_code" }),
        Route::File { id, fragment } => {
            json!({ "route": "file", "id": id, "fragment": fragment })
        }
        Route::NotFound => json!({ "route": "not_found" }),
    };
    route.to_string()
}

#[wasm_bindgen(js_name = parseReceiveLink)]
pub fn parse_receive_link(input: &str, expected_origin: &str) -> String {
    match validation::parse_receive_link(input, expected_origin) {
        Ok(path) => json!({ "ok": true, "path": path }).to_string(),
        Err(failure) => json!({ "ok": false, "error": failure.message() }).to_string(),
    }
}

#[wasm_bindgen(js_name = mapError)]
pub fn map_error(code: &str, status: u32, retry_after: u32) -> String {
    let code = if code.is_empty() { None } else { Some(code) };
    let status = if status == 0 {
        None
    } else {
        Some(status.min(u32::from(u16::MAX)) as u16)
    };
    let retry_after = if retry_after == 0 {
        None
    } else {
        Some(u64::from(retry_after))
    };
    model::map_error(code, status, retry_after)
}

#[wasm_bindgen(js_name = translate)]
pub fn translate(text: &str, english: bool) -> String {
    locale::translate_for(english, text)
}

#[wasm_bindgen(js_name = cryptoAvailable)]
pub fn crypto_available() -> bool {
    let global = js_sys::global();
    let Ok(crypto) = Reflect::get(&global, &JsValue::from_str("crypto")) else {
        return false;
    };
    if !crypto.is_object() {
        return false;
    }
    Reflect::get(&crypto, &JsValue::from_str("subtle"))
        .map(|subtle| subtle.is_object())
        .unwrap_or(false)
}

#[wasm_bindgen(js_name = linkStatus)]
pub fn link_status(fragment: &str) -> String {
    match crypto::parse_link(fragment) {
        Ok(link) if link.protected => "protected".to_string(),
        Ok(_) => "open".to_string(),
        Err(_) => "invalid".to_string(),
    }
}

#[wasm_bindgen]
pub struct EncryptedPayload {
    body: Vec<u8>,
    fragment: String,
}

#[wasm_bindgen]
impl EncryptedPayload {
    #[wasm_bindgen(getter)]
    pub fn body(&self) -> Vec<u8> {
        self.body.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn fragment(&self) -> String {
        self.fragment.clone()
    }
}

#[wasm_bindgen(js_name = encryptFiles)]
pub fn encrypt_files(
    names: Array,
    contents: Array,
    password: &str,
    max_size: f64,
) -> Result<EncryptedPayload, JsValue> {
    let files = parse_input_files(&names, &contents)?;
    let encrypted = crypto::encrypt_files(&files, password, max_size.max(0.0) as usize)
        .map_err(|failure| error(failure.code()))?;
    Ok(EncryptedPayload {
        body: encrypted.body,
        fragment: encrypted.fragment,
    })
}

#[wasm_bindgen]
pub struct RecoveryInfo {
    code: String,
    id: String,
    capsule: String,
}

#[wasm_bindgen]
impl RecoveryInfo {
    #[wasm_bindgen(getter)]
    pub fn code(&self) -> String {
        self.code.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn id(&self) -> String {
        self.id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn capsule(&self) -> String {
        self.capsule.clone()
    }
}

#[wasm_bindgen(js_name = createRecovery)]
pub fn create_recovery(fragment: &str, password: &str) -> Result<RecoveryInfo, JsValue> {
    let recovery =
        recovery::create_recovery(fragment, password).map_err(|failure| error(failure.code()))?;
    Ok(RecoveryInfo {
        code: recovery.code,
        id: recovery.id,
        capsule: recovery.capsule,
    })
}

#[wasm_bindgen(js_name = codeId)]
pub fn code_id(code: &str) -> Result<String, JsValue> {
    recovery::code_id(code).map_err(|failure| error(failure.code()))
}

#[wasm_bindgen]
pub struct OpenedRecovery {
    id: String,
    fragment: String,
}

#[wasm_bindgen]
impl OpenedRecovery {
    #[wasm_bindgen(getter)]
    pub fn id(&self) -> String {
        self.id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn fragment(&self) -> String {
        self.fragment.clone()
    }
}

#[wasm_bindgen(js_name = openRecovery)]
pub fn open_recovery(code: &str, password: &str, capsule: &str) -> Result<OpenedRecovery, JsValue> {
    let opened = recovery::open_recovery(code, password, capsule)
        .map_err(|failure| error(failure.code()))?;
    Ok(OpenedRecovery {
        id: opened.id,
        fragment: opened.fragment,
    })
}

#[wasm_bindgen]
pub struct DecryptedTransfer {
    files: Vec<DecodedFile>,
}

#[wasm_bindgen]
impl DecryptedTransfer {
    #[wasm_bindgen(js_name = fileCount)]
    pub fn file_count(&self) -> u32 {
        self.files.len() as u32
    }

    #[wasm_bindgen(js_name = totalSize)]
    pub fn total_size(&self) -> f64 {
        self.files.iter().map(|file| file.size as f64).sum::<f64>()
    }

    #[wasm_bindgen(js_name = fileName)]
    pub fn file_name(&self, index: u32) -> String {
        self.files
            .get(index as usize)
            .map(|file| file.name.clone())
            .unwrap_or_default()
    }

    #[wasm_bindgen(js_name = fileBytes)]
    pub fn file_bytes(&self, index: u32) -> Vec<u8> {
        self.files
            .get(index as usize)
            .map(|file| file.bytes.clone())
            .unwrap_or_default()
    }
}

fn into_decrypted_files(decrypted: Decrypted) -> Vec<DecodedFile> {
    match decrypted {
        Decrypted::Single { name, bytes, size } => vec![DecodedFile { name, bytes, size }],
        Decrypted::Multiple { files, .. } => files,
    }
}

#[wasm_bindgen(js_name = decryptFile)]
pub fn decrypt_file(
    body: &[u8],
    fragment: &str,
    password: &str,
    max_size: f64,
) -> Result<DecryptedTransfer, JsValue> {
    let decrypted = crypto::decrypt_file(body, fragment, password, max_size.max(0.0) as usize)
        .map_err(|failure| error(failure.code()))?;
    Ok(DecryptedTransfer {
        files: into_decrypted_files(decrypted),
    })
}

#[wasm_bindgen(js_name = archiveFiles)]
pub fn archive_files(names: Array, contents: Array) -> Result<Vec<u8>, JsValue> {
    let entries = parse_archive_entries(&names, &contents)?;
    archive::archive_files(&entries).map_err(|_| error("fallback"))
}
