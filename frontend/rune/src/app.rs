use crate::crypto::Decrypted;
use crate::crypto::{self, CryptoError, InputFile};
use crate::locale::text;
use crate::model::{
    self, ApiError, Config, FileMetadata, RecoveryResponse, UnlockResponse, UploadResponse,
};
use crate::platform::{self, CancelHandle, FetchRequest};
use crate::recovery;
use crate::theme::Palette;
use crate::ui;
use crate::validation::{self, Route};
use rune::{
    col, el, row, secret_input, text_input, App, AppHandle, AppSpec, Color, Cx, El,
    FileDialogOptions, FileHandle, FileHandlesResult, Key, KeyEvent, ScrollSpec, TextEdit, Tx,
};

const LOCKED_TITLE: &str = "Получение файла | Sendly";
const GITHUB_URL: &str = "https://github.com/vexner67/sendly";
const LEGACY_WARNING: &str =
    "Этот файл загружен до перехода на сквозное шифрование. Он расшифровывается сервером.";

#[derive(Clone)]
struct StatusMessage {
    text: String,
    error: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NotificationKind {
    Error,
    Info,
    Warning,
}

struct Notification {
    key: String,
    kind: NotificationKind,
    text: String,
}

impl StatusMessage {
    fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: false,
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: true,
        }
    }
}

enum ConfigState {
    Loading,
    Ready(Config),
    Failed(String),
}

struct SelectedFile {
    name: String,
    size: u64,
    handle: FileHandle,
}

struct UploadState {
    files: Vec<SelectedFile>,
    password: rune::SecretInput,
    ttl_seconds: u64,
    ttl_open: bool,
    ttl_highlight: usize,
    drop_hover: bool,
    busy: bool,
    status: Option<StatusMessage>,
}

impl UploadState {
    fn new() -> Self {
        Self {
            files: Vec::new(),
            password: rune::SecretInput::empty(),
            ttl_seconds: 0,
            ttl_open: false,
            ttl_highlight: 0,
            drop_hover: false,
            busy: false,
            status: None,
        }
    }

    fn total_size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

struct ShareFile {
    name: String,
    size: u64,
}

struct ShareData {
    link: String,
    code: Option<String>,
    files: Vec<ShareFile>,
    total_size: u64,
    expires_at: String,
    delete_token: String,
    file_id: String,
    copied_link: bool,
    copied_code: bool,
    delete_dialog: bool,
    deleting: bool,
    status: Option<StatusMessage>,
}

struct ReceiveState {
    link_edit: TextEdit,
    code_edit: TextEdit,
    password: rune::SecretInput,
    status: Option<StatusMessage>,
    link_invalid: bool,
    code_invalid: bool,
    password_invalid: bool,
    busy: bool,
}

impl ReceiveState {
    fn new() -> Self {
        Self {
            link_edit: TextEdit::new(String::new()),
            code_edit: TextEdit::new(String::new()),
            password: rune::SecretInput::empty(),
            status: None,
            link_invalid: false,
            code_invalid: false,
            password_invalid: false,
            busy: false,
        }
    }
}

enum FilePhase {
    Loading,
    Unavailable,
    LegacyLocked,
    LegacyReady,
    E2eeLocked,
    Working,
    Ready {
        files: Vec<ReadyFile>,
        total_size: u64,
    },
    Error,
}

struct ReadyFile {
    name: String,
    bytes: Vec<u8>,
}

struct FileState {
    id: String,
    fragment: String,
    phase: FilePhase,
    metadata: Option<FileMetadata>,
    config: Option<Config>,
    expires_label: String,
    password: rune::SecretInput,
    password_invalid: bool,
    legacy_token: Option<String>,
    pending_password: Option<String>,
    cancel: Option<CancelHandle>,
    busy: bool,
    archive_preparing: bool,
    status: Option<StatusMessage>,
}

impl FileState {
    fn new(id: String, fragment: String) -> Self {
        Self {
            id,
            fragment,
            phase: FilePhase::Loading,
            metadata: None,
            config: None,
            expires_label: String::new(),
            password: rune::SecretInput::empty(),
            password_invalid: false,
            legacy_token: None,
            pending_password: None,
            cancel: None,
            busy: false,
            archive_preparing: false,
            status: None,
        }
    }
}

enum DecryptOutcome {
    Ready(Vec<ReadyFile>),
    Unavailable,
    Api(ApiError),
    Crypto(CryptoError),
}

pub struct State {
    handle: Option<AppHandle<State>>,
    route: Route,
    menu_open: bool,
    required_password: Option<&'static str>,
    english: bool,
    language_open: bool,
    config: ConfigState,
    upload: UploadState,
    share: Option<ShareData>,
    deleted: bool,
    receive: ReceiveState,
    file: FileState,
    pending_recovery_password: Option<String>,
    seq: u64,
}

pub fn start() {
    let _ = crate::theme::register_fonts();
    let app = App::new(AppSpec::new(
        "Sendly",
        (680.0, 900.0),
        || unreachable!(),
        view,
    ));
    let handle = app.handle();
    let ready = handle.clone();
    let app = app
        .on_ready(move |_| {
            ready.update(|state, tx| {
                state.start_initial(tx);
                tx.animated();
            });
        })
        .on_url_change(on_url_change);
    let init_handle = handle.clone();
    app.init(move || State::new(init_handle)).run();
}

fn on_url_change(state: &mut State, url: &str, tx: &mut Tx) {
    state.apply_external_url(url, tx);
}

impl State {
    fn new(handle: AppHandle<State>) -> Self {
        let route = platform::current_url()
            .map(|url| validation::parse_app_url(&url))
            .unwrap_or(Route::Upload);
        Self {
            handle: Some(handle),
            route,
            menu_open: false,
            required_password: None,
            english: false,
            language_open: false,
            config: ConfigState::Loading,
            upload: UploadState::new(),
            share: None,
            deleted: false,
            receive: ReceiveState::new(),
            file: FileState::new(String::new(), String::new()),
            pending_recovery_password: None,
            seq: 0,
        }
    }

    fn begin_op(&mut self) -> u64 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    fn reset_transient_operations(&mut self) {
        if let Some(cancel) = self.file.cancel.take() {
            cancel.abort();
        }
        self.seq = self.seq.wrapping_add(1);
        self.menu_open = false;
        self.required_password = None;
        self.upload.busy = false;
        self.upload.ttl_open = false;
        self.upload.status = None;
        self.receive.busy = false;
        self.receive.status = None;
        self.receive.link_invalid = false;
        self.receive.code_invalid = false;
        self.receive.password_invalid = false;
        self.pending_recovery_password = None;
        self.file.cancel = None;
        self.file.busy = false;
        self.file.archive_preparing = false;
    }

    fn start_initial(&mut self, tx: &mut Tx) {
        self.apply_title(tx);
        if matches!(self.route, Route::File { .. }) {
            if let Route::File { id, fragment } = self.route.clone() {
                self.start_file(id, fragment, None, tx);
            }
            return;
        }
        if matches!(self.route, Route::Upload | Route::UploadCode) {
            self.load_config(tx);
        }
    }

    fn apply_title(&self, tx: &mut Tx) {
        let title = if self.deleted {
            "Передача удалена | Sendly"
        } else if self.share.is_some() {
            "Файлы загружены | Sendly"
        } else {
            match &self.route {
                Route::Upload => "Отправить по ссылке | Sendly",
                Route::UploadCode => "Отправить по коду | Sendly",
                Route::Receive => "Получить по ссылке | Sendly",
                Route::ReceiveCode => "Получить по коду | Sendly",
                Route::File { .. } => match self.file.phase {
                    FilePhase::Ready { ref files, .. } if files.len() == 1 => "Файл готов | Sendly",
                    FilePhase::Ready { .. } => "Файлы готовы | Sendly",
                    FilePhase::Unavailable => "Файл недоступен | Sendly",
                    _ => LOCKED_TITLE,
                },
                Route::NotFound => "Страница не найдена | Sendly",
            }
        };
        tx.set_title(crate::locale::translate(title));
    }

    fn config_ready(&self) -> bool {
        matches!(self.config, ConfigState::Ready(_))
    }

    fn config_ref(&self) -> Option<&Config> {
        match &self.config {
            ConfigState::Ready(config) => Some(config),
            _ => None,
        }
    }

    fn load_config(&mut self, tx: &mut Tx) {
        self.config = ConfigState::Loading;
        let op = self.begin_op();
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let result = fetch_config().await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                match result {
                    Ok(config) => {
                        let (options, default_index) = validation::ttl_options(
                            config.max_ttl_seconds,
                            config.default_ttl_seconds,
                        );
                        state.upload.ttl_seconds = options
                            .get(default_index)
                            .map(|(seconds, _)| *seconds)
                            .unwrap_or(0);
                        state.upload.ttl_highlight = default_index;
                        state.config = ConfigState::Ready(config);
                    }
                    Err(error) => {
                        state.config = ConfigState::Failed(model::error_message(&error));
                    }
                }
                tx.animated();
            });
        });
    }

    fn retry_config(&mut self, tx: &mut Tx) {
        self.upload.status = None;
        self.load_config(tx);
    }

    fn go_upload(&mut self, tx: &mut Tx) {
        self.navigate("/", tx);
    }

    fn navigate(&mut self, url: &str, tx: &mut Tx) {
        let _ = tx.push_url(url);
        self.apply_external_url(url, tx);
    }

    fn apply_external_url(&mut self, url: &str, tx: &mut Tx) {
        let route = validation::parse_app_url(url);
        let keep_files = matches!(self.route, Route::Upload | Route::UploadCode)
            && matches!(route, Route::Upload | Route::UploadCode);
        let files = if keep_files {
            std::mem::take(&mut self.upload.files)
        } else {
            Vec::new()
        };
        self.upload = UploadState::new();
        self.upload.files = files;
        self.receive = ReceiveState::new();
        self.language_open = false;
        if let Some(config) = self.config_ref() {
            let (options, index) =
                validation::ttl_options(config.max_ttl_seconds, config.default_ttl_seconds);
            self.upload.ttl_seconds = options.get(index).map(|(seconds, _)| *seconds).unwrap_or(0);
            self.upload.ttl_highlight = index;
        }
        self.reset_transient_operations();
        self.share = None;
        self.deleted = false;
        match route {
            Route::File { id, fragment } => {
                self.start_file(id, fragment, None, tx);
            }
            other => {
                self.file = FileState::new(String::new(), String::new());
                self.route = other;
                if self.config_ready()
                    || matches!(
                        self.route,
                        Route::Receive | Route::ReceiveCode | Route::NotFound
                    )
                {
                    self.apply_title(tx);
                    tx.animated();
                } else {
                    self.apply_title(tx);
                    self.load_config(tx);
                }
            }
        }
    }

    fn add_handles(&mut self, handles: &[FileHandle], tx: &mut Tx) {
        let Some(config) = self.config_ref().cloned() else {
            return;
        };
        if self.upload.busy {
            return;
        }
        let mut names_sizes: Vec<(String, u64)> = self
            .upload
            .files
            .iter()
            .map(|file| (file.name.clone(), file.size))
            .collect();
        for handle in handles {
            names_sizes.push((handle.name().to_string(), handle.size().unwrap_or(0)));
        }
        match validation::validate_selection(&names_sizes, config.max_file_size) {
            Ok(()) => {
                for handle in handles {
                    self.upload.files.push(SelectedFile {
                        name: handle.name().to_string(),
                        size: handle.size().unwrap_or(0),
                        handle: handle.clone(),
                    });
                }
                self.upload.status = None;
            }
            Err(error) => {
                self.upload.status = Some(StatusMessage::error(error.message()));
            }
        }
        tx.animated();
    }

    fn pick_files(&mut self, tx: &mut Tx) {
        if !self.config_ready() || self.upload.busy {
            return;
        }
        tx.pick_files(
            FileDialogOptions::default(),
            |state: &mut State, result: FileHandlesResult, tx: &mut Tx| match result {
                Ok(Some(handles)) => state.add_handles(&handles, tx),
                Ok(None) => {}
                Err(_) => {
                    state.upload.status = Some(StatusMessage::error(model::error_message(
                        &platform::fallback_error(),
                    )));
                    tx.animated();
                }
            },
        );
    }

    fn remove_file(&mut self, index: usize, tx: &mut Tx) {
        if self.upload.busy || index >= self.upload.files.len() {
            return;
        }
        self.upload.files.remove(index);
        self.upload.status = None;
        tx.animated();
    }

    fn toggle_ttl(&mut self, tx: &mut Tx) {
        if !self.config_ready() || self.upload.busy {
            return;
        }
        let (options, default_index) = self.ttl_options();
        if self.upload.ttl_open {
            self.upload.ttl_open = false;
        } else {
            self.upload.ttl_open = true;
            let current = options
                .iter()
                .position(|(seconds, _)| *seconds == self.upload.ttl_seconds)
                .unwrap_or(default_index);
            self.upload.ttl_highlight = current;
        }
        tx.animated();
    }

    fn ttl_options(&self) -> (Vec<(u64, String)>, usize) {
        match &self.config {
            ConfigState::Ready(config) => {
                validation::ttl_options(config.max_ttl_seconds, config.default_ttl_seconds)
            }
            _ => (Vec::new(), 0),
        }
    }

    fn choose_ttl(&mut self, index: usize, tx: &mut Tx) {
        let (options, _) = self.ttl_options();
        if let Some((seconds, _)) = options.get(index) {
            self.upload.ttl_seconds = *seconds;
        }
        self.upload.ttl_open = false;
        self.upload.ttl_highlight = index;
        tx.animated();
    }

    fn ttl_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let (options, _) = self.ttl_options();
        if options.is_empty() {
            return false;
        }
        let last = options.len().saturating_sub(1);
        match &event.key {
            Key::Escape => {
                if self.upload.ttl_open {
                    self.upload.ttl_open = false;
                    tx.animated();
                    return true;
                }
                false
            }
            Key::Down => self.move_ttl_highlight(1, last, tx),
            Key::Up => self.move_ttl_highlight(-1, last, tx),
            Key::PageDown => self.move_ttl_highlight(3, last, tx),
            Key::PageUp => self.move_ttl_highlight(-3, last, tx),
            Key::Home => {
                self.open_ttl_highlight(0, tx);
                true
            }
            Key::End => {
                self.open_ttl_highlight(last, tx);
                true
            }
            Key::Enter => self.confirm_ttl_key(tx),
            Key::Text(value) if value == " " => self.confirm_ttl_key(tx),
            _ => false,
        }
    }

    fn open_ttl_highlight(&mut self, index: usize, tx: &mut Tx) {
        self.upload.ttl_open = true;
        self.upload.ttl_highlight = index;
        tx.animated();
    }

    fn move_ttl_highlight(&mut self, delta: isize, last: usize, tx: &mut Tx) -> bool {
        if !self.upload.ttl_open {
            self.upload.ttl_open = true;
        }
        let current = self.upload.ttl_highlight as isize + delta;
        let next = current.clamp(0, last as isize) as usize;
        self.upload.ttl_highlight = next;
        tx.animated();
        true
    }

    fn confirm_ttl_key(&mut self, tx: &mut Tx) -> bool {
        if self.upload.ttl_open {
            let index = self.upload.ttl_highlight;
            self.choose_ttl(index, tx);
        } else {
            self.toggle_ttl(tx);
        }
        true
    }

    fn submit_upload(&mut self, tx: &mut Tx) {
        if self.upload.busy || !self.config_ready() {
            return;
        }
        let Some(config) = self.config_ref().cloned() else {
            return;
        };
        let by_code = self.route == Route::UploadCode;
        if by_code && self.upload.password.char_count() == 0 {
            self.upload.status = None;
            self.required_password = Some("upload-password");
            tx.focus("upload-password", false);
            tx.animated();
            return;
        }
        if self.upload.files.is_empty() {
            self.upload.status = Some(StatusMessage::error("Выберите файлы"));
            tx.animated();
            return;
        }
        let password = self
            .upload
            .password
            .expose_secret(|value| value.to_string());
        if let Err(error) = validation::validate_password(&password, crypto::PASSWORD_MAX_CHARS) {
            self.upload.status = Some(StatusMessage::error(error.message()));
            tx.focus("upload-password", false);
            tx.animated();
            return;
        }
        let selection: Vec<(String, u64)> = self
            .upload
            .files
            .iter()
            .map(|file| (file.name.clone(), file.size))
            .collect();
        if let Err(error) = validation::validate_selection(&selection, config.max_file_size) {
            self.upload.status = Some(StatusMessage::error(error.message()));
            tx.animated();
            return;
        }
        let handles: Vec<FileHandle> = self
            .upload
            .files
            .iter()
            .map(|file| file.handle.clone())
            .collect();
        let names_sizes = selection;
        let ttl = self.upload.ttl_seconds;
        let max_size = config.max_file_size;
        let op = self.begin_op();
        self.upload.busy = true;
        self.upload.ttl_open = false;
        self.upload.status = Some(StatusMessage::info("Подготовка…"));
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let outcome = perform_upload(
                handle.clone(),
                op,
                UploadInput {
                    by_code,
                    handles,
                    names_sizes,
                    password,
                    ttl_seconds: ttl,
                    max_file_size: max_size,
                },
            )
            .await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.finish_upload(outcome, tx);
            });
        });
    }

    fn finish_upload(&mut self, outcome: Result<UploadSuccess, String>, tx: &mut Tx) {
        self.upload.busy = false;
        self.upload.ttl_open = false;
        match outcome {
            Ok(success) => {
                self.share = Some(ShareData {
                    link: success.link,
                    code: success.code,
                    files: success.files,
                    total_size: success.total_size,
                    expires_at: success.expires_at,
                    delete_token: success.delete_token,
                    file_id: success.file_id,
                    copied_link: false,
                    copied_code: false,
                    delete_dialog: false,
                    deleting: false,
                    status: None,
                });
                self.deleted = false;
                self.upload.files.clear();
                self.upload.password.clear_and_hide();
                self.upload.status = None;
                self.apply_title(tx);
            }
            Err(message) => {
                self.upload.status = Some(StatusMessage::error(message));
            }
        }
        tx.animated();
    }

    fn copy_link(&mut self, tx: &mut Tx) {
        let Some(share) = self.share.as_mut() else {
            return;
        };
        tx.copy(share.link.clone());
        share.copied_link = true;
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            platform::sleep_ms(1500).await;
            handle.update(|state, tx| {
                if let Some(share) = state.share.as_mut() {
                    if share.copied_link {
                        share.copied_link = false;
                        tx.animated();
                    }
                }
            });
        });
    }

    fn copy_code(&mut self, tx: &mut Tx) {
        let Some(share) = self.share.as_mut() else {
            return;
        };
        let Some(code) = share.code.clone() else {
            return;
        };
        tx.copy(code);
        share.copied_code = true;
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            platform::sleep_ms(1500).await;
            handle.update(|state, tx| {
                if let Some(share) = state.share.as_mut() {
                    if share.copied_code {
                        share.copied_code = false;
                        tx.animated();
                    }
                }
            });
        });
    }

    fn open_delete_dialog(&mut self, tx: &mut Tx) {
        if let Some(share) = self.share.as_mut() {
            if !share.deleting {
                share.delete_dialog = true;
                tx.animated();
            }
        }
    }

    fn close_delete_dialog(&mut self) {
        if let Some(share) = self.share.as_mut() {
            if !share.deleting {
                share.delete_dialog = false;
            }
        }
    }

    fn start_delete(&mut self, tx: &mut Tx) {
        let Some(share) = self.share.as_ref() else {
            return;
        };
        if share.deleting {
            return;
        }
        let id = share.file_id.clone();
        let token = share.delete_token.clone();
        let op = self.begin_op();
        if let Some(share) = self.share.as_mut() {
            share.deleting = true;
            share.delete_dialog = true;
            share.status = None;
        }
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let request = FetchRequest::delete(
                format!("/api/v1/files/{id}"),
                vec![("Authorization".to_string(), format!("Bearer {token}"))],
            );
            let outcome = match platform::send(request, None).await {
                Ok(response) if response.status == 204 => Ok(()),
                Ok(response) => Err(model::error_message(&platform::error_from_response(
                    &response,
                ))),
                Err(error) => Err(model::error_message(&error)),
            };
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                match outcome {
                    Ok(()) => {
                        state.share = None;
                        state.deleted = true;
                        state.upload.status = None;
                        state.apply_title(tx);
                    }
                    Err(message) => {
                        if let Some(share) = state.share.as_mut() {
                            share.deleting = false;
                            share.delete_dialog = false;
                            share.status = Some(StatusMessage::error(message));
                        }
                        tx.focus("delete-trigger", false);
                    }
                }
                tx.animated();
            });
        });
    }

    fn queue_receive_link(&mut self, tx: &mut Tx) {
        if self.receive.busy {
            return;
        }
        let input = self.receive.link_edit.text.clone();
        let expected_origin = platform::origin();
        match validation::parse_receive_link(&input, &expected_origin) {
            Ok(path) => {
                self.receive.link_invalid = false;
                self.receive.status = None;
                let (id, fragment) = split_file_path(&path);
                self.push_file(id, fragment, tx);
            }
            Err(error) => {
                self.receive.link_invalid = true;
                self.receive.status = Some(StatusMessage::error(error.message()));
                tx.focus("receive-link", false);
                tx.animated();
            }
        }
    }

    fn submit_receive_code(&mut self, tx: &mut Tx) {
        if self.receive.busy {
            return;
        }
        let code = self.receive.code_edit.text.clone();
        let normalized = match recovery::normalize_code(&code) {
            Ok(value) => value,
            Err(_) => {
                self.receive.code_invalid = true;
                self.receive.password_invalid = false;
                self.receive.status = Some(StatusMessage::error("Введите код из 10 символов"));
                tx.focus("receive-code", false);
                tx.animated();
                return;
            }
        };
        let password = self
            .receive
            .password
            .expose_secret(|value| value.to_string());
        if password.is_empty() {
            self.receive.code_invalid = false;
            self.receive.password_invalid = false;
            self.receive.status = None;
            self.required_password = Some("receive-password");
            tx.focus("receive-password", false);
            tx.animated();
            return;
        }
        let id = match recovery::code_id(&normalized) {
            Ok(id) => id,
            Err(_) => return,
        };
        let op = self.begin_op();
        self.pending_recovery_password = Some(password.clone());
        self.receive.busy = true;
        self.receive.code_invalid = false;
        self.receive.password_invalid = false;
        self.receive.status = None;
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let code = normalized;
        platform::spawn(async move {
            let outcome = recover_code(&code, &password, &id).await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.finish_recover_code(outcome, tx);
            });
        });
    }

    fn finish_recover_code(&mut self, outcome: Result<(String, String), String>, tx: &mut Tx) {
        self.receive.busy = false;
        let password = self.pending_recovery_password.take().unwrap_or_default();
        match outcome {
            Ok((id, fragment)) => {
                self.receive.password.clear_and_hide();
                self.receive.code_edit = TextEdit::new(String::new());
                self.receive.password_invalid = false;
                self.receive.code_invalid = false;
                self.receive.status = None;
                self.replace_file(id, fragment, Some(password), tx);
            }
            Err(message) => {
                self.receive.password_invalid = true;
                self.receive.status = Some(StatusMessage::error(message));
                tx.animated();
            }
        }
    }

    fn push_file(&mut self, id: String, fragment: String, tx: &mut Tx) {
        let path = format!("/f/{id}{fragment}");
        let _ = tx.push_url(&path);
        self.start_file(id, fragment, None, tx);
    }

    fn replace_file(
        &mut self,
        id: String,
        fragment: String,
        pending_password: Option<String>,
        tx: &mut Tx,
    ) {
        let path = format!("/f/{id}{fragment}");
        let _ = tx.replace_url(&path);
        self.start_file(id, fragment, pending_password, tx);
    }

    fn start_file(
        &mut self,
        id: String,
        fragment: String,
        pending_password: Option<String>,
        tx: &mut Tx,
    ) {
        self.reset_transient_operations();
        let op = self.begin_op();
        self.file = FileState::new(id.clone(), fragment.clone());
        self.file.pending_password = pending_password;
        self.route = Route::File {
            id: id.clone(),
            fragment,
        };
        self.share = None;
        self.deleted = false;
        self.apply_title(tx);
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let result = load_file_data(&id).await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.handle_file_loaded(result, tx);
                tx.animated();
            });
        });
    }

    fn handle_file_loaded(
        &mut self,
        result: Result<(FileMetadata, Config), ApiError>,
        tx: &mut Tx,
    ) {
        let (metadata, config) = match result {
            Ok(value) => value,
            Err(error) => {
                if is_not_found(&error) {
                    self.set_unavailable(tx);
                } else {
                    self.set_file_error(model::error_message(&error), tx);
                }
                return;
            }
        };
        self.file.expires_label = platform::format_expiry(&metadata.expires_at);
        let encryption = metadata.encryption.clone();
        self.file.metadata = Some(metadata.clone());
        self.file.config = Some(config.clone());
        if encryption == crypto::ENCRYPTION {
            let link = match crypto::parse_link(&self.file.fragment) {
                Ok(link) => link,
                Err(_) => {
                    let message = model::map_error(Some("invalid_link"), None, None);
                    self.set_file_error(message, tx);
                    return;
                }
            };
            if !model::config_available(&config) {
                let message = model::map_error(Some("crypto_unavailable"), None, None);
                self.set_file_error(message, tx);
                return;
            }
            if link.protected && self.file.pending_password.is_none() {
                self.file.phase = FilePhase::E2eeLocked;
                self.apply_title(tx);
                return;
            }
            let password = self.file.pending_password.clone().unwrap_or_default();
            self.start_decrypt(password, tx);
            return;
        }
        if encryption == "server_side_aes_256_gcm" {
            if !self.file.fragment.is_empty() {
                let message = model::map_error(Some("encryption_mismatch"), None, None);
                self.set_file_error(message, tx);
                return;
            }
            self.file.phase = if metadata.password_protected {
                FilePhase::LegacyLocked
            } else {
                FilePhase::LegacyReady
            };
            self.apply_title(tx);
            return;
        }
        let message = model::map_error(Some("encryption_mismatch"), None, None);
        self.set_file_error(message, tx);
    }

    fn set_file_error(&mut self, message: String, tx: &mut Tx) {
        self.file.phase = FilePhase::Error;
        self.file.status = Some(StatusMessage::error(message));
        self.file.cancel = None;
        self.file.busy = false;
        self.file.archive_preparing = false;
        self.apply_title(tx);
    }

    fn set_unavailable(&mut self, tx: &mut Tx) {
        let message = model::map_error(Some("not_found"), None, None);
        self.file.phase = FilePhase::Unavailable;
        self.file.status = Some(StatusMessage::error(message));
        self.file.cancel = None;
        self.file.busy = false;
        self.file.archive_preparing = false;
        self.file.pending_password = None;
        self.apply_title(tx);
    }

    fn start_decrypt(&mut self, password: String, tx: &mut Tx) {
        if let FilePhase::Working = self.file.phase {
            return;
        }
        let (Some(metadata), Some(config)) = (self.file.metadata.clone(), self.file.config.clone())
        else {
            return;
        };
        if let Err(error) = validation::validate_password(&password, crypto::PASSWORD_MAX_CHARS) {
            if !password.is_empty() {
                self.file.phase = FilePhase::E2eeLocked;
                self.file.password_invalid = true;
                self.file.status = Some(StatusMessage::error(error.message()));
                tx.focus("file-password", false);
                tx.animated();
                return;
            }
        }
        if !password.is_empty() {
            self.file.pending_password = Some(password.clone());
        }
        self.file.password_invalid = false;
        self.file.status = None;
        self.file.busy = false;
        self.file.archive_preparing = false;
        self.file.phase = FilePhase::Working;
        let cancel = CancelHandle::new();
        self.file.cancel = Some(cancel.clone());
        let op = self.begin_op();
        let id = self.file.id.clone();
        let fragment = self.file.fragment.clone();
        let expected_size = metadata.size;
        let max_file_size = config.max_file_size;
        self.apply_title(tx);
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let outcome = decrypt_transfer(
                handle.clone(),
                op,
                DecryptInput {
                    id,
                    fragment,
                    password,
                    expected_size,
                    max_file_size,
                    cancel,
                },
            )
            .await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.finish_decrypt(outcome, tx);
            });
        });
    }

    fn finish_decrypt(&mut self, outcome: DecryptOutcome, tx: &mut Tx) {
        self.file.cancel = None;
        match outcome {
            DecryptOutcome::Ready(files) => {
                let total_size = files.iter().map(|file| file.bytes.len() as u64).sum();
                self.file.phase = FilePhase::Ready { files, total_size };
                self.file.pending_password = None;
                self.file.password.clear_and_hide();
                self.file.password_invalid = false;
                self.file.status = None;
                self.file.busy = false;
                self.apply_title(tx);
            }
            DecryptOutcome::Unavailable => self.set_unavailable(tx),
            DecryptOutcome::Api(error) => {
                if is_not_found(&error) {
                    self.set_unavailable(tx);
                } else if is_wrong_password(&error) {
                    self.return_to_e2ee_locked(tx);
                } else {
                    let message = model::error_message(&error);
                    self.set_file_error(message, tx);
                }
            }
            DecryptOutcome::Crypto(error) => {
                if error == CryptoError::AccessDenied {
                    self.return_to_e2ee_locked(tx);
                } else {
                    let message = model::map_error(Some(error.code()), None, None);
                    self.set_file_error(message, tx);
                }
            }
        }
        tx.animated();
    }

    fn return_to_e2ee_locked(&mut self, tx: &mut Tx) {
        let message = model::map_error(Some("access_denied"), None, None);
        self.file.phase = FilePhase::E2eeLocked;
        self.file.pending_password = None;
        self.file.password_invalid = true;
        self.file.status = Some(StatusMessage::error(message));
        self.file.busy = false;
        self.file.cancel = None;
        tx.focus("file-password", false);
        self.apply_title(tx);
    }

    fn cancel_file(&mut self, tx: &mut Tx) {
        if let Some(cancel) = self.file.cancel.take() {
            cancel.abort();
        }
        self.seq = self.seq.wrapping_add(1);
        self.file.cancel = None;
        self.file.busy = false;
        self.file.archive_preparing = false;
        if self.file.pending_password.is_some() && matches!(self.file.phase, FilePhase::Working) {
            self.file.phase = FilePhase::E2eeLocked;
            self.file.pending_password = None;
            self.file.password_invalid = false;
            self.file.status = Some(StatusMessage::info(model::map_error(
                Some("aborted"),
                None,
                None,
            )));
        } else {
            self.file.phase = FilePhase::Error;
            self.file.status = Some(StatusMessage::info(model::map_error(
                Some("aborted"),
                None,
                None,
            )));
        }
        tx.animated();
    }

    fn retry_file(&mut self, tx: &mut Tx) {
        let id = self.file.id.clone();
        let fragment = self.file.fragment.clone();
        let pending = self.file.pending_password.clone();
        self.start_file(id, fragment, pending, tx);
    }

    fn submit_file_password(&mut self, tx: &mut Tx) {
        match self.file.phase {
            FilePhase::LegacyLocked => self.submit_legacy_unlock(tx),
            FilePhase::E2eeLocked => self.submit_e2ee_unlock(tx),
            _ => {}
        }
    }

    fn submit_e2ee_unlock(&mut self, tx: &mut Tx) {
        let password = self.file.password.expose_secret(|value| value.to_string());
        if password.is_empty() {
            self.file.password_invalid = false;
            self.file.status = None;
            self.required_password = Some("file-password");
            tx.focus("file-password", false);
            tx.animated();
            return;
        }
        self.start_decrypt(password, tx);
    }

    fn submit_legacy_unlock(&mut self, tx: &mut Tx) {
        if self.file.busy {
            return;
        }
        let password = self.file.password.expose_secret(|value| value.to_string());
        if password.is_empty() {
            self.file.password_invalid = false;
            self.file.status = None;
            self.required_password = Some("file-password");
            tx.focus("file-password", false);
            tx.animated();
            return;
        }
        let id = self.file.id.clone();
        let op = self.begin_op();
        self.file.busy = true;
        self.file.password_invalid = false;
        self.file.status = None;
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let body = match serde_json::to_vec(&serde_json::json!({ "password": password })) {
                Ok(body) => body,
                Err(_) => {
                    return;
                }
            };
            let request = FetchRequest::post(
                format!("/api/v1/files/{id}/unlock"),
                vec![("Content-Type".to_string(), "application/json".to_string())],
                body,
            );
            let outcome = match platform::send(request, None).await {
                Ok(response) if response.status == 200 => {
                    serde_json::from_slice::<UnlockResponse>(&response.body)
                        .map(|unlock| unlock.token)
                        .map_err(|_| model::error_message(&platform::fallback_error()))
                }
                Ok(response) if response.status == 401 => Err("Неверный пароль".to_string()),
                Ok(response) => Err(model::error_message(&platform::error_from_response(
                    &response,
                ))),
                Err(error) => Err(model::error_message(&error)),
            };
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.finish_legacy_unlock(outcome, tx);
            });
        });
    }

    fn finish_legacy_unlock(&mut self, outcome: Result<String, String>, tx: &mut Tx) {
        self.file.busy = false;
        match outcome {
            Ok(token) => {
                self.file.legacy_token = Some(token);
                self.file.phase = FilePhase::LegacyReady;
                self.file.pending_password = None;
                self.file.password.clear_and_hide();
                self.file.password_invalid = false;
                self.file.status = None;
                self.apply_title(tx);
            }
            Err(message) => {
                self.file.password_invalid = true;
                self.file.status = Some(StatusMessage::error(message));
                tx.focus("file-password", false);
            }
        }
        tx.animated();
    }

    fn save_legacy_file(&mut self, tx: &mut Tx) {
        if self.file.busy {
            return;
        }
        let Some(metadata) = self.file.metadata.clone() else {
            return;
        };
        let id = self.file.id.clone();
        let token = self.file.legacy_token.clone();
        let op = self.begin_op();
        self.file.busy = true;
        self.file.status = None;
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let outcome = save_legacy_transfer(id, token, metadata).await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.finish_save(outcome, tx);
            });
        });
    }

    fn save_individual(&mut self, index: usize, _tx: &mut Tx) {
        let (name, bytes) = match &self.file.phase {
            FilePhase::Ready { files, .. } => match files.get(index) {
                Some(file) => (file.name.clone(), file.bytes.clone()),
                None => return,
            },
            _ => return,
        };
        let id = self.file.id.clone();
        let op = self.begin_op();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            let outcome = save_verified(&id, &name, &bytes).await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.finish_save(outcome, tx);
            });
        });
    }

    fn save_archive(&mut self, tx: &mut Tx) {
        if self.file.busy || self.file.archive_preparing {
            return;
        }
        let entries = match &self.file.phase {
            FilePhase::Ready { files, .. } => files
                .iter()
                .map(|file| crate::archive::ArchiveEntry {
                    name: file.name.clone(),
                    bytes: file.bytes.clone(),
                })
                .collect::<Vec<_>>(),
            _ => return,
        };
        let id = self.file.id.clone();
        let op = self.begin_op();
        self.file.archive_preparing = true;
        tx.animated();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        platform::spawn(async move {
            platform::next_tick().await;
            let archive = match crate::archive::archive_files(&entries) {
                Ok(bytes) => bytes,
                Err(_) => {
                    handle.update(move |state, tx| {
                        if state.seq != op {
                            return;
                        }
                        state.file.archive_preparing = false;
                        state.file.status = Some(StatusMessage::error(model::error_message(
                            &platform::fallback_error(),
                        )));
                        tx.animated();
                    });
                    return;
                }
            };
            let outcome = save_verified(&id, "sendly.zip", &archive).await;
            handle.update(move |state, tx| {
                if state.seq != op {
                    return;
                }
                state.file.archive_preparing = false;
                state.finish_save(outcome, tx);
            });
        });
    }

    fn finish_save(&mut self, outcome: Result<(), SaveFailure>, tx: &mut Tx) {
        self.file.busy = false;
        self.file.archive_preparing = false;
        match outcome {
            Ok(()) => {
                self.file.status = Some(StatusMessage::info("Скачивание началось"));
            }
            Err(SaveFailure::Unavailable) => {
                self.set_unavailable(tx);
            }
            Err(SaveFailure::Message(message)) => {
                self.file.status = Some(StatusMessage::error(message));
            }
        }
        tx.animated();
    }
}

fn split_file_path(path: &str) -> (String, String) {
    let (before_hash, fragment) = match path.find('#') {
        Some(index) => (&path[..index], &path[index..]),
        None => (path, ""),
    };
    let id = before_hash
        .strip_prefix("/f/")
        .unwrap_or_default()
        .to_string();
    (id, fragment.to_string())
}

fn is_not_found(error: &ApiError) -> bool {
    error.status == Some(404) || error.code.as_deref() == Some("not_found")
}

fn is_wrong_password(error: &ApiError) -> bool {
    error.status == Some(401) || error.code.as_deref() == Some("access_denied")
}

async fn fetch_json<T: serde::de::DeserializeOwned>(
    request: FetchRequest,
    cancel: Option<CancelHandle>,
) -> Result<T, ApiError> {
    let response = platform::send(request, cancel).await?;
    if response.status != 200 {
        return Err(platform::error_from_response(&response));
    }
    serde_json::from_slice(&response.body).map_err(|_| platform::fallback_error())
}

async fn fetch_config() -> Result<Config, ApiError> {
    fetch_json(FetchRequest::get("/api/v1/config"), None).await
}

async fn load_file_data(id: &str) -> Result<(FileMetadata, Config), ApiError> {
    let metadata: FileMetadata =
        fetch_json(FetchRequest::get(format!("/api/v1/files/{id}")), None).await?;
    let config = fetch_config().await?;
    Ok((metadata, config))
}

struct UploadInput {
    by_code: bool,
    handles: Vec<FileHandle>,
    names_sizes: Vec<(String, u64)>,
    password: String,
    ttl_seconds: u64,
    max_file_size: u64,
}

struct UploadSuccess {
    link: String,
    code: Option<String>,
    files: Vec<ShareFile>,
    total_size: u64,
    expires_at: String,
    delete_token: String,
    file_id: String,
}

async fn read_input_files(
    handles: &[FileHandle],
    names_sizes: &[(String, u64)],
) -> Result<Vec<InputFile>, String> {
    let mut files = Vec::with_capacity(handles.len());
    for (index, handle) in handles.iter().enumerate() {
        let bytes = handle
            .read()
            .await
            .map_err(|_| model::error_message(&platform::fallback_error()))?;
        let name = names_sizes
            .get(index)
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| handle.name().to_string());
        files.push(InputFile { name, bytes });
    }
    Ok(files)
}

async fn perform_upload(
    handle: AppHandle<State>,
    op: u64,
    input: UploadInput,
) -> Result<UploadSuccess, String> {
    if !platform::crypto_available() {
        return Err(model::map_error(Some("crypto_unavailable"), None, None));
    }
    platform::next_tick().await;
    let inputs = read_input_files(&input.handles, &input.names_sizes).await?;
    let encrypted = crypto::encrypt_files(&inputs, &input.password, input.max_file_size as usize)
        .map_err(|error| model::map_error(Some(error.code()), None, None))?;
    let fragment = encrypted.fragment.clone();
    let body = encrypted.body;
    let mut recovery = if input.by_code {
        Some(
            recovery::create_recovery(&fragment, &input.password).map_err(|error| {
                model::error_message(&ApiError {
                    status: None,
                    code: Some(error.code().to_string()),
                    retry_after: None,
                })
            })?,
        )
    } else {
        None
    };
    let update_status = |message: &'static str, handle: &AppHandle<State>| {
        handle.update(move |state, tx| {
            if state.seq == op {
                state.upload.status = Some(StatusMessage::info(message));
                tx.animated();
            }
        });
    };
    update_status("Отправка…", &handle);
    platform::next_tick().await;
    let mut retried = false;
    loop {
        let mut headers = vec![
            (
                "Content-Type".to_string(),
                "application/octet-stream".to_string(),
            ),
            (
                "X-Sendly-Encryption".to_string(),
                crypto::ENCRYPTION.to_string(),
            ),
            ("X-Expires-In".to_string(), input.ttl_seconds.to_string()),
        ];
        if let Some(recovery) = &recovery {
            headers.push(("X-Recovery-ID".to_string(), recovery.id.clone()));
            headers.push(("X-Recovery-Capsule".to_string(), recovery.capsule.clone()));
        }
        let request = FetchRequest {
            method: "POST",
            path: "/api/v1/files".to_string(),
            headers,
            body: Some(body.clone()),
        };
        let response = platform::send(request, None)
            .await
            .map_err(|error| model::error_message(&error))?;
        if response.status == 409 && input.by_code && !retried {
            retried = true;
            update_status("Отправка…", &handle);
            platform::next_tick().await;
            recovery = Some(
                recovery::create_recovery(&fragment, &input.password).map_err(|error| {
                    model::error_message(&ApiError {
                        status: None,
                        code: Some(error.code().to_string()),
                        retry_after: None,
                    })
                })?,
            );
            continue;
        }
        if response.status != 201 {
            return Err(model::error_message(&platform::error_from_response(
                &response,
            )));
        }
        let uploaded: UploadResponse = serde_json::from_slice(&response.body)
            .map_err(|_| model::error_message(&platform::fallback_error()))?;
        let link = format!("{}{}", uploaded.share_url, fragment);
        let files: Vec<ShareFile> = input
            .names_sizes
            .iter()
            .map(|(name, size)| ShareFile {
                name: name.clone(),
                size: *size,
            })
            .collect();
        let total_size = files.iter().map(|file| file.size).sum();
        return Ok(UploadSuccess {
            link,
            code: recovery.as_ref().map(|recovery| recovery.code.clone()),
            files,
            total_size,
            expires_at: platform::format_expiry(&uploaded.file.expires_at),
            delete_token: uploaded.delete_token,
            file_id: uploaded.file.id,
        });
    }
}

async fn recover_code(code: &str, password: &str, id: &str) -> Result<(String, String), String> {
    if !platform::crypto_available() {
        return Err(model::map_error(Some("crypto_unavailable"), None, None));
    }
    let response = platform::send(
        FetchRequest::get(format!("/api/v1/files/{id}/recovery")),
        None,
    )
    .await
    .map_err(|error| model::error_message(&error))?;
    if response.status == 404 {
        return Err("Код не найден или срок доступа истек".to_string());
    }
    if response.status != 200 {
        return Err(model::error_message(&platform::error_from_response(
            &response,
        )));
    }
    let capsule: RecoveryResponse = serde_json::from_slice(&response.body)
        .map_err(|_| model::error_message(&platform::fallback_error()))?;
    platform::next_tick().await;
    let opened = recovery::open_recovery(code, password, &capsule.capsule).map_err(|error| {
        let message = match error {
            recovery::RecoveryError::InvalidCode => "Введите код из 10 символов".to_string(),
            _ => model::map_error(Some("recovery_failed"), None, None),
        };
        message
    })?;
    Ok((opened.id, opened.fragment))
}

struct DecryptInput {
    id: String,
    fragment: String,
    password: String,
    expected_size: u64,
    max_file_size: u64,
    cancel: CancelHandle,
}

async fn decrypt_transfer(
    handle: AppHandle<State>,
    op: u64,
    input: DecryptInput,
) -> DecryptOutcome {
    if !platform::crypto_available() {
        return DecryptOutcome::Crypto(CryptoError::CryptoUnavailable);
    }
    let config: Config = match fetch_json(
        FetchRequest::get("/api/v1/config"),
        Some(input.cancel.clone()),
    )
    .await
    {
        Ok(config) => config,
        Err(error) => return DecryptOutcome::Api(error),
    };
    if !model::config_available(&config) {
        return DecryptOutcome::Crypto(CryptoError::CryptoUnavailable);
    }
    let response = match platform::send(
        FetchRequest::get(format!("/api/v1/files/{}/download", input.id)),
        Some(input.cancel.clone()),
    )
    .await
    {
        Ok(response) => response,
        Err(error) => return DecryptOutcome::Api(error),
    };
    if response.status == 404 {
        return DecryptOutcome::Unavailable;
    }
    if response.status != 200 {
        return DecryptOutcome::Api(platform::error_from_response(&response));
    }
    if response.body.len() as u64 != input.expected_size
        || input.expected_size > config.max_ciphertext_size
    {
        return DecryptOutcome::Crypto(CryptoError::DecryptionFailed);
    }
    let fragment = input.fragment.clone();
    let password = input.password.clone();
    let max_file_size = input.max_file_size;
    handle.update(move |state, tx| {
        if state.seq == op {
            if let FilePhase::Working = state.file.phase {
                state.file.phase = FilePhase::Working;
                tx.animated();
            }
        }
    });
    platform::next_tick().await;
    let decrypted =
        crypto::decrypt_file(&response.body, &fragment, &password, max_file_size as usize);
    match decrypted {
        Ok(Decrypted::Single { name, bytes, .. }) => {
            DecryptOutcome::Ready(vec![ReadyFile { name, bytes }])
        }
        Ok(Decrypted::Multiple { files, .. }) => DecryptOutcome::Ready(
            files
                .into_iter()
                .map(|file| ReadyFile {
                    name: file.name,
                    bytes: file.bytes,
                })
                .collect(),
        ),
        Err(error) => DecryptOutcome::Crypto(error),
    }
}

enum SaveFailure {
    Unavailable,
    Message(String),
}

async fn save_verified(id: &str, name: &str, bytes: &[u8]) -> Result<(), SaveFailure> {
    let response = platform::send(FetchRequest::get(format!("/api/v1/files/{id}")), None)
        .await
        .map_err(|error| SaveFailure::Message(model::error_message(&error)))?;
    if response.status == 404 {
        return Err(SaveFailure::Unavailable);
    }
    if response.status != 200 {
        return Err(SaveFailure::Message(model::error_message(
            &platform::error_from_response(&response),
        )));
    }
    let metadata: FileMetadata = serde_json::from_slice(&response.body)
        .map_err(|_| SaveFailure::Message(model::error_message(&platform::fallback_error())))?;
    if metadata.encryption != crypto::ENCRYPTION {
        return Err(SaveFailure::Message(model::map_error(
            Some("encryption_mismatch"),
            None,
            None,
        )));
    }
    platform::save_file(name, bytes);
    Ok(())
}

async fn save_legacy_transfer(
    id: String,
    token: Option<String>,
    metadata: FileMetadata,
) -> Result<(), SaveFailure> {
    let check = platform::send(FetchRequest::get(format!("/api/v1/files/{id}")), None)
        .await
        .map_err(|error| SaveFailure::Message(model::error_message(&error)))?;
    if check.status == 404 {
        return Err(SaveFailure::Unavailable);
    }
    if check.status != 200 {
        return Err(SaveFailure::Message(model::error_message(
            &platform::error_from_response(&check),
        )));
    }
    let mut request = FetchRequest::get(format!("/api/v1/files/{id}/download"));
    if let Some(token) = token {
        request = request.with_header("Authorization", format!("Bearer {token}"));
    }
    let response = platform::send(request, None)
        .await
        .map_err(|error| SaveFailure::Message(model::error_message(&error)))?;
    if response.status == 404 {
        return Err(SaveFailure::Unavailable);
    }
    if response.status != 200 {
        return Err(SaveFailure::Message(model::error_message(
            &platform::error_from_response(&response),
        )));
    }
    if response.body.len() as u64 != metadata.size {
        return Err(SaveFailure::Message(model::error_message(
            &platform::fallback_error(),
        )));
    }
    platform::save_file(&metadata.name, &response.body);
    Ok(())
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    crate::locale::set(state.english);
    let palette = Palette::new(cx.system_dark());
    cx.foreground(palette.ink);
    cx.press_cursor(rune::Cursor::Pointer);
    let (window_width, _) = cx.window_size();
    let root = if window_width > ui::DESKTOP_BREAKPOINT {
        desktop_view(state, window_width, &palette)
    } else {
        mobile_view(state, window_width, &palette)
    };
    let root = with_upload_drop(root, state);
    let root =
        if upload_drop_enabled(state) && !state.upload.files.is_empty() && window_width > 1020.0 {
            root.child(selected_files(state, &palette).w(240.0).anchored(
                "primary-form",
                rune::Side::Right,
                rune::Align::Start,
                16.0,
            ))
        } else {
            root
        };
    let root = if state.upload.ttl_open && upload_drop_enabled(state) {
        root.child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(Color::TRANSPARENT)
                .on_press(|state: &mut State, tx: &mut Tx| {
                    state.upload.ttl_open = false;
                    tx.animated();
                }),
        )
        .child(ttl_menu(state, &palette))
    } else {
        root
    };
    let empty_required = match state.required_password {
        Some("upload-password") => state.upload.password.char_count() == 0,
        Some("receive-password") => state.receive.password.char_count() == 0,
        Some("file-password") => state.file.password.char_count() == 0,
        _ => false,
    };
    let root = if empty_required {
        root.child(
            el().key("required-password")
                .role("alert")
                .anchored(
                    state.required_password.unwrap(),
                    rune::Side::Top,
                    rune::Align::Center,
                    8.0,
                )
                .px(10.0)
                .py(6.0)
                .radius(6.0)
                .fill(palette.field_fill())
                .box_shadows_slice(&palette.field_shadows(true))
                .child(
                    text("Заполните это поле")
                        .font(Palette::small())
                        .color(palette.ink),
                ),
        )
    } else {
        root
    };
    let root = with_notifications(root, state, &palette, window_width);
    let root = with_language(root, state, &palette);
    let root = with_delete_dialog(root, state, &palette);
    interaction_motion(root).busy(state.is_busy())
}

fn upload_drop_enabled(state: &State) -> bool {
    !state.deleted
        && state.share.is_none()
        && matches!(state.route, Route::Upload | Route::UploadCode)
        && !state.upload.busy
}

fn with_upload_drop(mut root: El, state: &State) -> El {
    if upload_drop_enabled(state) {
        root = root
            .on_drop_file_handles(|state: &mut State, files: &[FileHandle], tx: &mut Tx| {
                if state.config_ready() {
                    state.upload.drop_hover = false;
                    state.add_handles(files, tx);
                }
            })
            .accepts_files(|_| true)
            .on_drop_hover(|state: &mut State, over: bool, tx: &mut Tx| {
                if state.upload.drop_hover != over {
                    state.upload.drop_hover = over;
                    tx.animated();
                }
            });
    }
    root
}

fn with_delete_dialog(mut root: El, state: &State, palette: &Palette) -> El {
    if let Some(share) = &state.share {
        if share.delete_dialog {
            root = root.child(delete_dialog_view(share, palette));
        }
    }
    root
}

impl State {
    fn is_busy(&self) -> bool {
        self.upload.busy
            || self.receive.busy
            || self.file.busy
            || matches!(self.file.phase, FilePhase::Working)
            || self.file.archive_preparing
    }
}

fn route_content(state: &State, palette: &Palette, window_width: f32) -> El {
    if state.deleted {
        return deleted_view(palette, window_width);
    }
    if let Some(share) = &state.share {
        return share_view(share, palette, window_width);
    }
    match &state.route {
        Route::Upload | Route::UploadCode => upload_view(state, palette, window_width),
        Route::Receive | Route::ReceiveCode => receive_view(state, palette, window_width),
        Route::File { .. } => file_view(state, palette, window_width),
        Route::NotFound => not_found_view(palette, window_width),
    }
}

fn desktop_view(state: &State, window_width: f32, palette: &Palette) -> El {
    let page_width = ui::page_width(window_width);
    let sidebar_width = ui::sidebar_width(window_width).max(244.0);
    let content = route_content(state, palette, window_width)
        .key(format!(
            "screen-{:?}-{}",
            state.route,
            state.share.is_some()
        ))
        .transition(rune::Transition::opacity());
    col()
        .w_full()
        .h_full()
        .fill(palette.canvas)
        .items_center()
        .child(
            row()
                .w(page_width)
                .h_full()
                .child(sidebar_view(state, sidebar_width, palette))
                .child(desktop_content(content))
                .child(el().w(sidebar_width)),
        )
        .child(desktop_github_link(window_width, palette))
}

fn desktop_content(content: El) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(ui::CONTENT_MAX_WIDTH)
                .min_h_frac(1.0)
                .shrink_by(0.0)
                .pt(81.0)
                .pb(64.0)
                .px(20.0)
                .gap(20.0)
                .child(content),
        )
}

fn mobile_view(state: &State, window_width: f32, palette: &Palette) -> El {
    let content = route_content(state, palette, window_width)
        .key(format!(
            "screen-{:?}-{}",
            state.route,
            state.share.is_some()
        ))
        .transition(rune::Transition::opacity());
    col()
        .w_full()
        .h_full()
        .fill(palette.canvas)
        .child(narrow_header_view(state, palette))
        .child(mobile_content(content))
}

fn mobile_content(content: El) -> El {
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(ui::CONTENT_MAX_WIDTH)
                .min_h_frac(1.0)
                .shrink_by(0.0)
                .pt(32.0)
                .pb(24.0)
                .px(ui::GUTTER)
                .gap(16.0)
                .child(content),
        )
}

#[derive(Clone, Copy)]
struct NavItem<'a> {
    key: &'a str,
    label: &'a str,
    active: bool,
    index: Option<usize>,
}

impl<'a> NavItem<'a> {
    fn new(key: &'a str, label: &'a str, active: bool) -> Self {
        Self {
            key,
            label,
            active,
            index: None,
        }
    }

    fn desktop(mut self, index: usize) -> Self {
        self.index = Some(index);
        self
    }
}

static SENDLY_ICON: rune::Icon = rune::Icon::svg("sendly", include_str!("../web/sendly-logo.svg"));

static GITHUB_ICON: rune::Icon = rune::Icon::svg(
    "github",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"/></svg>"#,
);

fn github_link(palette: &Palette, icon_size: f32) -> El {
    el().key("github")
        .href(GITHUB_URL)
        .label(crate::locale::translate("Sendly на GitHub"))
        .focusable(true)
        .w(ui::GITHUB_BUTTON_SIZE)
        .h(ui::GITHUB_BUTTON_SIZE)
        .radius(ui::GITHUB_BUTTON_SIZE / 2.0)
        .center()
        .fill(Color::TRANSPARENT)
        .focus_ring(2.0, 2.0, palette.accent)
        .focus_ring_radius(ui::GITHUB_BUTTON_SIZE / 2.0)
        .child(rune::icon(&GITHUB_ICON, icon_size).color(palette.ink))
}

fn desktop_github_link(window_width: f32, palette: &Palette) -> El {
    let page_offset = ((window_width - ui::page_width(window_width)) / 2.0).max(0.0);
    let left = window_width - page_offset - ui::GITHUB_CORNER_INSET - ui::GITHUB_BUTTON_SIZE;
    github_link(palette, ui::GITHUB_CORNER_ICON_SIZE).absolute(left, ui::GITHUB_CORNER_INSET)
}

fn menu_line(key: &str, (top, angle): (f32, f32), palette: &Palette) -> El {
    let left = (ui::MENU_BUTTON_SIZE - ui::MENU_LINE_WIDTH) / 2.0;
    el().key(key)
        .absolute(left, top)
        .w(ui::MENU_LINE_WIDTH)
        .h(ui::MENU_LINE_HEIGHT)
        .fill(palette.ink)
        .rotate(angle)
        .rotate_motion(rune::Curve::tween(0.2, rune::Easing::EASE_OUT))
}

fn menu_line_layout(open: bool) -> (f32, f32, f32, f32) {
    if open {
        let angle = std::f32::consts::FRAC_PI_4;
        (ui::MENU_LINE_TOP, ui::MENU_LINE_TOP, angle, -angle)
    } else {
        (
            ui::MENU_LINE_TOP - ui::MENU_LINE_OFFSET,
            ui::MENU_LINE_TOP + ui::MENU_LINE_OFFSET,
            0.0,
            0.0,
        )
    }
}

fn menu_label(open: bool) -> &'static str {
    if open {
        "Закрыть меню"
    } else {
        "Открыть меню"
    }
}

fn menu_toggle(state: &State, palette: &Palette) -> El {
    let open = state.menu_open;
    let (top, bottom, top_angle, bottom_angle) = menu_line_layout(open);
    el().key("menu")
        .role("button")
        .focusable(true)
        .label(crate::locale::translate(menu_label(open)))
        .expanded(open)
        .w(ui::MENU_BUTTON_SIZE)
        .h(ui::MENU_BUTTON_SIZE)
        .fill(Color::TRANSPARENT)
        .focus_ring(2.0, 2.0, palette.accent)
        .focus_ring_radius(ui::CONTROL_RADIUS)
        .child(menu_line("menu-line-top", (top, top_angle), palette))
        .child(menu_line(
            "menu-line-bottom",
            (bottom, bottom_angle),
            palette,
        ))
        .on_press(|state: &mut State, tx: &mut Tx| {
            state.menu_open = !state.menu_open;
            state.upload.ttl_open = false;
            tx.animated();
        })
}

fn narrow_topbar(state: &State, palette: &Palette) -> El {
    row()
        .w_full()
        .h(ui::TOPBAR_HEIGHT)
        .pl(ui::GUTTER)
        .pr(ui::HEADER_CONTROL_RIGHT_INSET)
        .items_center()
        .justify_between()
        .child(narrow_brand(palette))
        .child(narrow_controls(state, palette))
}

fn narrow_brand(palette: &Palette) -> El {
    row()
        .gap(12.0)
        .items_center()
        .child(rune::icon(&SENDLY_ICON, 25.0).color(palette.ink))
        .child(
            text("SENDLY")
                .font(Palette::mobile_brand())
                .color(palette.ink),
        )
}

fn narrow_controls(state: &State, palette: &Palette) -> El {
    row()
        .gap(ui::HEADER_CONTROL_GAP)
        .items_center()
        .child(github_link(palette, ui::GITHUB_ICON_SIZE))
        .child(menu_toggle(state, palette))
}

fn brand_text(palette: &Palette) -> El {
    row()
        .h(20.0)
        .gap(12.0)
        .items_center()
        .child(rune::icon(&SENDLY_ICON, 25.0).color(palette.ink))
        .child(text("SENDLY").font(Palette::brand()).color(palette.ink))
}

fn sidebar_view(state: &State, width: f32, palette: &Palette) -> El {
    col()
        .w(width)
        .h_full()
        .pt(ui::DESKTOP_EDGE)
        .pb(ui::DESKTOP_EDGE)
        .pl(ui::DESKTOP_EDGE)
        .pr(ui::GUTTER)
        .gap(32.0)
        .child(brand_text(palette))
        .child(sidebar_nav(state, palette))
}

const SCREENS: [(&str, &str, &str); 4] = [
    ("nav-upload", "Отправить по ссылке", "/"),
    ("nav-upload-code", "Отправить по коду", "/#send-code"),
    ("nav-receive", "Получить по ссылке", "/#receive"),
    ("nav-receive-code", "Получить по коду", "/#receive-code"),
];

fn sidebar_nav(state: &State, palette: &Palette) -> El {
    col().children(
        SCREENS
            .iter()
            .enumerate()
            .map(|(index, &(key, label, url))| {
                let active = state.route == validation::parse_app_url(url);
                let item = NavItem::new(key, label, active).desktop(index + 1);
                desktop_nav_button(item, palette)
                    .on_press(move |state: &mut State, tx: &mut Tx| state.navigate(url, tx))
            }),
    )
}

fn narrow_header_view(state: &State, palette: &Palette) -> El {
    let mut header = col().w_full().child(narrow_topbar(state, palette));
    if state.menu_open {
        header = header.child(sidebar_nav(state, palette).px(ui::GUTTER).pb(12.0));
    }
    header.child(el().w_full().h(1.0).fill(palette.border))
}

fn clickable_nav(item: NavItem<'_>, palette: &Palette) -> El {
    el().key(item.key)
        .role("button")
        .press_scale(0.985)
        .focusable(true)
        .label(crate::locale::translate(item.label))
        .radius(ui::CONTROL_RADIUS)
        .fill(Color::TRANSPARENT)
        .focus_ring(2.0, 2.0, palette.accent)
        .focus_ring_radius(ui::CONTROL_RADIUS)
}

fn nav_colors(active: bool, palette: &Palette) -> (Color, Color) {
    let ink = if active { palette.ink } else { palette.muted };
    let number = if active { palette.ink } else { palette.faint };
    (ink, number)
}

fn desktop_nav_button(item: NavItem<'_>, palette: &Palette) -> El {
    let (ink, number_ink) = nav_colors(item.active, palette);
    let index = ui::nav_index(item.index.unwrap_or(0));
    let index_text = text(index)
        .a11y_hidden()
        .font(Palette::sidebar_nav())
        .color(number_ink)
        .text_color_motion(rune::Curve::tween(0.15, rune::Easing::EASE))
        .group_color(palette.ink);
    let label_text = text(item.label.to_string())
        .font(Palette::sidebar_nav())
        .color(ink)
        .text_color_motion(rune::Curve::tween(0.15, rune::Easing::EASE))
        .group_color(palette.ink);
    clickable_nav(item, palette)
        .hover_group()
        .h(ui::SIDEBAR_NAV_STEP)
        .center_y()
        .gap(10.0)
        .child(index_text)
        .child(label_text)
}

fn upload_view(state: &State, palette: &Palette, window_width: f32) -> El {
    let by_code = state.route == Route::UploadCode;
    let title = if by_code {
        "Отправить по коду"
    } else {
        "Отправить по ссылке"
    };
    let mut children = vec![ui::heading(title, palette, window_width)];
    match &state.config {
        ConfigState::Loading => {}
        ConfigState::Failed(message) => {
            children.push(ui::inline_error(message, palette).role("alert"));
            children.push(
                ui::secondary_button("config-retry", "Повторить", palette)
                    .on_press(|state: &mut State, tx: &mut Tx| state.retry_config(tx)),
            );
        }
        ConfigState::Ready(config) => {
            let limit =
                validation::format_size(config.max_file_size.min(crypto::MAX_TOTAL_SIZE as u64));
            let limits = format!("До 10 файлов, общий размер до {limit}");
            let _ = limits;
        }
    }
    let mut upload_card = Vec::new();
    let ready = state.config_ready();
    let busy = state.upload.busy;
    let disabled = !ready || busy;
    let picker_label = if state.upload.drop_hover {
        "Отпустите файлы, чтобы добавить"
    } else if state.upload.files.is_empty() {
        "Выберите файлы или перетащите их сюда"
    } else {
        "Добавить файлы"
    };
    let picker_border = if state.upload.drop_hover {
        palette.accent
    } else {
        palette.border
    };
    let picker_fill = if state.upload.drop_hover {
        palette.surface_hover
    } else {
        palette.surface
    };
    let picker = ui::secondary_button("pick-files", picker_label, palette)
        .h(56.0)
        .fill(picker_fill)
        .border(1.0, picker_border)
        .border_dash(6.0, 4.0)
        .hover_border(palette.border_strong)
        .disabled(disabled)
        .on_press(|state: &mut State, tx: &mut Tx| state.pick_files(tx));
    let mut picker_content = Vec::new();
    if let Some(config) = state.config_ref() {
        picker_content.push(ui::muted_text(
            format!(
                "До 10 файлов, общий размер до {}",
                validation::format_size(config.max_file_size.min(crypto::MAX_TOTAL_SIZE as u64))
            ),
            palette,
        ));
    }
    picker_content.push(picker);
    upload_card.push(col().w_full().gap(8.0).children(picker_content));
    let password = password_field(
        "upload-password",
        &state.upload.password,
        if by_code {
            "Пароль (обязательно)"
        } else {
            "Пароль (необязательно)"
        },
        "••••••••••••",
        password_invalid_upload(state),
        disabled,
        palette,
        |state: &mut State| &mut state.upload.password,
        |state: &mut State, tx: &mut Tx| state.submit_upload(tx),
        |state: &mut State, tx: &mut Tx| {
            state.upload.password.toggle_visibility();
            tx.animated();
        },
    );
    let ttl = ttl_picker(state, palette);
    if window_width >= 520.0 {
        upload_card.push(
            row()
                .w_full()
                .gap(16.0)
                .items_center()
                .child(ttl.w(134.0).shrink_by(0.0))
                .child(password.grow(1.0).min_w(0.0).shrink()),
        );
    } else {
        upload_card.push(ttl);
        upload_card.push(password);
    }
    let password_too_long = state.upload.password.char_count() > crypto::PASSWORD_MAX_CHARS;
    if password_too_long {
        upload_card.push(ui::inline_error(
            &validation::ValidationError::PasswordTooLong {
                max_chars: crypto::PASSWORD_MAX_CHARS,
            }
            .message(),
            palette,
        ));
    }
    upload_card.push(
        ui::primary_button(
            "upload-submit",
            if by_code {
                "Создать код"
            } else {
                "Создать ссылку"
            },
            palette,
        )
        .disabled(disabled)
        .on_press(|state: &mut State, tx: &mut Tx| state.submit_upload(tx)),
    );
    children.push(ui::form(upload_card, palette));
    if window_width <= 1020.0 && !state.upload.files.is_empty() {
        children.push(selected_files(state, palette));
    }

    col().w_full().gap(16.0).children(children)
}

fn password_invalid_upload(state: &State) -> bool {
    state.upload.password.char_count() > crypto::PASSWORD_MAX_CHARS
}

fn file_row(file: &SelectedFile, index: usize, disabled: bool, palette: &Palette) -> El {
    row()
        .key(format!("selected-file-{index}"))
        .w_full()
        .items_center()
        .gap(8.0)
        .padding(8.0)
        .radius(ui::ROW_RADIUS)
        .fill(palette.surface_hover)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(file.name.clone())
                        .font(Palette::body())
                        .color(palette.ink)
                        .wrap_anywhere(),
                )
                .child(
                    text(validation::format_size(file.size))
                        .font(Palette::small())
                        .color(palette.muted),
                ),
        )
        .child(
            ui::neutral_button("remove-file", "Убрать", palette)
                .h(32.0)
                .px(10.0)
                .shrink_by(0.0)
                .hover_fill(palette.surface)
                .label(crate::locale::translate(format!("Убрать {}", file.name)))
                .disabled(disabled)
                .on_press(move |state: &mut State, tx: &mut Tx| state.remove_file(index, tx)),
        )
}

static FILTER_ICON: rune::Icon = rune::Icon {
    name: "ttl-filter",
    view: 16.0,
    body: r#"<path fill="none" d="M8.22224 8.22236H13.5556M8.22224 5.55569H11.7778M8.22224 2.88902H10M2.66669 11.1112L5.11113 13.5557L7.55558 11.1112M5.11113 13.5557L5.11113 2.44458" stroke="currentColor" stroke-linecap="square"/>"#,
};
static CHECK_ICON: rune::Icon = rune::Icon {
    name: "ttl-check",
    view: 16.0,
    body: r#"<path fill="none" d="M3.53564 8.17857L6.39279 11.75L12.4642 4.25" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn ttl_picker(state: &State, palette: &Palette) -> El {
    let (options, _) = state.ttl_options();
    let current = options
        .iter()
        .find(|(seconds, _)| *seconds == state.upload.ttl_seconds)
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let disabled = !state.config_ready() || state.upload.busy;
    let trigger = row()
        .key("ttl-trigger")
        .role("combobox")
        .focusable(true)
        .label(crate::locale::translate("Срок хранения"))
        .a11y_value(current.clone())
        .h(ui::INPUT_HEIGHT)
        .w(134.0)
        .px(12.0)
        .gap(12.0)
        .radius(ui::INPUT_RADIUS)
        .fill(palette.field_fill())
        .hover_fill(palette.field_hover())
        .box_shadows_slice(&palette.field_shadows(false))
        .focus_ring(2.0, 2.0, palette.accent)
        .focus_ring_radius(ui::INPUT_RADIUS)
        .items_center()
        .has_popup(rune::HasPopup::Listbox)
        .expanded(state.upload.ttl_open)
        .controls("ttl-options")
        .disabled(disabled)
        .on_press(|state: &mut State, tx: &mut Tx| state.toggle_ttl(tx))
        .on_key(|state: &mut State, event: &KeyEvent, tx: &mut Tx| state.ttl_key(event, tx))
        .child(rune::icon(&FILTER_ICON, 16.0).color(palette.placeholder()))
        .child(text(current).font(Palette::field()).color(palette.ink));
    col()
        .w_full()
        .gap(6.0)
        .items_start()
        .child(
            text("Срок хранения")
                .font(Palette::label())
                .color(palette.ink),
        )
        .child(trigger)
}

fn ttl_menu(state: &State, palette: &Palette) -> El {
    let (options, _) = state.ttl_options();
    let items = options
        .into_iter()
        .enumerate()
        .map(|(index, (seconds, label))| {
            let selected = seconds == state.upload.ttl_seconds;
            let highlighted = index == state.upload.ttl_highlight;
            let item = row()
                .key(format!("ttl-option-{index}"))
                .role("option")
                .label(crate::locale::translate(label.clone()))
                .checked(selected)
                .w_full()
                .h(28.0)
                .pl(12.0)
                .pr(6.0)
                .items_center()
                .justify_between()
                .radius(ui::CONTROL_RADIUS)
                .fill(if highlighted {
                    palette.field_hover()
                } else {
                    palette.field_fill()
                })
                .on_hover(move |state: &mut State| state.upload.ttl_highlight = index)
                .on_press(move |state: &mut State, tx: &mut Tx| state.choose_ttl(index, tx))
                .child(text(label).font(Palette::menu_item()).color(palette.ink));
            if selected {
                item.child(
                    el().w(16.0)
                        .h(16.0)
                        .center()
                        .child(rune::icon(&CHECK_ICON, 14.0).color(palette.ink)),
                )
            } else {
                item
            }
        })
        .collect::<Vec<_>>();
    col()
        .key("ttl-options")
        .role("listbox")
        .label(crate::locale::translate("Срок хранения"))
        .anchored("ttl-trigger", rune::Side::Bottom, rune::Align::Start, 6.0)
        .w(160.0)
        .gap(2.0)
        .padding(4.0)
        .radius(ui::INPUT_RADIUS)
        .fill(palette.field_fill())
        .box_shadows_slice(&palette.field_shadows(true))
        .children(items)
}

#[allow(clippy::too_many_arguments)]
fn password_field(
    key: &'static str,
    secret: &rune::SecretInput,
    label: &str,
    placeholder: &str,
    invalid: bool,
    disabled: bool,
    palette: &Palette,
    access: fn(&mut State) -> &mut rune::SecretInput,
    submit: fn(&mut State, &mut Tx),
    toggle: fn(&mut State, &mut Tx),
) -> El {
    let input = ui::style_input(
        secret_input(secret, Palette::field())
            .autofill(if key == "upload-password" {
                rune::Autofill::NewPassword
            } else {
                rune::Autofill::CurrentPassword
            })
            .single_line()
            .key(key)
            .label(crate::locale::translate(label.to_string()))
            .placeholder(placeholder.to_string(), palette.placeholder())
            .invalid(invalid)
            .disabled(disabled)
            .on_secret_edit(access)
            .on_input_change(move |state: &mut State, _tx: &mut Tx| {
                state.required_password = None;
                match key {
                    "upload-password" => state.upload.status = None,
                    "receive-password" => {
                        state.receive.password_invalid = false;
                        state.receive.status = None;
                    }
                    _ => {
                        state.file.password_invalid = false;
                        state.file.status = None;
                    }
                }
            })
            .on_submit(submit),
        invalid,
        palette,
    )
    .w_full()
    .pr(84.0);
    let revealed = secret.is_revealed();
    let toggle_label = if revealed {
        "Скрыть пароль"
    } else {
        "Показать пароль"
    };
    let toggle_text = if revealed {
        "Скрыть"
    } else {
        "Показать"
    };
    col()
        .w_full()
        .gap(6.0)
        .child(
            text(label.to_string())
                .font(Palette::section())
                .color(palette.ink),
        )
        .child(
            row().w_full().child(input).child(
                el().key("password-toggle")
                    .role("button")
                    .press_scale(0.985)
                    .focusable(true)
                    .pin(None, Some(8.0), Some(8.0), None)
                    .h(24.0)
                    .px(8.0)
                    .radius(4.0)
                    .center()
                    .hover_group()
                    .hover_fill(palette.field_hover())
                    .focus_ring(2.0, 1.0, palette.accent)
                    .label(crate::locale::translate(toggle_label))
                    .child(
                        text(toggle_text)
                            .font(Palette::password_action())
                            .color(palette.muted)
                            .group_color(palette.ink),
                    )
                    .disabled(disabled)
                    .on_press(toggle),
            ),
        )
}

fn receive_view(state: &State, palette: &Palette, window_width: f32) -> El {
    let by_code = state.route == Route::ReceiveCode;
    let title = if by_code {
        "Получить по коду"
    } else {
        "Получить по ссылке"
    };
    let mut children = vec![ui::heading(title, palette, window_width)];
    children.push(if by_code {
        receive_code_card(state, palette)
    } else {
        receive_link_card(state, palette)
    });

    col().w_full().gap(16.0).children(children)
}

fn receive_link_card(state: &State, palette: &Palette) -> El {
    let disabled = state.receive.busy;
    let link_input = ui::style_input(
        text_input(&state.receive.link_edit, Palette::field())
            .single_line()
            .key("receive-link")
            .label(crate::locale::translate("Ссылка на файлы"))
            .placeholder("https://sendly.vexner.tech/f/...", palette.placeholder())
            .invalid(state.receive.link_invalid)
            .disabled(disabled)
            .on_edit(|state: &mut State| &mut state.receive.link_edit)
            .on_input_change(|state: &mut State, _tx: &mut Tx| {
                state.receive.link_invalid = false;
                state.receive.status = None;
            })
            .on_submit(|state: &mut State, tx: &mut Tx| state.queue_receive_link(tx)),
        state.receive.link_invalid,
        palette,
    )
    .w_full();
    ui::form(
        vec![
            col()
                .w_full()
                .gap(6.0)
                .child(ui::section_title("Ссылка", palette))
                .child(link_input)
                .child(field_error(
                    state.receive.link_invalid,
                    state.receive.status.as_ref(),
                    palette,
                )),
            ui::primary_button("receive-link-open", "Продолжить", palette)
                .disabled(disabled)
                .on_press(|state: &mut State, tx: &mut Tx| state.queue_receive_link(tx)),
        ],
        palette,
    )
}

fn receive_code_card(state: &State, palette: &Palette) -> El {
    let disabled = state.receive.busy;
    let code_input = ui::style_input(
        text_input(&state.receive.code_edit, Palette::field())
            .single_line()
            .key("receive-code")
            .label(crate::locale::translate("Код получения"))
            .placeholder("XXXXX-XXXXX", palette.placeholder())
            .invalid(state.receive.code_invalid)
            .disabled(disabled)
            .on_edit(|state: &mut State| &mut state.receive.code_edit)
            .on_input_change(|state: &mut State, _tx: &mut Tx| {
                state.receive.code_invalid = false;
                state.receive.status = None;
            })
            .on_submit(|state: &mut State, tx: &mut Tx| state.submit_receive_code(tx)),
        state.receive.code_invalid,
        palette,
    )
    .w_full();
    let code_password = password_field(
        "receive-password",
        &state.receive.password,
        "Пароль",
        "••••••••••••",
        state.receive.password_invalid,
        disabled,
        palette,
        |state: &mut State| &mut state.receive.password,
        |state: &mut State, tx: &mut Tx| state.submit_receive_code(tx),
        |state: &mut State, tx: &mut Tx| {
            state.receive.password.toggle_visibility();
            tx.animated();
        },
    );
    ui::form(
        vec![
            col()
                .w_full()
                .gap(6.0)
                .child(ui::section_title("Код", palette))
                .child(code_input)
                .child(field_error(
                    state.receive.code_invalid,
                    state.receive.status.as_ref(),
                    palette,
                )),
            col()
                .w_full()
                .gap(6.0)
                .child(code_password)
                .child(field_error(
                    state.receive.password_invalid,
                    state.receive.status.as_ref(),
                    palette,
                )),
            ui::primary_button("receive-code-submit", "Продолжить", palette)
                .disabled(disabled)
                .on_press(|state: &mut State, tx: &mut Tx| state.submit_receive_code(tx)),
        ],
        palette,
    )
}

fn file_view(state: &State, palette: &Palette, window_width: f32) -> El {
    let file = &state.file;
    let mut children = Vec::new();
    match &file.phase {
        FilePhase::Loading => {
            children.push(ui::heading("Получение файла", palette, window_width));
        }
        FilePhase::Unavailable => {
            children.push(ui::heading("Файл недоступен", palette, window_width));

            children.push(
                ui::primary_button("unavailable-home", "На главную", palette)
                    .on_press(|state: &mut State, tx: &mut Tx| state.go_upload(tx)),
            );
        }
        FilePhase::E2eeLocked => {
            children.push(ui::heading("Получение файла", palette, window_width));

            let password = password_field(
                "file-password",
                &file.password,
                "Пароль",
                "••••••••••••",
                file.password_invalid,
                false,
                palette,
                |state: &mut State| &mut state.file.password,
                |state: &mut State, tx: &mut Tx| state.submit_file_password(tx),
                |state: &mut State, tx: &mut Tx| {
                    state.file.password.toggle_visibility();
                    tx.animated();
                },
            );
            children.push(ui::card(
                vec![
                    password,
                    ui::primary_button("file-unlock", "Получить", palette)
                        .on_press(|state: &mut State, tx: &mut Tx| state.submit_file_password(tx)),
                ],
                palette,
            ));
        }
        FilePhase::LegacyLocked => {
            children.push(ui::heading("Получение файла", palette, window_width));
            if let Some(metadata) = &file.metadata {
                children.push(ui::card(
                    vec![
                        metadata_summary(metadata, file, palette),
                        password_field(
                            "file-password",
                            &file.password,
                            "Пароль",
                            "••••••••••••",
                            file.password_invalid,
                            file.busy,
                            palette,
                            |state: &mut State| &mut state.file.password,
                            |state: &mut State, tx: &mut Tx| state.submit_file_password(tx),
                            |state: &mut State, tx: &mut Tx| {
                                state.file.password.toggle_visibility();
                                tx.animated();
                            },
                        ),
                        ui::primary_button("file-unlock", "Получить", palette)
                            .disabled(file.busy)
                            .on_press(|state: &mut State, tx: &mut Tx| {
                                state.submit_file_password(tx)
                            }),
                    ],
                    palette,
                ));
            }
        }
        FilePhase::LegacyReady => {
            children.push(ui::heading("Файл готов", palette, window_width));
            if let Some(metadata) = &file.metadata {
                children.push(ui::card(
                    vec![
                        metadata_summary(metadata, file, palette),
                        ui::primary_button("legacy-download", "Скачать файл", palette)
                            .disabled(file.busy)
                            .on_press(|state: &mut State, tx: &mut Tx| state.save_legacy_file(tx)),
                    ],
                    palette,
                ));
            }
        }
        FilePhase::Working => {
            children.push(ui::heading("Получение файла", palette, window_width));
            children.push(
                ui::neutral_button("file-cancel", "Отмена", palette)
                    .on_press(|state: &mut State, tx: &mut Tx| state.cancel_file(tx)),
            );
        }
        FilePhase::Ready { files, total_size } => {
            let heading_text = if files.len() == 1 {
                "Файл готов"
            } else {
                "Файлы готовы"
            };
            children.push(ui::heading(heading_text, palette, window_width));

            let metadata = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text(format!("Размер: {}", validation::format_size(*total_size)))
                        .font(Palette::body())
                        .color(palette.ink)
                        .wrap(),
                )
                .child(
                    text(format!("Срок доступа: {}", file.expires_label))
                        .font(Palette::body())
                        .color(palette.ink)
                        .wrap(),
                );
            let mut header = row()
                .w_full()
                .gap(16.0)
                .items_start()
                .justify_between()
                .child(metadata);
            if files.len() > 1 {
                header = header.child(
                    ui::primary_button("download-archive", "Скачать все", palette)
                        .w(144.0)
                        .shrink_by(0.0)
                        .disabled(file.archive_preparing)
                        .on_press(|state: &mut State, tx: &mut Tx| state.save_archive(tx)),
                );
            }
            let mut ready_card = vec![header];
            for (index, ready_file) in files.iter().enumerate() {
                let size = ready_file.bytes.len() as u64;
                ready_card.push(
                    row()
                        .key(format!("ready-file-{index}"))
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .padding(8.0)
                        .radius(ui::ROW_RADIUS)
                        .fill(palette.surface_hover)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    text(ready_file.name.clone())
                                        .font(Palette::body())
                                        .color(palette.ink)
                                        .wrap_anywhere(),
                                )
                                .child(
                                    text(validation::format_size(size))
                                        .font(Palette::small())
                                        .color(palette.muted),
                                ),
                        )
                        .child(
                            ui::secondary_button("download-file", "Скачать", palette)
                                .label(crate::locale::translate(format!(
                                    "Скачать: {}",
                                    ready_file.name
                                )))
                                .on_press(move |state: &mut State, tx: &mut Tx| {
                                    state.save_individual(index, tx)
                                }),
                        ),
                );
            }
            children.push(ui::card(ready_card, palette));
        }
        FilePhase::Error => {
            children.push(ui::heading(
                "Не удалось открыть файл",
                palette,
                window_width,
            ));

            children.push(
                ui::primary_button("file-retry", "Повторить", palette)
                    .on_press(|state: &mut State, tx: &mut Tx| state.retry_file(tx)),
            );
        }
    }
    col().w_full().gap(16.0).children(children)
}

fn metadata_summary(metadata: &FileMetadata, file: &FileState, palette: &Palette) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(metadata.name.clone())
                .font(Palette::section())
                .color(palette.ink)
                .wrap_anywhere(),
        )
        .child(
            text(format!(
                "Размер: {}",
                validation::format_size(metadata.size)
            ))
            .font(Palette::body())
            .color(palette.ink),
        )
        .child(
            text(format!("Срок доступа: {}", file.expires_label))
                .font(Palette::body())
                .color(palette.ink),
        )
}

static COPY_ICON: rune::Icon = rune::Icon {
    name: "copy-command",
    view: 16.0,
    body: r#"<path fill="none" d="M9.5 3.5V1.5H1.5V10.5H4.5" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/><path fill="none" d="M6.5 14.5V5.5H14.5V14.5H6.5Z" stroke-linecap="round" stroke-linejoin="round" stroke="currentColor"/>"#,
};

fn share_command(share: &ShareData, palette: &Palette) -> El {
    let by_code = share.code.is_some();
    let (key, label, copied) = if by_code {
        ("copy-code", "Скопировать код", share.copied_code)
    } else {
        ("copy-link", "Скопировать ссылку", share.copied_link)
    };
    let (label, icon) = if copied {
        ("Скопировано", &CHECK_ICON)
    } else {
        (label, &COPY_ICON)
    };
    row()
        .key(key)
        .role("button")
        .press_scale(0.985)
        .focusable(true)
        .label(crate::locale::translate(label))
        .w_full()
        .min_h(48.0)
        .pl(16.0)
        .pr(8.0)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .radius(6.0)
        .fill(palette.secondary_fill())
        .border(1.0, palette.border)
        .hover_group()
        .hover_fill(palette.surface_hover)
        .focus_ring(2.0, 2.0, palette.ink)
        .child(
            text(share.code.as_ref().unwrap_or(&share.link).clone())
                .key(if by_code { "share-code" } else { "share-link" })
                .font(Palette::command())
                .color(palette.ink)
                .min_w(0.0)
                .grow(1.0)
                .wrap_anywhere(),
        )
        .child(
            el().w(32.0)
                .h(32.0)
                .shrink_by(0.0)
                .radius(4.0)
                .center()
                .child(
                    rune::icon(icon, 16.0)
                        .color(palette.command_icon())
                        .group_color(palette.ink),
                ),
        )
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if by_code {
                state.copy_code(tx)
            } else {
                state.copy_link(tx)
            }
        })
}

fn share_view(share: &ShareData, palette: &Palette, window_width: f32) -> El {
    let mut children = vec![ui::heading("Файлы загружены", palette, window_width)];

    let title = if share.code.is_some() {
        "Доступ по коду"
    } else {
        "Доступ по ссылке"
    };
    children.push(ui::card(
        vec![
            ui::section_title(title, palette),
            share_command(share, palette),
        ],
        palette,
    ));
    let mut details = vec![
        row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(12.0)
            .child(ui::section_title("Файлы", palette))
            .child(
                ui::danger_button("delete-trigger", "Удалить", palette)
                    .h(32.0)
                    .px(12.0)
                    .shrink_by(0.0)
                    .on_press(|state: &mut State, tx: &mut Tx| state.open_delete_dialog(tx)),
            ),
        ui::muted_text(
            format!(
                "Всего: {} · Доступ до {}",
                validation::format_size(share.total_size),
                share.expires_at
            ),
            palette,
        ),
    ];
    for (index, file) in share.files.iter().enumerate() {
        details.push(
            row()
                .key(format!("share-file-{index}"))
                .w_full()
                .gap(8.0)
                .items_center()
                .padding(8.0)
                .radius(ui::ROW_RADIUS)
                .fill(palette.surface_hover)
                .child(
                    text(file.name.clone())
                        .font(Palette::body())
                        .color(palette.ink)
                        .wrap_anywhere()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(validation::format_size(file.size))
                        .font(Palette::small())
                        .color(palette.muted),
                ),
        );
    }
    children.push(ui::card(details, palette));
    col().w_full().gap(16.0).children(children)
}

fn delete_dialog_view(share: &ShareData, palette: &Palette) -> El {
    let confirm_label = if share.deleting {
        "Удаление…"
    } else {
        "Удалить"
    };
    let dialog = col()
        .key("delete-dialog")
        .role("dialog")
        .label(crate::locale::translate("Удалить передачу?"))
        .a11y_modal()
        .w_full()
        .max_w(440.0)
        .gap(12.0)
        .padding(24.0)
        .radius(ui::DIALOG_RADIUS)
        .fill(palette.card_fill())
        .box_shadows_slice(&palette.field_shadows(true))
        .child(
            text("Удалить передачу?")
                .font(Palette::section())
                .color(palette.ink),
        )
        .child(
            text(
                "Ссылка или код перестанут работать. Уже скачанные копии останутся у получателей.",
            )
            .font(Palette::body())
            .color(palette.muted)
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .justify_end()
                .child(
                    ui::neutral_button("delete-cancel", "Отмена", palette)
                        .disabled(share.deleting)
                        .on_press(|state: &mut State, _tx: &mut Tx| state.close_delete_dialog()),
                )
                .child(
                    ui::danger_button("delete-confirm", confirm_label, palette)
                        .disabled(share.deleting)
                        .on_press(|state: &mut State, tx: &mut Tx| state.start_delete(tx)),
                ),
        );
    el().key("delete-overlay")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .padding(20.0)
        .fill(palette.scrim)
        .modal(true, |state: &mut State| state.close_delete_dialog())
        .child(dialog)
}

fn deleted_view(palette: &Palette, window_width: f32) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(ui::heading("Передача удалена", palette, window_width))
        .child(ui::card(
            vec![
                ui::body_text("Ссылка и код получения больше не работают.", palette),
                ui::primary_button("deleted-upload", "Отправить другие файлы", palette)
                    .on_press(|state: &mut State, tx: &mut Tx| state.go_upload(tx)),
            ],
            palette,
        ))
}

fn not_found_view(palette: &Palette, window_width: f32) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(ui::heading("Страница не найдена", palette, window_width))
        .child(ui::card(
            vec![
                ui::body_text("Проверьте адрес ссылки или вернитесь на главную.", palette),
                ui::primary_button("not-found-upload", "Отправить файлы", palette)
                    .on_press(|state: &mut State, tx: &mut Tx| state.go_upload(tx)),
            ],
            palette,
        ))
}

static LANGUAGE_CHEVRON: rune::Icon = rune::Icon {
    name: "language-chevron",
    view: 8.0,
    body: r#"<path d="M0 2H8L4 6Z" fill="currentColor"/>"#,
};

fn with_language(root: El, state: &State, palette: &Palette) -> El {
    let trigger = el()
        .key("language")
        .role("button")
        .press_scale(0.985)
        .focusable(true)
        .label(crate::locale::translate("Language"))
        .expanded(state.language_open)
        .pin(None, None, Some(24.0), Some(20.0))
        .h(28.0)
        .px(4.0)
        .center()
        .hover_group()
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(
                    text(if state.english {
                        "English"
                    } else {
                        "Русский"
                    })
                    .font(Palette::body())
                    .color(palette.muted)
                    .group_color(palette.ink),
                )
                .child(
                    rune::icon(&LANGUAGE_CHEVRON, 8.0)
                        .color(palette.muted)
                        .group_color(palette.ink),
                ),
        )
        .on_press(|state: &mut State, tx: &mut Tx| {
            state.language_open = !state.language_open;
            state.upload.ttl_open = false;
            tx.animated();
        });
    let mut root = root.child(trigger);
    if state.language_open {
        root = root.child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(Color::TRANSPARENT)
                .on_press(|state: &mut State, tx: &mut Tx| {
                    state.language_open = false;
                    tx.animated();
                }),
        );
        root = root.child(
            col()
                .key("language-options")
                .role("listbox")
                .anchored("language", rune::Side::Bottom, rune::Align::End, 6.0)
                .w(160.0)
                .padding(4.0)
                .gap(2.0)
                .radius(6.0)
                .fill(palette.field_fill())
                .box_shadows_slice(&palette.field_shadows(true))
                .children([(false, "Русский"), (true, "English")].into_iter().map(
                    |(english, label)| {
                        let option = row()
                            .role("option")
                            .label(crate::locale::translate(label))
                            .checked(state.english == english)
                            .h(28.0)
                            .w_full()
                            .pl(12.0)
                            .pr(6.0)
                            .items_center()
                            .justify_between()
                            .radius(4.0)
                            .hover_fill(palette.field_hover())
                            .child(
                                rune::text(label)
                                    .font(Palette::menu_item())
                                    .color(palette.ink),
                            )
                            .on_press(move |state: &mut State, tx: &mut Tx| {
                                state.english = english;
                                crate::locale::set(english);
                                state.apply_title(tx);
                                state.language_open = false;
                                tx.animated();
                            });
                        if state.english == english {
                            option.child(rune::icon(&CHECK_ICON, 14.0).color(palette.ink))
                        } else {
                            option
                        }
                    },
                )),
        );
    }
    root
}

fn selected_files(state: &State, palette: &Palette) -> El {
    let mut children = vec![
        ui::section_title("Файлы", palette),
        ui::muted_text(
            format!(
                "Всего: {}",
                validation::format_size(state.upload.total_size())
            ),
            palette,
        ),
    ];
    children.extend(
        state
            .upload
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| file_row(file, index, state.upload.busy, palette)),
    );
    ui::card(children, palette)
        .key("selected-files-panel")
        .animated_changes()
        .transition(rune::Transition::offset(12.0, 0.0).combined(rune::Transition::opacity()))
}

fn interaction_motion(mut element: El) -> El {
    element.children = std::mem::take(&mut element.children)
        .into_iter()
        .map(interaction_motion)
        .collect();
    element
        .hover_motion(
            rune::Curve::tween(0.15, rune::Easing::EASE),
            rune::Curve::tween(0.15, rune::Easing::EASE),
        )
        .press_motion(
            rune::Curve::tween(0.12, rune::Easing::EASE_OUT),
            rune::Curve::tween(0.16, rune::Easing::EASE_OUT),
        )
        .transition_motion(
            rune::Curve::tween(0.18, rune::Easing::EASE_OUT),
            rune::Curve::tween(0.12, rune::Easing::EASE_OUT),
        )
        .text_color_motion(rune::Curve::tween(0.15, rune::Easing::EASE))
}

fn field_error(invalid: bool, status: Option<&StatusMessage>, palette: &Palette) -> El {
    match status.filter(|status| invalid && status.error) {
        Some(status) => ui::inline_error(&status.text, palette).role("alert"),
        None => el(),
    }
}

fn notification_items(state: &State) -> Vec<Notification> {
    let mut notifications = Vec::new();
    if let Some(status) = error_status(state) {
        notifications.push(Notification {
            key: format!("error-notice-{}", status.text),
            kind: NotificationKind::Error,
            text: status.text.clone(),
        });
    }
    if state.share.is_some() {
        return notifications;
    }
    match state.route {
        Route::Upload | Route::UploadCode => collect_upload_notification(state, &mut notifications),
        Route::File { .. } => collect_file_notifications(state, &mut notifications),
        _ => {}
    }
    notifications
}

fn error_status(state: &State) -> Option<&StatusMessage> {
    let receive_field =
        state.receive.link_invalid || state.receive.code_invalid || state.receive.password_invalid;
    let status = if let Some(share) = state.share.as_ref() {
        share.status.as_ref()
    } else {
        match state.route {
            Route::Upload | Route::UploadCode => state.upload.status.as_ref(),
            Route::Receive | Route::ReceiveCode if !receive_field => state.receive.status.as_ref(),
            Route::File { .. } => state.file.status.as_ref(),
            _ => None,
        }
    };
    status.filter(|status| status.error)
}

fn collect_upload_notification(state: &State, notifications: &mut Vec<Notification>) {
    let Some(status) = state.upload.status.as_ref().filter(|status| !status.error) else {
        return;
    };
    notifications.push(Notification {
        key: format!("upload-status-{}", status.text),
        kind: NotificationKind::Info,
        text: status.text.clone(),
    });
}

fn collect_file_notifications(state: &State, notifications: &mut Vec<Notification>) {
    let file = &state.file;
    if matches!(file.phase, FilePhase::LegacyLocked | FilePhase::LegacyReady) {
        notifications.push(Notification {
            key: "legacy-warning".to_string(),
            kind: NotificationKind::Warning,
            text: LEGACY_WARNING.to_string(),
        });
    }
    let phase_key = match file.phase {
        FilePhase::LegacyReady => Some("legacy-ready"),
        FilePhase::Ready { .. } => Some("ready"),
        FilePhase::Error => Some("error"),
        _ => None,
    };
    let Some(phase_key) = phase_key else { return };
    let Some(status) = file.status.as_ref().filter(|status| !status.error) else {
        return;
    };
    notifications.push(Notification {
        key: format!("file-status-{phase_key}-{}", status.text),
        kind: NotificationKind::Info,
        text: status.text.clone(),
    });
}

fn with_notifications(root: El, state: &State, palette: &Palette, width: f32) -> El {
    let notifications = notification_items(state);
    if notifications.is_empty() {
        return root;
    }
    let transition = rune::Transition::offset(16.0, 0.0).combined(rune::Transition::opacity());
    let mut stack = col()
        .key("notification-stack")
        .pin(
            None,
            Some(ui::NOTIFICATION_TOP_INSET),
            Some(ui::NOTIFICATION_RIGHT_INSET),
            None,
        )
        .w((width - 2.0 * ui::NOTIFICATION_RIGHT_INSET).min(ui::NOTIFICATION_MAX_WIDTH))
        .gap(ui::NOTIFICATION_GAP)
        .transition(transition.clone());
    for notification in &notifications {
        stack = stack.child(notification_toast(
            notification,
            palette,
            transition.clone(),
        ));
    }
    root.child(stack)
}

fn notification_toast(
    notification: &Notification,
    palette: &Palette,
    transition: rune::Transition,
) -> El {
    match notification.kind {
        NotificationKind::Error => error_notice(notification, palette, transition),
        NotificationKind::Info => ui::status_box(&notification.text, false, palette)
            .key(notification.key.clone())
            .transition(transition),
        NotificationKind::Warning => ui::warning_box(&notification.text, palette)
            .key(notification.key.clone())
            .transition(transition),
    }
}

fn error_notice(
    notification: &Notification,
    palette: &Palette,
    transition: rune::Transition,
) -> El {
    row()
        .key(notification.key.clone())
        .role("alert")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .items_start()
        .radius(8.0)
        .fill(palette.field_fill())
        .box_shadows_slice(&palette.field_shadows(true))
        .transition(transition)
        .child(
            el().w(18.0)
                .h(18.0)
                .shrink_by(0.0)
                .radius(9.0)
                .border(1.0, palette.danger)
                .center()
                .child(text("!").font(Palette::small()).color(palette.danger)),
        )
        .child(
            text(notification.text.clone())
                .font(Palette::body())
                .color(palette.ink)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
        .child(
            el().role("button")
                .label(crate::locale::translate("Закрыть ошибку"))
                .focusable(true)
                .w(20.0)
                .h(20.0)
                .radius(4.0)
                .center()
                .hover_fill(palette.field_hover())
                .focus_ring(2.0, 1.0, palette.accent)
                .child(text("×").font(Palette::body()).color(palette.muted))
                .on_press(|state: &mut State, tx: &mut Tx| {
                    state.upload.status = None;
                    state.receive.status = None;
                    state.file.status = None;
                    if let Some(share) = state.share.as_mut() {
                        share.status = None;
                    }
                    tx.animated();
                }),
        )
}
