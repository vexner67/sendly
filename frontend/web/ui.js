import {
  archiveFiles,
  codeId,
  createRecovery,
  cryptoAvailable,
  decryptFile,
  encryptFiles,
  encryption,
  formatExpiry,
  formatSize,
  linkStatus,
  mapError,
  maxFiles,
  maxTotalSize,
  openRecovery,
  parseAppUrl,
  parseReceiveLink,
  passwordMaxChars,
  translate,
  ttlOptions,
  validatePasswordError,
  validateSelectionError,
} from '/assets/app.js';

const GITHUB_URL = 'https://github.com/vexner67/sendly';
const PASSWORD_PLACEHOLDER = '••••••••••••';
const LOGO_SVG = '<svg class="brand-icon" aria-hidden="true" focusable="false" viewBox="0 0 90 90" xmlns="http://www.w3.org/2000/svg"><path fill="currentColor" d="M 81.265 10.427 c -1.518 0.104 -1.865 0.162 -6.488 1.147 -10.092 2.143 -15.491 3.001 -27.633 4.345 -3.696 0.406 -7.983 0.927 -11.007 1.332 -1.402 0.185 -3.36 0.452 -4.345 0.579 -18.851 2.503 -28.884 8.388 -28.583 16.742 0.185 5.086 3.453 8.782 12.305 13.903 4.739 2.746 5.434 3.418 5.446 5.237 l 0 0.834 0.278 -0.255 c 0.162 -0.139 0.452 -0.417 0.649 -0.602 1.379 -1.321 4.53 -3.742 8.458 -6.477 1.089 -0.765 12.884 -8.632 15.062 -10.057 0.834 -0.545 2.734 -1.784 4.229 -2.781 4.692 -3.082 6.813 -4.484 9.211 -6.036 13.359 -8.69 17.912 -11.911 23.439 -16.626 0.776 -0.672 1.402 -1.228 1.39 -1.24 -0.116 -0.093 -1.39 -0.116 -2.41 -0.046 z M 83.872 17.089 c -14.274 13.51 -20.299 18.677 -39.161 33.646 -2.561 2.028 -6.291 5.052 -7.716 6.257 -5.144 4.333 -6.998 6.036 -9.535 8.782 -2.387 2.595 -5.747 6.662 -5.608 6.801 0.023 0.023 1.031 -0.209 2.236 -0.533 9.084 -2.375 10.729 -2.143 17.588 2.398 6.685 4.438 9.396 5.527 13.405 5.341 5.527 -0.255 9.686 -3.708 13.359 -11.088 2.271 -4.553 3.279 -7.311 9.524 -25.953 2.375 -7.102 5.121 -15.271 6.083 -18.132 2.028 -6.025 2.584 -7.879 2.781 -9.153 0.07 -0.51 0.151 -1.02 0.174 -1.135 0.046 -0.255 0.429 -0.591 -3.128 2.769 z"></path><path fill="#fd2127" d="M 82.47 11.597 c -5.133 4.38 -10.926 8.539 -20.878 14.993 -1.761 1.147 -5.237 3.418 -12.536 8.215 -18.515 12.142 -23.566 15.665 -26.996 18.804 l -1.101 1.008 -0.301 1.217 c -0.174 0.672 -0.753 2.966 -1.298 5.098 -2.167 8.435 -2.317 10.138 -0.973 11.32 0.487 0.429 1.448 0.672 2.201 0.556 1.112 -0.162 1.078 -0.139 2.016 -1.367 4.913 -6.477 9.605 -10.833 23.729 -22.037 9.918 -7.867 14.286 -11.424 18.77 -15.282 5.249 -4.519 13.417 -11.969 19.685 -17.959 l 2.178 -2.086 -0.046 -0.707 c -0.104 -1.182 -0.765 -2.132 -1.831 -2.584 -1.112 -0.475 -1.089 -0.487 -2.618 0.811 z"></path></svg>';
const GITHUB_SVG = '<svg aria-hidden="true" focusable="false" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><path fill="currentColor" d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"/></svg>';
const FILTER_SVG = '<svg aria-hidden="true" focusable="false" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><path fill="none" stroke="currentColor" d="M8.22224 8.22236H13.5556M8.22224 5.55569H11.7778M8.22224 2.88902H10M2.66669 11.1112L5.11113 13.5557L7.55558 11.1112M5.11113 13.5557L5.11113 2.44458" stroke-linecap="square"/></svg>';
const CHECK_SVG = '<svg aria-hidden="true" focusable="false" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><path fill="none" stroke="currentColor" d="M3.53564 8.17857L6.39279 11.7512L12.4642 4.25" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"/></svg>';
const COPY_SVG = '<svg aria-hidden="true" focusable="false" viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" d="M9.5 3.5V1.5H1.5V10.5H4.5"/><path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" d="M6.5 14.5V5.5H14.5V14.5H6.5Z"/></svg>';
const CHEVRON_SVG = '<svg aria-hidden="true" focusable="false" viewBox="0 0 8 8" xmlns="http://www.w3.org/2000/svg"><path d="M0 2H8L4 6Z" fill="currentColor"/></svg>';

const NAV_ITEMS = [
  ['upload', 'Отправить по ссылке', '/'],
  ['upload_code', 'Отправить по коду', '/#send-code'],
  ['receive', 'Получить по ссылке', '/#receive'],
  ['receive_code', 'Получить по коду', '/#receive-code'],
];

let uiRoot = null;
let exitLayer = null;
let lastDesktop = null;
let lastWidePanel = null;
let lastScreenKey = null;
let lastFilesKey = null;
let lastNoticeKey = null;
let lastTtlOpen = false;
let lastLanguageOpen = false;
let lastDialogOpen = false;
let lastRequiredPassword = null;
let lastNotificationKeys = [];
let lastConfigFailed = false;
let lastInlineErrorKey = null;
let limits = { maxFiles: 10, maxTotalSize: 104857600, passwordMaxChars: 32, encryption: 'e2ee_aes_256_gcm_v1' };
const translationCache = new Map();
const LEGACY_WARNING = 'Этот файл загружен до перехода на сквозное шифрование. Он расшифровывается сервером.';

function newUpload(files = []) {
  return {
    files,
    password: '',
    passwordVisible: false,
    ttlSeconds: 0,
    ttlOpen: false,
    ttlHighlight: 0,
    dropHover: false,
    busy: false,
    status: null,
  };
}

function newReceive() {
  return {
    link: '',
    code: '',
    password: '',
    passwordVisible: false,
    status: null,
    linkInvalid: false,
    codeInvalid: false,
    passwordInvalid: false,
    busy: false,
  };
}

function newFile(id = '', fragment = '') {
  return {
    id,
    fragment,
    phase: 'loading',
    metadata: null,
    config: null,
    expiresLabel: '',
    password: '',
    passwordVisible: false,
    passwordInvalid: false,
    legacyToken: null,
    pendingPassword: null,
    cancel: null,
    busy: false,
    archivePreparing: false,
    status: null,
    files: [],
    totalSize: 0,
  };
}

const state = {
  route: { route: 'upload' },
  menuOpen: false,
  requiredPassword: null,
  english: false,
  languageOpen: false,
  config: { state: 'loading' },
  ttlOptions: [],
  upload: newUpload(),
  share: null,
  deleted: false,
  receive: newReceive(),
  file: newFile(),
  pendingRecoveryPassword: null,
  seq: 0,
};

function esc(value) {
  return String(value).replace(/[&<>"']/g, (ch) => (
    { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[ch]
  ));
}

function t(text) {
  const value = String(text);
  if (!state.english) return value;
  const key = 'en:' + value;
  let translated = translationCache.get(key);
  if (translated === undefined) {
    translated = translate(value, true);
    translationCache.set(key, translated);
  }
  return translated;
}

function mapCode(code, status = 0, retryAfter = 0) {
  return mapError(code || '', status || 0, Number(retryAfter) || 0);
}

function messageForError(error) {
  if (error && typeof error === 'object' && error.apiError) {
    return mapCode(error.code || '', error.status || 0, error.retryAfter || 0);
  }
  const code = errorCode(error);
  return mapCode(code);
}

function errorCode(error) {
  if (typeof error === 'string') return error;
  if (error && typeof error.message === 'string') return error.message;
  return '';
}

function apiError(message, status = 0, code = '', retryAfter = 0) {
  return { apiError: true, message, status, code, retryAfter };
}

function fallbackApiError() {
  return apiError('', 0, '', 0);
}

function isNotFound(error) {
  return error && error.apiError && (error.status === 404 || error.code === 'not_found');
}

function isWrongPassword(error) {
  return error && error.apiError && (error.status === 401 || error.code === 'access_denied');
}

function parseJson(bytes) {
  return JSON.parse(new TextDecoder().decode(bytes));
}

function parseRetryAfter(headers) {
  const raw = headers.get('Retry-After');
  if (!raw) return 0;
  const value = Number.parseInt(raw.trim(), 10);
  return Number.isFinite(value) && value > 0 ? Math.min(value, 0xffffffff) : 0;
}

async function request(method, path, { headers = {}, body = undefined, signal = undefined } = {}) {
  let response;
  try {
    response = await fetch(path, {
      method,
      headers,
      body,
      signal,
      cache: 'no-store',
      credentials: 'omit',
      redirect: 'error',
    });
  } catch (error) {
    if (error && error.name === 'AbortError') throw apiError('', 0, 'aborted', 0);
    throw fallbackApiError();
  }
  const bytes = new Uint8Array(await response.arrayBuffer());
  return {
    status: response.status,
    retryAfter: parseRetryAfter(response.headers),
    bytes,
  };
}

async function requestJson(method, path, options = {}) {
  const response = await request(method, path, options);
  if (response.status < 200 || response.status >= 300) {
    let code = '';
    try {
      const parsed = parseJson(response.bytes);
      if (parsed && typeof parsed.error === 'string') code = parsed.error;
    } catch {
      code = '';
    }
    throw apiError('', response.status, code, response.retryAfter);
  }
  try {
    return parseJson(response.bytes);
  } catch {
    throw fallbackApiError();
  }
}

function nextTick() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

function createRecoveryInfo(fragment, password) {
  const info = createRecovery(fragment, password);
  try {
    return { code: info.code, id: info.id, capsule: info.capsule };
  } finally {
    info.free();
  }
}

function beginOp() {
  state.seq = (state.seq + 1) >>> 0;
  return state.seq;
}

function configReady() {
  return state.config.state === 'ready';
}

function configData() {
  return configReady() ? state.config.data : null;
}

function routeIs(...routes) {
  return routes.includes(state.route.route);
}

function currentTitle() {
  if (state.deleted) return t('Передача удалена | Sendly');
  if (state.share) return t('Файлы загружены | Sendly');
  switch (state.route.route) {
    case 'upload':
      return t('Отправить по ссылке | Sendly');
    case 'upload_code':
      return t('Отправить по коду | Sendly');
    case 'receive':
      return t('Получить по ссылке | Sendly');
    case 'receive_code':
      return t('Получить по коду | Sendly');
    case 'not_found':
      return t('Страница не найдена | Sendly');
    case 'file':
      if (state.file.phase === 'ready') {
        return t(state.file.files.length === 1 ? 'Файл готов | Sendly' : 'Файлы готовы | Sendly');
      }
      if (state.file.phase === 'unavailable') return t('Файл недоступен | Sendly');
      return t('Получение файла | Sendly');
    default:
      return 'Sendly';
  }
}

/* Event and state helpers */

function resetTransientOperations() {
  if (state.file.cancel) {
    state.file.cancel.abort();
    state.file.cancel = null;
  }
  state.seq = (state.seq + 1) >>> 0;
  state.menuOpen = false;
  state.requiredPassword = null;
  state.upload.busy = false;
  state.upload.ttlOpen = false;
  state.upload.status = null;
  state.receive.busy = false;
  state.receive.status = null;
  state.receive.linkInvalid = false;
  state.receive.codeInvalid = false;
  state.receive.passwordInvalid = false;
  state.pendingRecoveryPassword = null;
  state.file.cancel = null;
  state.file.busy = false;
  state.file.archivePreparing = false;
}

function applyUrl(url, push = false) {
  if (push) history.pushState(null, '', url);
  const parsed = JSON.parse(parseAppUrl(url));
  if (parsed.route === 'file') {
    state.languageOpen = false;
    startFile(parsed.id, parsed.fragment, null);
    return;
  }
  const keepFiles = routeIs('upload', 'upload_code') && (parsed.route === 'upload' || parsed.route === 'upload_code');
  const files = keepFiles ? state.upload.files : [];
  state.upload = newUpload(files);
  state.receive = newReceive();
  state.languageOpen = false;
  if (configReady()) {
    const data = configData();
    const parsedTtl = JSON.parse(ttlOptions(data.max_ttl_seconds, data.default_ttl_seconds));
    const index = parsedTtl.default_index;
    state.upload.ttlSeconds = parsedTtl.options[index] ? parsedTtl.options[index].seconds : 0;
    state.upload.ttlHighlight = index;
  }
  resetTransientOperations();
  state.share = null;
  state.deleted = false;
  state.file = newFile();
  state.route = parsed;
  if (configReady() || parsed.route === 'receive' || parsed.route === 'receive_code' || parsed.route === 'not_found') {
    render();
  } else {
    render();
    loadConfig();
  }
}

function navigate(url) {
  history.pushState(null, '', url);
  applyUrl(url, false);
}

function loadConfig() {
  state.config = { state: 'loading' };
  const op = beginOp();
  render();
  (async () => {
    try {
      const config = await requestJson('GET', '/api/v1/config');
      if (state.seq !== op) return;
      const parsed = JSON.parse(ttlOptions(config.max_ttl_seconds, config.default_ttl_seconds));
      state.ttlOptions = parsed.options || [];
      const index = parsed.default_index || 0;
      state.upload.ttlSeconds = state.ttlOptions[index] ? state.ttlOptions[index].seconds : 0;
      state.upload.ttlHighlight = index;
      state.config = { state: 'ready', data: config };
    } catch (error) {
      if (state.seq !== op) return;
      state.config = { state: 'failed', message: messageForError(error) };
    }
    render();
  })();
}

function retryConfig() {
  state.upload.status = null;
  loadConfig();
}

function applyConfigData(config) {
  const parsed = JSON.parse(ttlOptions(config.max_ttl_seconds, config.default_ttl_seconds));
  state.ttlOptions = parsed.options || [];
  const index = parsed.default_index || 0;
  state.upload.ttlSeconds = state.ttlOptions[index] ? state.ttlOptions[index].seconds : 0;
  state.upload.ttlHighlight = index;
  state.config = { state: 'ready', data: config };
}

function uploadDropEnabled() {
  return !state.deleted && !state.share && routeIs('upload', 'upload_code') && !state.upload.busy;
}

function addFiles(fileList) {
  if (!configReady() || state.upload.busy) return;
  const config = configData();
  const incoming = Array.from(fileList || []);
  const names = state.upload.files.map((file) => file.name);
  const sizes = state.upload.files.map((file) => file.size);
  for (const file of incoming) {
    names.push(file.name);
    sizes.push(file.size);
  }
  const error = validateSelectionError(names, sizes, config.max_file_size);
  if (error) {
    state.upload.status = { text: error, error: true };
  } else {
    for (const file of incoming) {
      state.upload.files.push({ name: file.name, size: file.size, file });
    }
    state.upload.status = null;
  }
  render();
}

function removeFile(index) {
  if (state.upload.busy || index < 0 || index >= state.upload.files.length) return;
  state.upload.files.splice(index, 1);
  state.upload.status = null;
  render();
}

function toggleTtl() {
  if (!configReady() || state.upload.busy) return;
  if (state.upload.ttlOpen) {
    state.upload.ttlOpen = false;
  } else {
    state.upload.ttlOpen = true;
    const current = state.ttlOptions.findIndex((option) => option.seconds === state.upload.ttlSeconds);
    state.upload.ttlHighlight = current >= 0 ? current : 0;
  }
  render('ttl-trigger');
}

function chooseTtl(index) {
  const option = state.ttlOptions[index];
  if (option) state.upload.ttlSeconds = option.seconds;
  state.upload.ttlOpen = false;
  state.upload.ttlHighlight = index;
  render('ttl-trigger');
}

function moveTtlHighlight(delta) {
  const last = Math.max(0, state.ttlOptions.length - 1);
  state.upload.ttlOpen = true;
  state.upload.ttlHighlight = Math.min(last, Math.max(0, state.upload.ttlHighlight + delta));
  render('ttl-trigger');
}

function openTtlHighlight(index) {
  state.upload.ttlOpen = true;
  state.upload.ttlHighlight = Math.max(0, Math.min(state.ttlOptions.length - 1, index));
  render('ttl-trigger');
}

function handleTtlKey(event) {
  if (!state.ttlOptions.length) return false;
  const last = state.ttlOptions.length - 1;
  switch (event.key) {
    case 'ArrowDown':
      moveTtlHighlight(1);
      return true;
    case 'ArrowUp':
      moveTtlHighlight(-1);
      return true;
    case 'PageDown':
      moveTtlHighlight(3);
      return true;
    case 'PageUp':
      moveTtlHighlight(-3);
      return true;
    case 'Home':
      openTtlHighlight(0);
      return true;
    case 'End':
      openTtlHighlight(last);
      return true;
    case 'Enter':
    case ' ':
      if (state.upload.ttlOpen) {
        chooseTtl(state.upload.ttlHighlight);
      } else {
        toggleTtl();
      }
      return true;
    default:
      return false;
  }
}

function setRequiredPassword(key) {
  state.requiredPassword = key;
  render(key);
}

function togglePassword(target) {
  if (target === 'upload-password') state.upload.passwordVisible = !state.upload.passwordVisible;
  else if (target === 'receive-password') state.receive.passwordVisible = !state.receive.passwordVisible;
  else if (target === 'file-password') state.file.passwordVisible = !state.file.passwordVisible;
  render(target);
}

function toggleMenu() {
  state.menuOpen = !state.menuOpen;
  state.upload.ttlOpen = false;
  render('menu-toggle');
}

function toggleLanguage() {
  state.languageOpen = !state.languageOpen;
  state.upload.ttlOpen = false;
  render('language');
}

function closeLanguage() {
  state.languageOpen = false;
  render('language');
}

function chooseLanguage(english) {
  state.english = Boolean(english);
  state.languageOpen = false;
  render('language');
}

function dismissError() {
  state.upload.status = null;
  state.receive.status = null;
  state.file.status = null;
  if (state.share) state.share.status = null;
  render();
}

function loadFileData(id) {
  return (async () => {
    const metadata = await requestJson('GET', `/api/v1/files/${id}`);
    const config = await requestJson('GET', '/api/v1/config');
    return { metadata, config };
  })();
}

function startFile(id, fragment, pendingPassword) {
  resetTransientOperations();
  const op = beginOp();
  state.file = newFile(id, fragment);
  state.file.pendingPassword = pendingPassword;
  state.route = { route: 'file', id, fragment };
  state.share = null;
  state.deleted = false;
  state.menuOpen = false;
  state.languageOpen = false;
  render();
  (async () => {
    let result;
    try {
      result = await loadFileData(id);
    } catch (error) {
      if (state.seq !== op) return;
      if (isNotFound(error)) {
        setFileUnavailable();
      } else {
        setFileError(messageForError(error));
      }
      return;
    }
    if (state.seq !== op) return;
    handleFileLoaded(result.metadata, result.config);
  })();
}

function handleFileLoaded(metadata, config) {
  const file = state.file;
  file.expiresLabel = formatExpiry(metadata.expires_at);
  file.metadata = metadata;
  file.config = config;
  const kind = metadata.encryption;
  if (kind === limits.encryption) {
    const status = linkStatus(file.fragment);
    if (status === 'invalid') {
      setFileError(mapCode('invalid_link'));
      return;
    }
    if (config.encryption !== limits.encryption) {
      setFileError(mapCode('crypto_unavailable'));
      return;
    }
    if (status === 'protected' && file.pendingPassword === null) {
      file.phase = 'e2ee_locked';
      render();
      return;
    }
    const password = file.pendingPassword === null ? '' : file.pendingPassword;
    startDecrypt(password);
    return;
  }
  if (kind === 'server_side_aes_256_gcm') {
    if (file.fragment !== '') {
      setFileError(mapCode('encryption_mismatch'));
      return;
    }
    file.phase = metadata.password_protected ? 'legacy_locked' : 'legacy_ready';
    render();
    return;
  }
  setFileError(mapCode('encryption_mismatch'));
}

function setFileError(message) {
  const file = state.file;
  file.phase = 'error';
  file.status = { text: message, error: true };
  file.cancel = null;
  file.busy = false;
  file.archivePreparing = false;
  render();
}

function setFileUnavailable() {
  const file = state.file;
  file.phase = 'unavailable';
  file.status = { text: mapCode('not_found'), error: true };
  file.cancel = null;
  file.busy = false;
  file.archivePreparing = false;
  file.pendingPassword = null;
  render();
}

function returnToE2eeLocked() {
  const file = state.file;
  file.phase = 'e2ee_locked';
  file.pendingPassword = null;
  file.passwordInvalid = true;
  file.status = { text: mapCode('access_denied'), error: true };
  file.busy = false;
  file.cancel = null;
  render('file-password');
}

function startDecrypt(password) {
  const file = state.file;
  if (file.phase === 'working') return;
  if (!file.metadata || !file.config) return;
  const validation = validatePasswordError(password, limits.passwordMaxChars);
  if (validation && password !== '') {
    file.phase = 'e2ee_locked';
    file.passwordInvalid = true;
    file.status = { text: validation, error: true };
    render('file-password');
    return;
  }
  if (password !== '') file.pendingPassword = password;
  file.passwordInvalid = false;
  file.status = null;
  file.busy = false;
  file.archivePreparing = false;
  file.phase = 'working';
  const controller = new AbortController();
  file.cancel = controller;
  const op = beginOp();
  const id = file.id;
  const fragment = file.fragment;
  const expectedSize = file.metadata.size;
  const maxFileSize = file.config.max_file_size;
  render();
  (async () => {
    let outcome;
    try {
      if (!cryptoAvailable()) throw apiError('', 0, 'crypto_unavailable', 0);
      const config = await requestJson('GET', '/api/v1/config', { signal: controller.signal });
      if (config.encryption !== limits.encryption) throw apiError('', 0, 'crypto_unavailable', 0);
      const response = await request('GET', `/api/v1/files/${id}/download`, { signal: controller.signal });
      if (response.status === 404) {
        outcome = { kind: 'unavailable' };
      } else if (response.status !== 200) {
        let code = '';
        try {
          const body = parseJson(response.bytes);
          if (body && typeof body.error === 'string') code = body.error;
        } catch {
          code = '';
        }
        throw apiError('', response.status, code, response.retryAfter);
      } else if (response.bytes.length !== expectedSize || expectedSize > config.max_ciphertext_size) {
        throw apiError('', 0, 'decryption_failed', 0);
      } else {
        await nextTick();
        if (state.seq !== op) return;
        let transfer;
        try {
          transfer = decryptFile(response.bytes, fragment, password, maxFileSize);
        } catch (error) {
          throw apiError('', 0, errorCode(error), 0);
        }
        const files = [];
        let count;
        try {
          count = transfer.fileCount();
          for (let index = 0; index < count; index += 1) {
            files.push({ name: transfer.fileName(index), bytes: transfer.fileBytes(index) });
          }
        } finally {
          transfer.free();
        }
        outcome = { kind: 'ready', files };
      }
    } catch (error) {
      if (state.seq !== op) return;
      if (error && error.apiError && isWrongPassword(error)) {
        outcome = { kind: 'wrong_password' };
      } else if (error && error.apiError && isNotFound(error)) {
        outcome = { kind: 'unavailable' };
      } else if (error && error.apiError && error.code) {
        outcome = { kind: 'api_error', error };
      } else {
        outcome = { kind: 'message', message: messageForError(error) };
      }
    }
    if (state.seq !== op) return;
    finishDecrypt(outcome);
  })();
}

function finishDecrypt(outcome) {
  const file = state.file;
  file.cancel = null;
  if (outcome.kind === 'ready') {
    file.files = outcome.files;
    file.totalSize = outcome.files.reduce((sum, item) => sum + item.bytes.length, 0);
    file.phase = 'ready';
    file.pendingPassword = null;
    file.password = '';
    file.passwordVisible = false;
    file.passwordInvalid = false;
    file.status = null;
    file.busy = false;
    render();
    return;
  }
  if (outcome.kind === 'unavailable') {
    setFileUnavailable();
    return;
  }
  if (outcome.kind === 'wrong_password') {
    returnToE2eeLocked();
    return;
  }
  if (outcome.kind === 'api_error') {
    const code = outcome.error.code;
    if (code === 'access_denied') {
      returnToE2eeLocked();
    } else {
      setFileError(messageForError(outcome.error));
    }
    return;
  }
  setFileError(outcome.message || messageForError(fallbackApiError()));
}

function cancelFile() {
  const file = state.file;
  if (file.cancel) file.cancel.abort();
  state.seq = (state.seq + 1) >>> 0;
  file.cancel = null;
  file.busy = false;
  file.archivePreparing = false;
  if (file.pendingPassword !== null && file.phase === 'working') {
    file.phase = 'e2ee_locked';
    file.pendingPassword = null;
    file.passwordInvalid = false;
    file.status = { text: mapCode('aborted'), error: false };
  } else {
    file.phase = 'error';
    file.status = { text: mapCode('aborted'), error: false };
  }
  render();
}

function retryFile() {
  startFile(state.file.id, state.file.fragment, state.file.pendingPassword);
}

function submitFilePassword() {
  const file = state.file;
  if (file.phase === 'legacy_locked') {
    submitLegacyUnlock();
  } else if (file.phase === 'e2ee_locked') {
    if (file.password === '') {
      file.passwordInvalid = false;
      file.status = null;
      setRequiredPassword('file-password');
      return;
    }
    startDecrypt(file.password);
  }
}

function submitLegacyUnlock() {
  const file = state.file;
  if (file.busy) return;
  if (file.password === '') {
    file.passwordInvalid = false;
    file.status = null;
    setRequiredPassword('file-password');
    return;
  }
  const id = file.id;
  const op = beginOp();
  file.busy = true;
  file.passwordInvalid = false;
  file.status = null;
  render();
  (async () => {
    let outcome;
    try {
      const body = new TextEncoder().encode(JSON.stringify({ password: file.password }));
      const response = await request('POST', `/api/v1/files/${id}/unlock`, {
        headers: { 'Content-Type': 'application/json' },
        body,
      });
      if (response.status === 200) {
        const unlock = parseJson(response.bytes);
        outcome = { ok: true, token: unlock.token };
      } else if (response.status === 401) {
        outcome = { ok: false, message: 'Неверный пароль' };
      } else {
        let code = '';
        try {
          const parsed = parseJson(response.bytes);
          if (parsed && typeof parsed.error === 'string') code = parsed.error;
        } catch {
          code = '';
        }
        outcome = { ok: false, message: mapCode(code, response.status, response.retryAfter) };
      }
    } catch (error) {
      outcome = { ok: false, message: messageForError(error) };
    }
    if (state.seq !== op) return;
    file.busy = false;
    if (outcome.ok) {
      file.legacyToken = outcome.token;
      file.phase = 'legacy_ready';
      file.pendingPassword = null;
      file.password = '';
      file.passwordVisible = false;
      file.passwordInvalid = false;
      file.status = null;
      render();
    } else {
      file.passwordInvalid = true;
      file.status = { text: outcome.message, error: true };
      render('file-password');
    }
  })();
}

function triggerSave(name, bytes) {
  const blob = new Blob([bytes], { type: 'application/octet-stream' });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = name;
  anchor.click();
  URL.revokeObjectURL(url);
}

async function saveVerified(id, name, bytes) {
  const response = await request('GET', `/api/v1/files/${id}`);
  if (response.status === 404) return { kind: 'unavailable' };
  if (response.status !== 200) {
    let code = '';
    try {
      const parsed = parseJson(response.bytes);
      if (parsed && typeof parsed.error === 'string') code = parsed.error;
    } catch {
      code = '';
    }
    return { kind: 'message', message: mapCode(code, response.status, response.retryAfter) };
  }
  let metadata;
  try {
    metadata = parseJson(response.bytes);
  } catch {
    return { kind: 'message', message: mapCode('') };
  }
  if (metadata.encryption !== limits.encryption) {
    return { kind: 'message', message: mapCode('encryption_mismatch') };
  }
  triggerSave(name, bytes);
  return { kind: 'ok' };
}

function finishSave(outcome) {
  const file = state.file;
  file.busy = false;
  file.archivePreparing = false;
  if (outcome.kind === 'ok') {
    file.status = { text: 'Скачивание началось', error: false };
    render();
  } else if (outcome.kind === 'unavailable') {
    setFileUnavailable();
  } else {
    file.status = { text: outcome.message, error: true };
    render();
  }
}

function saveIndividual(index) {
  const file = state.file;
  if (file.phase !== 'ready' || !file.files[index]) return;
  const ready = file.files[index];
  const id = file.id;
  const op = beginOp();
  (async () => {
    let outcome;
    try {
      outcome = await saveVerified(id, ready.name, ready.bytes);
    } catch (error) {
      outcome = { kind: 'message', message: messageForError(error) };
    }
    if (state.seq !== op) return;
    finishSave(outcome);
  })();
}

function saveArchive() {
  const file = state.file;
  if (file.busy || file.archivePreparing || file.phase !== 'ready') return;
  const entries = file.files.map((item) => ({ name: item.name, bytes: item.bytes }));
  const id = file.id;
  const op = beginOp();
  file.archivePreparing = true;
  render();
  (async () => {
    await nextTick();
    if (state.seq !== op) return;
    let archive;
    try {
      const names = entries.map((entry) => entry.name);
      const contents = entries.map((entry) => entry.bytes);
      archive = archiveFiles(names, contents);
    } catch {
      if (state.seq !== op) return;
      file.archivePreparing = false;
      file.status = { text: mapCode(''), error: true };
      render();
      return;
    }
    let outcome;
    try {
      outcome = await saveVerified(id, 'sendly.zip', archive);
    } catch (error) {
      outcome = { kind: 'message', message: messageForError(error) };
    }
    if (state.seq !== op) return;
    finishSave(outcome);
  })();
}

function saveLegacyFile() {
  const file = state.file;
  if (file.busy || !file.metadata) return;
  const id = file.id;
  const token = file.legacyToken;
  const metadata = file.metadata;
  const op = beginOp();
  file.busy = true;
  file.status = null;
  render();
  (async () => {
    let outcome;
    try {
      const check = await request('GET', `/api/v1/files/${id}`);
      if (check.status === 404) {
        outcome = { kind: 'unavailable' };
      } else if (check.status !== 200) {
        let code = '';
        try {
          const parsed = parseJson(check.bytes);
          if (parsed && typeof parsed.error === 'string') code = parsed.error;
        } catch {
          code = '';
        }
        outcome = { kind: 'message', message: mapCode(code, check.status, check.retryAfter) };
      } else {
        const headers = token ? { Authorization: `Bearer ${token}` } : {};
        const response = await request('GET', `/api/v1/files/${id}/download`, { headers });
        if (response.status === 404) {
          outcome = { kind: 'unavailable' };
        } else if (response.status !== 200) {
          let code = '';
          try {
            const parsed = parseJson(response.bytes);
            if (parsed && typeof parsed.error === 'string') code = parsed.error;
          } catch {
            code = '';
          }
          outcome = { kind: 'message', message: mapCode(code, response.status, response.retryAfter) };
        } else if (response.bytes.length !== metadata.size) {
          outcome = { kind: 'message', message: mapCode('') };
        } else {
          triggerSave(metadata.name, response.bytes);
          outcome = { kind: 'ok' };
        }
      }
    } catch (error) {
      outcome = { kind: 'message', message: messageForError(error) };
    }
    if (state.seq !== op) return;
    finishSave(outcome);
  })();
}

async function performUpload(op, input) {
  if (!cryptoAvailable()) throw apiError('', 0, 'crypto_unavailable', 0);
  await nextTick();
  if (state.seq !== op) return null;
  const names = [];
  const contents = [];
  for (const selected of input.files) {
    names.push(selected.name);
    try {
      contents.push(new Uint8Array(await selected.file.arrayBuffer()));
    } catch {
      throw fallbackApiError();
    }
    if (state.seq !== op) return null;
  }
  let encrypted;
  try {
    const payload = encryptFiles(names, contents, input.password, input.maxFileSize);
    let body;
    let fragment;
    try {
      body = payload.body;
      fragment = payload.fragment;
    } finally {
      payload.free();
    }
    let recovery = null;
    if (input.byCode) {
      try {
        recovery = createRecoveryInfo(fragment, input.password);
      } catch (error) {
        throw apiError('', 0, errorCode(error), 0);
      }
    }
    encrypted = { body, fragment, recovery };
  } catch (error) {
    throw error && error.apiError ? error : apiError('', 0, errorCode(error), 0);
  }
  const updateStatus = (message) => {
    if (state.seq !== op) return;
    state.upload.status = { text: message, error: false };
    render();
  };
  updateStatus('Отправка…');
  await nextTick();
  if (state.seq !== op) return null;
  let retried = false;
  let recovery = encrypted.recovery;
  for (;;) {
    const headers = {
      'Content-Type': 'application/octet-stream',
      'X-Sendly-Encryption': limits.encryption,
      'X-Expires-In': String(input.ttlSeconds),
    };
    if (recovery) {
      headers['X-Recovery-ID'] = recovery.id;
      headers['X-Recovery-Capsule'] = recovery.capsule;
    }
    const response = await request('POST', '/api/v1/files', { headers, body: encrypted.body });
    if (state.seq !== op) return null;
    if (response.status === 409 && input.byCode && !retried) {
      retried = true;
      updateStatus('Отправка…');
      await nextTick();
      if (state.seq !== op) return null;
      try {
        recovery = createRecoveryInfo(encrypted.fragment, input.password);
      } catch (error) {
        throw apiError('', 0, errorCode(error), 0);
      }
      continue;
    }
    if (response.status !== 201) {
      let code = '';
      try {
        const parsed = parseJson(response.bytes);
        if (parsed && typeof parsed.error === 'string') code = parsed.error;
      } catch {
        code = '';
      }
      throw apiError('', response.status, code, response.retryAfter);
    }
    let uploaded;
    try {
      uploaded = parseJson(response.bytes);
    } catch {
      throw fallbackApiError();
    }
    const files = input.files.map((file) => ({ name: file.name, size: file.size }));
    const totalSize = files.reduce((sum, file) => sum + file.size, 0);
    return {
      link: `${uploaded.share_url}${encrypted.fragment}`,
      code: recovery ? recovery.code : null,
      files,
      totalSize,
      expiresAt: formatExpiry(uploaded.file.expires_at),
      deleteToken: uploaded.delete_token,
      fileId: uploaded.file.id,
    };
  }
}

function submitUpload() {
  if (state.upload.busy || !configReady()) return;
  const config = configData();
  const byCode = routeIs('upload_code');
  if (byCode && state.upload.password === '') {
    state.upload.status = null;
    setRequiredPassword('upload-password');
    return;
  }
  if (state.upload.files.length === 0) {
    state.upload.status = { text: 'Выберите файлы', error: true };
    render();
    return;
  }
  const password = state.upload.password;
  const passwordError = validatePasswordError(password, limits.passwordMaxChars);
  if (passwordError) {
    state.upload.status = { text: passwordError, error: true };
    render('upload-password');
    return;
  }
  const names = state.upload.files.map((file) => file.name);
  const sizes = state.upload.files.map((file) => file.size);
  const selectionError = validateSelectionError(names, sizes, config.max_file_size);
  if (selectionError) {
    state.upload.status = { text: selectionError, error: true };
    render();
    return;
  }
  const op = beginOp();
  state.upload.busy = true;
  state.upload.ttlOpen = false;
  state.upload.status = { text: 'Подготовка…', error: false };
  render();
  const input = {
    byCode,
    files: state.upload.files.slice(),
    password,
    ttlSeconds: state.upload.ttlSeconds,
    maxFileSize: config.max_file_size,
  };
  (async () => {
    let outcome;
    try {
      outcome = await performUpload(op, input);
      if (!outcome) return;
    } catch (error) {
      if (state.seq !== op) return;
      state.upload.busy = false;
      state.upload.ttlOpen = false;
      state.upload.status = { text: messageForError(error), error: true };
      render();
      return;
    }
    if (state.seq !== op) return;
    state.upload.busy = false;
    state.upload.ttlOpen = false;
    state.share = {
      link: outcome.link,
      code: outcome.code,
      files: outcome.files,
      totalSize: outcome.totalSize,
      expiresAt: outcome.expiresAt,
      deleteToken: outcome.deleteToken,
      fileId: outcome.fileId,
      copiedLink: false,
      copiedCode: false,
      deleteDialog: false,
      deleting: false,
      status: null,
    };
    state.deleted = false;
    state.upload.files = [];
    state.upload.password = '';
    state.upload.passwordVisible = false;
    state.upload.status = null;
    render();
  })();
}

function copyText(text, flag) {
  if (!state.share) return;
  const shareRef = state.share;
  if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
    navigator.clipboard.writeText(text).then(() => {
      if (state.share !== shareRef) return;
      state.share[flag] = true;
      render();
      setTimeout(() => {
        if (state.share === shareRef && state.share[flag]) {
          state.share[flag] = false;
          render();
        }
      }, 1500);
    }).catch(() => {});
  }
}

function openDeleteDialog() {
  if (state.share && !state.share.deleting) {
    state.share.deleteDialog = true;
    render('delete-cancel');
  }
}

function closeDeleteDialog() {
  if (state.share && !state.share.deleting) {
    state.share.deleteDialog = false;
    render('delete-trigger');
  }
}

function startDelete() {
  if (!state.share || state.share.deleting) return;
  const id = state.share.fileId;
  const token = state.share.deleteToken;
  const op = beginOp();
  state.share.deleting = true;
  state.share.deleteDialog = true;
  state.share.status = null;
  render();
  (async () => {
    let outcome;
    try {
      const response = await request('DELETE', `/api/v1/files/${id}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
      if (response.status === 204) {
        outcome = { ok: true };
      } else {
        let code = '';
        try {
          const parsed = parseJson(response.bytes);
          if (parsed && typeof parsed.error === 'string') code = parsed.error;
        } catch {
          code = '';
        }
        outcome = { ok: false, message: mapCode(code, response.status, response.retryAfter) };
      }
    } catch (error) {
      outcome = { ok: false, message: messageForError(error) };
    }
    if (state.seq !== op) return;
    if (outcome.ok) {
      state.share = null;
      state.deleted = true;
      state.upload.status = null;
      render();
    } else if (state.share) {
      state.share.deleting = false;
      state.share.deleteDialog = false;
      state.share.status = { text: outcome.message, error: true };
      render('delete-trigger');
    }
  })();
}

function queueReceiveLink() {
  if (state.receive.busy) return;
  const parsed = JSON.parse(parseReceiveLink(state.receive.link, window.location.origin));
  if (!parsed.ok) {
    state.receive.linkInvalid = true;
    state.receive.status = { text: parsed.error, error: true };
    render('receive-link');
    return;
  }
  state.receive.linkInvalid = false;
  state.receive.status = null;
  const [id, fragment] = splitFilePaths(parsed.path);
  history.pushState(null, '', `/f/${id}${fragment}`);
  startFile(id, fragment, null);
}

function splitFilePaths(path) {
  const index = path.indexOf('#');
  if (index < 0) return [path.slice('/f/'.length), ''];
  return [path.slice('/f/'.length, index), path.slice(index)];
}

async function recoverCode(id, code, password) {
  if (!cryptoAvailable()) throw apiError('', 0, 'crypto_unavailable', 0);
  let response;
  try {
    response = await request('GET', `/api/v1/files/${id}/recovery`);
  } catch (error) {
    throw error;
  }
  if (response.status === 404) {
    const error = apiError('', 404, 'not_found', 0);
    error.recoveryMessage = 'Код не найден или срок доступа истек';
    throw error;
  }
  if (response.status !== 200) {
    let codeValue = '';
    try {
      const parsed = parseJson(response.bytes);
      if (parsed && typeof parsed.error === 'string') codeValue = parsed.error;
    } catch {
      codeValue = '';
    }
    throw apiError('', response.status, codeValue, response.retryAfter);
  }
  let capsule;
  try {
    const parsed = parseJson(response.bytes);
    capsule = parsed.capsule;
  } catch {
    throw fallbackApiError();
  }
  await nextTick();
  try {
    const opened = openRecovery(code, password, capsule);
    try {
      return { id: opened.id, fragment: opened.fragment };
    } finally {
      opened.free();
    }
  } catch (error) {
    const failure = errorCode(error);
    if (failure === 'invalid_code') {
      throw apiError('', 0, 'invalid_code', 0);
    }
    throw apiError('', 0, 'recovery_failed', 0);
  }
}

function submitReceiveCode() {
  if (state.receive.busy) return;
  const code = state.receive.code;
  let id;
  try {
    id = codeId(code);
  } catch {
    state.receive.codeInvalid = true;
    state.receive.passwordInvalid = false;
    state.receive.status = { text: 'Введите код из 10 символов', error: true };
    render('receive-code');
    return;
  }
  const password = state.receive.password;
  if (password === '') {
    state.receive.codeInvalid = false;
    state.receive.passwordInvalid = false;
    state.receive.status = null;
    setRequiredPassword('receive-password');
    return;
  }
  const op = beginOp();
  state.pendingRecoveryPassword = password;
  state.receive.busy = true;
  state.receive.codeInvalid = false;
  state.receive.passwordInvalid = false;
  state.receive.status = null;
  render();
  (async () => {
    let outcome;
    try {
      const recovered = await recoverCode(id, code, password);
      outcome = { ok: true, ...recovered };
    } catch (error) {
      let message;
      if (error && error.recoveryMessage) message = messageForErrorNoCode(error.recoveryMessage);
      else if (error && error.apiError && error.code === 'invalid_code') {
        message = mapCode('invalid_code');
      } else if (error && error.apiError && error.code === 'recovery_failed') {
        message = mapCode('recovery_failed');
      } else {
        message = messageForError(error);
      }
      outcome = { ok: false, message };
    }
    if (state.seq !== op) return;
    state.receive.busy = false;
    const pending = state.pendingRecoveryPassword || '';
    state.pendingRecoveryPassword = null;
    if (outcome.ok) {
      state.receive.password = '';
      state.receive.passwordVisible = false;
      state.receive.code = '';
      state.receive.passwordInvalid = false;
      state.receive.codeInvalid = false;
      state.receive.status = null;
      history.replaceState(null, '', `/f/${outcome.id}${outcome.fragment}`);
      startFile(outcome.id, outcome.fragment, pending);
    } else {
      state.receive.passwordInvalid = true;
      state.receive.status = { text: outcome.message, error: true };
      render();
    }
  })();
}

function messageForErrorNoCode(raw) {
  return raw;
}

/* Rendering */

function brandHtml(mobile) {
  return `<div class="brand-row">${LOGO_SVG}<span class="brand-text${mobile ? ' mobile' : ''}">SENDLY</span></div>`;
}

function navButtonsHtml(withIndex) {
  return NAV_ITEMS.map(([route, label, url], index) => {
    const active = state.route.route === route;
    const indexHtml = withIndex ? `<span class="nav-index" aria-hidden="true">[${index + 1}]</span>` : '';
    return `<button type="button" class="nav-item${active ? ' active' : ''}" data-action="navigate" data-url="${url}" aria-label="${esc(t(label))}"${active ? ' aria-current="page"' : ''}>${indexHtml}<span class="nav-label">${esc(t(label))}</span></button>`;
  }).join('');
}

function sidebarHtml() {
  return `<aside class="desktop-sidebar">${brandHtml(false)}<nav class="nav-list" aria-label="Sendly">${navButtonsHtml(true)}</nav></aside>`;
}

function githubLinkHtml() {
  return `<a class="github-link" href="${GITHUB_URL}" target="_blank" rel="noopener noreferrer" aria-label="${esc(t('Sendly на GitHub'))}">${GITHUB_SVG}</a>`;
}

function mobileHeaderHtml() {
  const open = state.menuOpen;
  const label = open ? 'Закрыть меню' : 'Открыть меню';
  return `<header class="mobile-header">
    <div class="topbar">
      ${brandHtml(true)}
      <div class="header-controls">
        ${githubLinkHtml()}
        <button type="button" class="menu-toggle" data-field="menu-toggle" data-action="toggle-menu" aria-label="${esc(t(label))}" aria-expanded="${open ? 'true' : 'false'}">
          <span class="menu-line top"></span>
          <span class="menu-line bottom"></span>
        </button>
      </div>
    </div>
    ${open ? `<nav class="mobile-nav" aria-label="Sendly">${navButtonsHtml(false)}</nav>` : ''}
    <div class="header-rule"></div>
  </header>`;
}

function headingHtml(text) {
  return `<h2 class="route-heading">${esc(t(text))}</h2>`;
}

function statusBoxHtml(message, warning = false, enter = false) {
  const className = `status-box${warning ? ' warning' : ''}${enter ? ' motion-notice-enter' : ''}`;
  return `<div class="${className}" role="status">${esc(t(message))}</div>`;
}

function inlineErrorHtml(message, enter = false) {
  return `<span class="inline-error${enter ? ' motion-fade-enter' : ''}" role="alert">${esc(t(message))}</span>`;
}

function requiredAlertHtml(key, motion) {
  if (state.requiredPassword !== key) return '';
  const className = motion && motion.required
    ? 'required-alert motion-fade-enter'
    : 'required-alert';
  return `<span class="${className}" role="alert">${esc(t('Заполните это поле'))}</span>`;
}

function passwordFieldHtml({
  key,
  label,
  value,
  visible,
  invalid,
  disabled,
  extraError = '',
  wrapperClass = '',
}, motion) {
  const labelText = t(label);
  const maskable = typeof CSS !== 'undefined' && typeof CSS.supports === 'function'
    && CSS.supports('-webkit-text-security', 'disc');
  const inputType = !visible && !maskable ? 'password' : 'text';
  const maskedClass = !visible && maskable ? ' masked' : '';
  return `<div class="field password-field ${wrapperClass}">
    <span class="field-label">${esc(labelText)}</span>
    <div class="password-control">
      <input class="text-input${maskedClass}" type="${inputType}" role="textbox" data-field="${key}" aria-label="${esc(labelText)}" aria-placeholder="${esc(PASSWORD_PLACEHOLDER)}" placeholder="${esc(PASSWORD_PLACEHOLDER)}" value="${esc(value)}" aria-invalid="${invalid ? 'true' : 'false'}" autocomplete="off" spellcheck="false" autocapitalize="off" autocorrect="off" ${disabled ? 'disabled' : ''}>
      <button type="button" class="password-toggle" data-action="toggle-password" data-target="${key}" aria-label="${esc(t(visible ? 'Скрыть пароль' : 'Показать пароль'))}" ${disabled ? 'disabled' : ''}><span>${esc(t(visible ? 'Скрыть' : 'Показать'))}</span></button>
      ${requiredAlertHtml(key, motion)}
    </div>
    ${extraError}
  </div>`;
}

function ttlFieldHtml(motion) {
  const disabled = !configReady() || state.upload.busy;
  const currentOption = state.ttlOptions.find((option) => option.seconds === state.upload.ttlSeconds);
  const currentLabel = currentOption ? t(currentOption.label) : '';
  const menuClass = motion.ttl ? 'menu-list ttl-menu motion-fade-enter' : 'menu-list ttl-menu';
  const menu = state.upload.ttlOpen ? `<div class="ttl-backdrop" data-action="close-ttl"></div><div class="${menuClass}" role="listbox" aria-label="${esc(t('Срок хранения'))}">
    ${state.ttlOptions.map((option, index) => {
      const selected = option.seconds === state.upload.ttlSeconds;
      const highlighted = index === state.upload.ttlHighlight;
      return `<button type="button" class="menu-option${highlighted ? ' highlighted' : ''}" role="option" aria-label="${esc(t(option.label))}" aria-selected="${selected ? 'true' : 'false'}" data-action="choose-ttl" data-index="${index}">
        <span>${esc(t(option.label))}</span>${selected ? `<span class="check-icon">${CHECK_SVG}</span>` : ''}
      </button>`;
    }).join('')}
  </div>` : '';
  return `<div class="ttl-field field">
    <span class="field-label">${esc(t('Срок хранения'))}</span>
    <button type="button" class="combobox" role="combobox" data-field="ttl-trigger" data-action="toggle-ttl" aria-label="${esc(t('Срок хранения'))}" aria-haspopup="listbox" aria-expanded="${state.upload.ttlOpen ? 'true' : 'false'}" ${disabled ? 'disabled' : ''}>
      ${FILTER_SVG}<span class="combobox-value">${esc(currentLabel)}</span>
    </button>
    ${menu}
  </div>`;
}

function pickerSectionHtml() {
  const upload = state.upload;
  const label = upload.dropHover
    ? 'Отпустите файлы, чтобы добавить'
    : upload.files.length === 0
      ? 'Выберите файлы или перетащите их сюда'
      : 'Добавить файлы';
  const disabled = !configReady() || upload.busy;
  const config = configData();
  const support = config
    ? `До ${limits.maxFiles} файлов, общий размер до ${formatSize(Math.min(config.max_file_size, limits.maxTotalSize))}`
    : '';
  const words = t(label).split(/\s+/).filter(Boolean);
  let spans;
  if (words.length <= 1) {
    spans = `<span>${esc(words[0] || t(label))}</span>`;
  } else {
    const split = Math.ceil(words.length / 2);
    spans = `<span>${esc(words.slice(0, split).join(' '))}</span> <span>${esc(words.slice(split).join(' '))}</span>`;
  }
  return `<div class="picker-section">
    ${support ? `<span class="support-text">${esc(t(support))}</span>` : ''}
    <button type="button" class="btn-picker${upload.dropHover ? ' drag-over' : ''}" data-action="pick-files" aria-label="${esc(t(label))}" ${disabled ? 'disabled' : ''}>
      <span class="picker-label">${spans}</span>
    </button>
    <input type="file" multiple hidden data-file-input>
  </div>`;
}

function fileRowHtml(file, index, disabled) {
  return `<div class="file-row">
    <div class="file-info">
      <span class="file-name">${esc(file.name)}</span>
      <span class="file-size">${esc(t(formatSize(file.size)))}</span>
    </div>
    <button type="button" class="btn btn-neutral btn-small" data-action="remove-file" data-index="${index}" aria-label="${esc(t(`Убрать ${file.name}`))}" ${disabled ? 'disabled' : ''}><span>${esc(t('Убрать').toUpperCase())}</span></button>
  </div>`;
}

function selectedFilesHtml(motion) {
  const files = state.upload.files;
  const total = files.reduce((sum, file) => sum + file.size, 0);
  const panelClass = motion.files
    ? 'card selected-files-panel motion-panel-enter'
    : 'card selected-files-panel';
  return `<div class="${panelClass}">
    <span class="section-title">${esc(t('Файлы'))}</span>
    <span class="muted-text">${esc(t('Всего:'))} ${esc(t(formatSize(total)))}</span>
    ${files.map((file, index) => fileRowHtml(file, index, state.upload.busy)).join('')}
  </div>`;
}

function uploadViewHtml(motion) {
  const byCode = routeIs('upload_code');
  const title = byCode ? 'Отправить по коду' : 'Отправить по ссылке';
  const parts = [headingHtml(title)];
  if (state.config.state === 'failed') {
    parts.push(inlineErrorHtml(state.config.message, motion.configFailed));
    const retryClass = motion.configFailed ? 'btn btn-secondary motion-fade-enter' : 'btn btn-secondary';
    parts.push(`<button type="button" class="${retryClass}" data-action="retry-config" aria-label="${esc(t('Повторить'))}"><span>${esc(t('Повторить').toUpperCase())}</span></button>`);
  }
  const ready = configReady();
  const disabled = !ready || state.upload.busy;
  const passwordLabel = byCode ? 'Пароль (обязательно)' : 'Пароль (необязательно)';
  const overlong = state.upload.password.length > limits.passwordMaxChars;
  const passwordError = overlong
    ? inlineErrorHtml(`Пароль должен содержать до ${limits.passwordMaxChars} символов`, motion.inlineError)
    : '';
  const ttlHtml = ttlFieldHtml(motion);
  const passwordHtml = passwordFieldHtml({
    key: 'upload-password',
    label: passwordLabel,
    value: state.upload.password,
    visible: state.upload.passwordVisible,
    invalid: overlong,
    disabled,
    wrapperClass: 'upload-password-field',
  }, motion);
  const submitLabel = byCode ? 'Создать код' : 'Создать ссылку';
  const card = `<div class="card primary-form">
    <div class="form-body">
      ${pickerSectionHtml()}
      <div class="upload-row">
        ${ttlHtml}
        ${passwordHtml}
      </div>
      ${passwordError}
    </div>
    <button type="button" class="btn btn-primary" data-action="submit-upload" aria-label="${esc(t(submitLabel))}" ${disabled ? 'disabled' : ''}><span>${esc(t(submitLabel).toUpperCase())}</span></button>
  </div>`;
  const panel = uploadPanelVisible() ? selectedFilesHtml(motion) : '';
  return `<div class="stack">${parts.join('')}<div class="upload-layout"><div class="upload-main">${card}</div>${panel}</div></div>`;
}

function receiveViewHtml(motion) {
  const byCode = routeIs('receive_code');
  const title = byCode ? 'Получить по коду' : 'Получить по ссылке';
  const parts = [headingHtml(title)];
  const disabled = state.receive.busy;
  if (!byCode) {
    const invalid = state.receive.linkInvalid;
    const error = invalid && state.receive.status && state.receive.status.error
      ? inlineErrorHtml(state.receive.status.text, motion.inlineError)
      : '';
    parts.push(`<div class="card primary-form">
      <div class="form-body">
        <div class="field">
          <span class="section-title">${esc(t('Ссылка'))}</span>
          <input class="text-input" type="text" data-field="receive-link" aria-label="${esc(t('Ссылка на файлы'))}" aria-placeholder="https://sendly.vexner.tech/f/..." placeholder="https://sendly.vexner.tech/f/..." value="${esc(state.receive.link)}" aria-invalid="${invalid ? 'true' : 'false'}" autocomplete="off" spellcheck="false" ${disabled ? 'disabled' : ''}>
          ${error}
        </div>
      </div>
      <button type="button" class="btn btn-primary" data-action="submit-receive-link" aria-label="${esc(t('Продолжить'))}" ${disabled ? 'disabled' : ''}><span>${esc(t('Продолжить').toUpperCase())}</span></button>
    </div>`);
  } else {
    const codeInvalid = state.receive.codeInvalid;
    const codeError = codeInvalid && state.receive.status && state.receive.status.error
      ? inlineErrorHtml(state.receive.status.text, motion.inlineError)
      : '';
    const passwordInvalid = state.receive.passwordInvalid;
    const passwordError = passwordInvalid && state.receive.status && state.receive.status.error
      ? inlineErrorHtml(state.receive.status.text, motion.inlineError)
      : '';
    parts.push(`<div class="card primary-form">
      <div class="form-body">
        <div class="field">
          <span class="section-title">${esc(t('Код'))}</span>
          <input class="text-input" type="text" data-field="receive-code" aria-label="${esc(t('Код получения'))}" placeholder="XXXXX-XXXXX" aria-placeholder="XXXXX-XXXXX" value="${esc(state.receive.code)}" aria-invalid="${codeInvalid ? 'true' : 'false'}" autocomplete="off" spellcheck="false" autocapitalize="characters" ${disabled ? 'disabled' : ''}>
          ${codeError}
        </div>
        ${passwordFieldHtml({
          key: 'receive-password',
          label: 'Пароль',
          value: state.receive.password,
          visible: state.receive.passwordVisible,
          invalid: passwordInvalid,
          disabled,
          extraError: passwordError,
        }, motion)}
      </div>
      <button type="button" class="btn btn-primary" data-action="submit-receive-code" aria-label="${esc(t('Продолжить'))}" ${disabled ? 'disabled' : ''}><span>${esc(t('Продолжить').toUpperCase())}</span></button>
    </div>`);
  }
  return `<div class="stack">${parts.join('')}</div>`;
}

function metadataSummaryHtml(metadata, file) {
  return `<div class="metadata-summary">
    <span class="section-title">${esc(metadata.name)}</span>
    <span class="body-text">${esc(t('Размер:'))} ${esc(t(formatSize(metadata.size)))}</span>
    <span class="body-text">${esc(t('Срок доступа:'))} ${esc(t(file.expiresLabel))}</span>
  </div>`;
}

function fileViewHtml(motion) {
  const file = state.file;
  const parts = [];
  if (file.phase === 'loading') {
    parts.push(headingHtml('Получение файла'));
  } else if (file.phase === 'unavailable') {
    parts.push(headingHtml('Файл недоступен'));
    parts.push(`<button type="button" class="btn btn-primary" data-action="go-upload" aria-label="${esc(t('На главную'))}"><span>${esc(t('На главную').toUpperCase())}</span></button>`);
  } else if (file.phase === 'e2ee_locked') {
    parts.push(headingHtml('Получение файла'));
    parts.push(`<div class="card">
      ${passwordFieldHtml({
        key: 'file-password',
        label: 'Пароль',
        value: file.password,
        visible: file.passwordVisible,
        invalid: file.passwordInvalid,
        disabled: false,
      }, motion)}
      <button type="button" class="btn btn-primary" data-action="submit-file-password" aria-label="${esc(t('Получить'))}"><span>${esc(t('Получить').toUpperCase())}</span></button>
    </div>`);
  } else if (file.phase === 'legacy_locked' || file.phase === 'legacy_ready') {
    const ready = file.phase === 'legacy_ready';
    parts.push(headingHtml(ready ? 'Файл готов' : 'Получение файла'));
    if (file.metadata) {
      parts.push(`<div class="card">
        ${metadataSummaryHtml(file.metadata, file)}
        ${ready ? '' : passwordFieldHtml({
          key: 'file-password',
          label: 'Пароль',
          value: file.password,
          visible: file.passwordVisible,
          invalid: file.passwordInvalid,
          disabled: file.busy,
        }, motion)}
        ${ready
          ? `<button type="button" class="btn btn-primary" data-action="save-legacy" aria-label="${esc(t('Скачать файл'))}" ${file.busy ? 'disabled' : ''}><span>${esc(t('Скачать файл').toUpperCase())}</span></button>`
          : `<button type="button" class="btn btn-primary" data-action="submit-file-password" aria-label="${esc(t('Получить'))}" ${file.busy ? 'disabled' : ''}><span>${esc(t('Получить').toUpperCase())}</span></button>`}
      </div>`);
    }
  } else if (file.phase === 'working') {
    parts.push(headingHtml('Получение файла'));
    parts.push(`<button type="button" class="btn btn-secondary" data-action="cancel-file" aria-label="${esc(t('Отмена'))}"><span>${esc(t('Отмена').toUpperCase())}</span></button>`);
  } else if (file.phase === 'ready') {
    const single = file.files.length === 1;
    parts.push(headingHtml(single ? 'Файл готов' : 'Файлы готовы'));
    const fileRows = file.files.map((readyFile, index) => `<div class="file-row">
      <div class="file-info">
        <span class="file-name">${esc(readyFile.name)}</span>
        <span class="file-size">${esc(t(formatSize(readyFile.bytes.length)))}</span>
      </div>
      <button type="button" class="btn btn-secondary" data-action="save-file" data-index="${index}" aria-label="${esc(t(`Скачать: ${readyFile.name}`))}"><span>${esc(t('Скачать').toUpperCase())}</span></button>
    </div>`).join('');
    const header = `<div class="ready-header">
      <div class="ready-meta">
        <span class="body-text">${esc(t('Размер:'))} ${esc(t(formatSize(file.totalSize)))}</span>
        <span class="body-text">${esc(t('Срок доступа:'))} ${esc(t(file.expiresLabel))}</span>
      </div>
      ${file.files.length > 1 ? `<button type="button" class="btn btn-primary ready-archive" data-action="save-archive" aria-label="${esc(t('Скачать все'))}" ${file.archivePreparing ? 'disabled' : ''}><span>${esc(t('Скачать все').toUpperCase())}</span></button>` : ''}
    </div>`;
    parts.push(`<div class="card">${header}${fileRows}</div>`);
  } else if (file.phase === 'error') {
    parts.push(headingHtml('Не удалось открыть файл'));
    parts.push(`<button type="button" class="btn btn-primary" data-action="retry-file" aria-label="${esc(t('Повторить'))}"><span>${esc(t('Повторить').toUpperCase())}</span></button>`);
  }
  return `<div class="stack">${parts.join('')}</div>`;
}

function shareCommandHtml(share) {
  const byCode = Boolean(share.code);
  const copied = byCode ? share.copiedCode : share.copiedLink;
  const normalLabel = byCode ? 'Скопировать код' : 'Скопировать ссылку';
  const label = copied ? 'Скопировано' : normalLabel;
  const value = byCode ? share.code : share.link;
  return `<button type="button" class="share-command" data-action="${byCode ? 'copy-code' : 'copy-link'}" aria-label="${esc(t(label))}">
    <span class="share-value">${esc(value)}</span>
    <span class="share-icon">${copied ? CHECK_SVG : COPY_SVG}</span>
  </button>`;
}

function shareViewHtml() {
  const share = state.share;
  const title = share.code ? 'Доступ по коду' : 'Доступ по ссылке';
  const files = share.files.map((file) => `<div class="file-row">
    <div class="file-info">
      <span class="file-name">${esc(file.name)}</span>
    </div>
    <span class="file-size">${esc(t(formatSize(file.size)))}</span>
  </div>`).join('');
  return `<div class="stack">
    ${headingHtml('Файлы загружены')}
    <div class="card">
      <span class="section-title">${esc(t(title))}</span>
      ${shareCommandHtml(share)}
    </div>
    <div class="card">
      <div class="card-heading-row">
        <span class="section-title">${esc(t('Файлы'))}</span>
        <button type="button" class="btn btn-danger btn-small" data-field="delete-trigger" data-action="open-delete" aria-label="${esc(t('Удалить'))}"><span>${esc(t('Удалить').toUpperCase())}</span></button>
      </div>
      <span class="muted-text">${esc(t('Всего:'))} ${esc(t(formatSize(share.totalSize)))} · ${esc(t('Доступ до'))} ${esc(t(share.expiresAt))}</span>
      ${files}
    </div>
  </div>`;
}

function deletedViewHtml() {
  return `<div class="stack">
    ${headingHtml('Передача удалена')}
    <div class="card">
      <span class="body-text">${esc(t('Ссылка и код получения больше не работают.'))}</span>
      <button type="button" class="btn btn-primary" data-action="go-upload" aria-label="${esc(t('Отправить другие файлы'))}"><span>${esc(t('Отправить другие файлы').toUpperCase())}</span></button>
    </div>
  </div>`;
}

function notFoundViewHtml() {
  return `<div class="stack">
    ${headingHtml('Страница не найдена')}
    <div class="card">
      <span class="body-text">${esc(t('Проверьте адрес ссылки или вернитесь на главную.'))}</span>
      <button type="button" class="btn btn-primary" data-action="go-upload" aria-label="${esc(t('Отправить файлы'))}"><span>${esc(t('Отправить файлы').toUpperCase())}</span></button>
    </div>
  </div>`;
}

function routeContentHtml(motion) {
  if (state.deleted) return deletedViewHtml();
  if (state.share) return shareViewHtml();
  switch (state.route.route) {
    case 'upload':
    case 'upload_code':
      return uploadViewHtml(motion);
    case 'receive':
    case 'receive_code':
      return receiveViewHtml(motion);
    case 'file':
      return fileViewHtml(motion);
    default:
      return notFoundViewHtml();
  }
}

function errorNoticeStatus() {
  if (state.share) return state.share.status && state.share.status.error ? state.share.status : null;
  if (routeIs('upload', 'upload_code')) {
    return state.upload.status && state.upload.status.error ? state.upload.status : null;
  }
  if (routeIs('receive', 'receive_code')) {
    const fieldInvalid = state.receive.linkInvalid || state.receive.codeInvalid || state.receive.passwordInvalid;
    return !fieldInvalid && state.receive.status && state.receive.status.error ? state.receive.status : null;
  }
  if (state.route.route === 'file') {
    return state.file.status && state.file.status.error ? state.file.status : null;
  }
  return null;
}

function notificationItems() {
  const items = [];
  const error = errorNoticeStatus();
  if (error) items.push({ key: `error:${error.text}`, kind: 'error', text: error.text });
  if (state.share) return items;
  if (routeIs('upload', 'upload_code')) {
    if (state.upload.status && !state.upload.status.error) {
      items.push({ key: `info:${state.upload.status.text}`, kind: 'info', text: state.upload.status.text });
    }
    return items;
  }
  if (state.route.route === 'file') {
    const phase = state.file.phase;
    if (phase === 'legacy_locked' || phase === 'legacy_ready') {
      items.push({ key: 'warning:legacy', kind: 'warning', text: LEGACY_WARNING });
    }
    if (
      (phase === 'legacy_ready' || phase === 'ready' || phase === 'error') &&
      state.file.status && !state.file.status.error
    ) {
      items.push({ key: `info:${phase}:${state.file.status.text}`, kind: 'info', text: state.file.status.text });
    }
  }
  return items;
}

function errorNoticeHtml(message, enter = false) {
  const noticeClass = enter ? 'error-notice motion-notice-enter' : 'error-notice';
  return `<div class="${noticeClass}" role="alert">
    <span class="error-notice-icon" aria-hidden="true">!</span>
    <span class="error-notice-text">${esc(t(message))}</span>
    <button type="button" class="error-notice-close" data-action="dismiss-error" aria-label="${esc(t('Закрыть ошибку'))}"><span aria-hidden="true">×</span></button>
  </div>`;
}

function notificationStackHtml(motion) {
  const items = notificationItems();
  if (!items.length) return '';
  const entering = motion.notificationEnter || new Set();
  const notices = items.map((item) => item.kind === 'error'
    ? errorNoticeHtml(item.text, entering.has(item.key))
    : statusBoxHtml(item.text, item.kind === 'warning', entering.has(item.key)));
  return `<div class="notification-stack">${notices.join('')}</div>`;
}

function deleteDialogHtml(motion) {
  if (!state.share || !state.share.deleteDialog) return '';
  const deleting = state.share.deleting;
  const confirmLabel = deleting ? 'Удаление…' : 'Удалить';
  const overlayClass = motion.dialog
    ? 'dialog-overlay motion-fade-enter'
    : 'dialog-overlay';
  return `<div class="${overlayClass}" data-action="dialog-overlay">
    <div class="dialog" role="dialog" aria-modal="true" aria-label="${esc(t('Удалить передачу?'))}">
      <span class="section-title">${esc(t('Удалить передачу?'))}</span>
      <span class="body-text">${esc(t('Ссылка или код перестанут работать. Уже скачанные копии останутся у получателей.'))}</span>
      <div class="dialog-actions">
        <button type="button" class="btn btn-neutral" data-field="delete-cancel" data-action="close-delete" aria-label="${esc(t('Отмена'))}" ${deleting ? 'disabled' : ''}><span>${esc(t('Отмена').toUpperCase())}</span></button>
        <button type="button" class="btn btn-danger" data-action="confirm-delete" aria-label="${esc(t(confirmLabel))}" ${deleting ? 'disabled' : ''}><span>${esc(t(confirmLabel).toUpperCase())}</span></button>
      </div>
    </div>
  </div>`;
}

function languageHtml(motion) {
  const trigger = `<button type="button" class="language-trigger" data-field="language" data-action="toggle-language" aria-label="Language" aria-expanded="${state.languageOpen ? 'true' : 'false'}"><span>${esc(state.english ? 'English' : 'Русский')}</span>${CHEVRON_SVG}</button>`;
  if (!state.languageOpen) return trigger;
  const options = [[false, 'Русский'], [true, 'English']].map(([english, label]) => {
    const selected = state.english === english;
    return `<button type="button" class="menu-option" role="option" aria-label="${esc(t(label))}" aria-selected="${selected ? 'true' : 'false'}" data-action="choose-language" data-english="${english ? 'true' : 'false'}">
      <span>${esc(t(label))}</span>${selected ? `<span class="check-icon">${CHECK_SVG}</span>` : ''}
    </button>`;
  }).join('');
  const menuClass = motion.language
    ? 'menu-list language-menu motion-fade-enter'
    : 'menu-list language-menu';
  return `<div class="language-backdrop" data-action="close-language"></div>${trigger}<div class="${menuClass}" role="listbox" aria-label="Language">${options}</div>`;
}

function viewHtml(motion) {
  const desktop = window.innerWidth > 960;
  const content = routeContentHtml(motion);
  const screenClass = motion.screen ? 'screen screen-enter' : 'screen';
  const shell = desktop
    ? `<div class="desktop-page">${sidebarHtml()}<main class="desktop-content"><div class="content-inner"><div class="${screenClass}">${content}</div></div></main><div class="desktop-spacer"></div></div>`
    : `<div class="mobile-shell">${mobileHeaderHtml()}<main class="mobile-content"><div class="${screenClass}">${content}</div></main></div>`;
  return `${shell}${languageHtml(motion)}${deleteDialogHtml(motion)}${notificationStackHtml(motion)}`;
}

function captureFocus() {
  const active = document.activeElement;
  if (!active || !uiRoot || !uiRoot.contains(active)) return null;
  const key = active.getAttribute && active.getAttribute('data-field');
  if (!key) return null;
  return {
    key,
    start: typeof active.selectionStart === 'number' ? active.selectionStart : null,
    end: typeof active.selectionEnd === 'number' ? active.selectionEnd : null,
  };
}

function restoreFocus(snapshot) {
  if (!snapshot || !snapshot.key) return;
  const target = uiRoot.querySelector(`[data-field="${snapshot.key}"]`);
  if (!target) return;
  target.focus({ preventScroll: true });
  if (snapshot.start !== null && typeof target.setSelectionRange === 'function') {
    try {
      target.setSelectionRange(snapshot.start, snapshot.end === null ? snapshot.start : snapshot.end);
    } catch {
      /* Some input types do not support selection ranges. */
    }
  }
}

function uploadPanelVisible() {
  const widePanel = window.innerWidth > 1020;
  return (
    !state.deleted &&
    !state.share &&
    routeIs('upload', 'upload_code') &&
    !(widePanel && state.upload.busy) &&
    state.upload.files.length > 0
  );
}

function currentScreenKey() {
  if (state.deleted) return 'deleted';
  return `${state.route.route}:${state.share ? 'share' : 'page'}`;
}

function currentFilesKey() {
  if (!uploadPanelVisible()) return null;
  return state.upload.files.map((file) => `${file.name}\u0000${file.size}`).join('\u0001');
}

function currentNoticeKey() {
  const notice = errorNoticeStatus();
  return notice ? notice.text : null;
}

function currentInlineErrorKey() {
  if (state.deleted || state.share) return null;
  if (routeIs('upload', 'upload_code')) {
    return state.upload.password.length > limits.passwordMaxChars ? 'upload-password' : null;
  }
  if (routeIs('receive')) {
    const visible = state.receive.linkInvalid && state.receive.status && state.receive.status.error;
    return visible ? `receive-link:${state.receive.status.text}` : null;
  }
  if (routeIs('receive_code')) {
    const error = state.receive.status && state.receive.status.error ? state.receive.status.text : '';
    if (state.receive.codeInvalid && error) return `receive-code:${error}`;
    if (state.receive.passwordInvalid && error) return `receive-password:${error}`;
  }
  return null;
}

function nextMotion() {
  const screenKey = currentScreenKey();
  const filesKey = currentFilesKey();
  const noticeKey = currentNoticeKey();
  const notificationKeys = notificationItems().map((item) => item.key);
  const enteringNotifications = notificationKeys.filter((key) => !lastNotificationKeys.includes(key));
  const requiredNow = state.requiredPassword;
  const inlineErrorNow = currentInlineErrorKey();
  const configFailedNow =
    !state.deleted &&
    !state.share &&
    routeIs('upload', 'upload_code') &&
    state.config.state === 'failed';
  const ttlOpen = Boolean(state.upload.ttlOpen);
  const languageOpen = Boolean(state.languageOpen);
  const dialogOpen = Boolean(state.share && state.share.deleteDialog);
  const motion = {
    screen: lastScreenKey !== null && screenKey !== lastScreenKey,
    files: filesKey !== null && filesKey !== lastFilesKey,
    notice: noticeKey !== null && noticeKey !== lastNoticeKey,
    ttl: ttlOpen && !lastTtlOpen,
    language: languageOpen && !lastLanguageOpen,
    dialog: dialogOpen && !lastDialogOpen,
    required: requiredNow !== null && lastRequiredPassword === null,
    notificationEnter: new Set(enteringNotifications),
    configFailed: configFailedNow && !lastConfigFailed,
    inlineError: inlineErrorNow !== null && lastInlineErrorKey === null,
  };
  lastScreenKey = screenKey;
  lastFilesKey = filesKey;
  lastNoticeKey = noticeKey;
  lastTtlOpen = ttlOpen;
  lastLanguageOpen = languageOpen;
  lastDialogOpen = dialogOpen;
  lastRequiredPassword = requiredNow;
  lastNotificationKeys = notificationKeys;
  lastConfigFailed = configFailedNow;
  lastInlineErrorKey = inlineErrorNow;
  return motion;
}

const GHOST_ATTRIBUTES = [
  'id',
  'role',
  'name',
  'tabindex',
  'aria-label',
  'aria-labelledby',
  'aria-describedby',
  'aria-expanded',
  'aria-selected',
  'aria-modal',
  'aria-live',
];

function collectExitCandidates(motion) {
  if (!uiRoot) return [];
  const exits = [];
  const add = (category, selector, animation, { skipOnScreenChange = false, node = null } = {}) => {
    if (skipOnScreenChange && motion.screen) return;
    const element = node || uiRoot.querySelector(selector);
    if (!element) return;
    const rect = element.getBoundingClientRect();
    if (rect.width <= 0 && rect.height <= 0) return;
    exits.push({ category, selector, animation, node: element, rect });
  };
  if (motion.screen) add('screen', '.screen', 'exit-screen');
  add('ttl', '.ttl-menu', 'exit-fade', { skipOnScreenChange: true });
  add('language', '.language-menu', 'exit-fade');
  add('dialog', '.dialog-overlay', 'exit-fade');
  add('notice', '.error-notice', 'exit-notice');
  add('panel', '.selected-files-panel', 'exit-panel', { skipOnScreenChange: true });
  add('required', '.required-alert', 'exit-fade', { skipOnScreenChange: true });
  add('inline', '.inline-error', 'exit-fade', { skipOnScreenChange: true });
  add('configRetry', '.btn[data-action="retry-config"]', 'exit-fade', { skipOnScreenChange: true });
  if (!motion.screen) {
    for (const node of uiRoot.querySelectorAll('.status-box')) {
      add('status', '.status-box', 'exit-notice', { node });
    }
  }
  return exits;
}

function sanitizeGhost(root) {
  const clean = (element) => {
    for (const attribute of Array.from(element.attributes)) {
      if (attribute.name.startsWith('data-') || GHOST_ATTRIBUTES.includes(attribute.name)) {
        element.removeAttribute(attribute.name);
      }
    }
    if (element.tagName === 'INPUT' || element.tagName === 'TEXTAREA') {
      element.removeAttribute('value');
      element.value = '';
    }
    element.setAttribute('tabindex', '-1');
    element.classList.remove(
      'screen-enter',
      'motion-panel-enter',
      'motion-notice-enter',
      'motion-fade-enter',
    );
  };
  clean(root);
  root.querySelectorAll('*').forEach(clean);
  root.setAttribute('aria-hidden', 'true');
  root.setAttribute('inert', '');
  return root;
}

function spawnGhost(exit) {
  const ghost = sanitizeGhost(exit.node.cloneNode(true));
  ghost.classList.add('exit-ghost', exit.animation);
  const style = ghost.style;
  style.inset = 'auto';
  style.position = 'fixed';
  style.left = `${exit.rect.left}px`;
  style.top = `${exit.rect.top}px`;
  style.width = `${exit.rect.width}px`;
  style.height = `${exit.rect.height}px`;
  style.right = 'auto';
  style.bottom = 'auto';
  style.margin = '0';
  style.maxWidth = 'none';
  style.minHeight = '0';
  style.boxSizing = 'border-box';
  style.transform = 'none';
  style.pointerEvents = 'none';
  exitLayer.appendChild(ghost);
  let removed = false;
  const remove = () => {
    if (!removed) {
      removed = true;
      ghost.remove();
    }
  };
  ghost.addEventListener('animationend', remove, { once: true });
  window.setTimeout(remove, 250);
}

function spawnExitGhosts(exits, motion) {
  if (!exitLayer || exits.length === 0) return;
  if (window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  for (const exit of exits) {
    if (exit.category === 'screen') {
      spawnGhost(exit);
      continue;
    }
    if (exit.category === 'notice') {
      const next = uiRoot.querySelector('.error-notice');
      if (next && !motion.notice) continue;
      spawnGhost(exit);
      continue;
    }
    if (exit.category === 'status') {
      if (uiRoot.querySelector('.status-box')) continue;
      spawnGhost(exit);
      continue;
    }
    if (exit.category === 'inline' || exit.category === 'configRetry') {
      if (uiRoot.querySelector(exit.selector)) continue;
      spawnGhost(exit);
      continue;
    }
    if (uiRoot.querySelector(exit.selector)) continue;
    spawnGhost(exit);
  }
}

function render(focusKey = null, focusSnapshot = null) {
  if (!uiRoot) return;
  const current = focusSnapshot || captureFocus();
  const motion = nextMotion();
  const exits = collectExitCandidates(motion);
  document.title = currentTitle();
  uiRoot.innerHTML = viewHtml(motion);
  lastDesktop = window.innerWidth > 960;
  lastWidePanel = window.innerWidth > 1020;
  if (focusKey) {
    restoreFocus({ key: focusKey, start: null, end: null });
  } else if (current) {
    restoreFocus(current);
  }
  spawnExitGhosts(exits, motion);
}

/* Input handling */

function handleInput(target) {
  const key = target.getAttribute('data-field');
  if (!key) return;
  const value = target.value;
  const snapshot = {
    key,
    start: typeof target.selectionStart === 'number' ? target.selectionStart : null,
    end: typeof target.selectionEnd === 'number' ? target.selectionEnd : null,
  };
  state.requiredPassword = null;
  if (key === 'upload-password') {
    state.upload.password = value;
    state.upload.status = null;
  } else if (key === 'receive-link') {
    state.receive.link = value;
    state.receive.linkInvalid = false;
    state.receive.status = null;
  } else if (key === 'receive-code') {
    state.receive.code = value;
    state.receive.codeInvalid = false;
    state.receive.status = null;
  } else if (key === 'receive-password') {
    state.receive.password = value;
    state.receive.passwordInvalid = false;
    state.receive.status = null;
  } else if (key === 'file-password') {
    state.file.password = value;
    state.file.passwordInvalid = false;
    state.file.status = null;
  } else {
    return;
  }
  render(null, snapshot);
}

function handleTtlHover(event) {
  if (!event.target || !event.target.closest) return;
  const target = event.target.closest('.ttl-menu .menu-option[data-action="choose-ttl"]');
  if (!target || !uiRoot.contains(target)) return;
  const index = Number(target.dataset.index);
  if (!Number.isInteger(index) || index === state.upload.ttlHighlight) return;
  state.upload.ttlHighlight = index;
  const options = Array.from(uiRoot.querySelectorAll('.ttl-menu .menu-option'));
  options.forEach((option, optionIndex) => {
    option.classList.toggle('highlighted', optionIndex === index);
  });
}

function handleClick(event) {
  const actionEl = event.target.closest('[data-action]');
  if (!actionEl || !uiRoot.contains(actionEl)) return;
  const action = actionEl.getAttribute('data-action');
  if (action === 'dialog-overlay') {
    if (event.target === actionEl) closeDeleteDialog();
    return;
  }
  event.preventDefault();
  switch (action) {
    case 'navigate':
      state.menuOpen = false;
      navigate(actionEl.getAttribute('data-url'));
      break;
    case 'toggle-menu':
      toggleMenu();
      break;
    case 'toggle-language':
      toggleLanguage();
      break;
    case 'close-language':
      closeLanguage();
      break;
    case 'choose-language':
      chooseLanguage(actionEl.dataset.english === 'true');
      break;
    case 'pick-files': {
      const input = uiRoot.querySelector('[data-file-input]');
      if (input) input.click();
      break;
    }
    case 'remove-file':
      removeFile(Number(actionEl.dataset.index));
      break;
    case 'toggle-ttl':
      toggleTtl();
      break;
    case 'choose-ttl':
      chooseTtl(Number(actionEl.dataset.index));
      break;
    case 'close-ttl':
      state.upload.ttlOpen = false;
      render('ttl-trigger');
      break;
    case 'toggle-password':
      togglePassword(actionEl.dataset.target);
      break;
    case 'submit-upload':
      submitUpload();
      break;
    case 'retry-config':
      retryConfig();
      break;
    case 'submit-receive-link':
      queueReceiveLink();
      break;
    case 'submit-receive-code':
      submitReceiveCode();
      break;
    case 'submit-file-password':
      submitFilePassword();
      break;
    case 'cancel-file':
      cancelFile();
      break;
    case 'retry-file':
      retryFile();
      break;
    case 'save-file':
      saveIndividual(Number(actionEl.dataset.index));
      break;
    case 'save-archive':
      saveArchive();
      break;
    case 'save-legacy':
      saveLegacyFile();
      break;
    case 'go-upload':
      navigate('/');
      break;
    case 'copy-link':
      if (state.share) copyText(state.share.link, 'copiedLink');
      break;
    case 'copy-code':
      if (state.share && state.share.code) copyText(state.share.code, 'copiedCode');
      break;
    case 'open-delete':
      openDeleteDialog();
      break;
    case 'close-delete':
      closeDeleteDialog();
      break;
    case 'confirm-delete':
      startDelete();
      break;
    case 'dismiss-error':
      dismissError();
      break;
    default:
      break;
  }
}

function handleChange(event) {
  const target = event.target;
  if (!target || !target.matches) return;
  if (target.matches('[data-file-input]')) {
    const files = target.files ? Array.from(target.files) : [];
    target.value = '';
    if (files.length) addFiles(files);
  }
}

function handleKeydown(event) {
  if (event.key === 'Escape') {
    if (state.share && state.share.deleteDialog && !state.share.deleting) {
      event.preventDefault();
      closeDeleteDialog();
      return;
    }
    if (state.upload.ttlOpen) {
      event.preventDefault();
      state.upload.ttlOpen = false;
      render('ttl-trigger');
      return;
    }
    if (state.languageOpen) {
      event.preventDefault();
      closeLanguage();
      return;
    }
  }
  if (event.key === 'Tab' && state.share && state.share.deleteDialog) {
    const dialog = uiRoot.querySelector('.dialog');
    if (dialog) {
      const focusable = Array.from(dialog.querySelectorAll('button:not(:disabled), [href], input:not(:disabled)'));
      if (focusable.length > 0) {
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        const activeInDialog = dialog.contains(document.activeElement);
        if (event.shiftKey && (!activeInDialog || document.activeElement === first)) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && (!activeInDialog || document.activeElement === last)) {
          event.preventDefault();
          first.focus();
        }
      }
    }
    return;
  }
  const active = document.activeElement;
  const field = active && active.getAttribute ? active.getAttribute('data-field') : null;
  if (field === 'ttl-trigger') {
    if (handleTtlKey(event)) {
      event.preventDefault();
    }
    return;
  }
  if (event.key === 'Enter' && field) {
    if (field === 'upload-password') {
      event.preventDefault();
      submitUpload();
    } else if (field === 'receive-link') {
      event.preventDefault();
      queueReceiveLink();
    } else if (field === 'receive-code' || field === 'receive-password') {
      event.preventDefault();
      submitReceiveCode();
    } else if (field === 'file-password') {
      event.preventDefault();
      submitFilePassword();
    }
  }
}

function handleDragEnter(event) {
  if (!uploadDropEnabled()) return;
  event.preventDefault();
  if (!state.upload.dropHover) {
    state.upload.dropHover = true;
    render();
  }
}

function handleDragOver(event) {
  if (!uploadDropEnabled()) return;
  event.preventDefault();
}

function handleDragLeave(event) {
  if (!uploadDropEnabled()) return;
  if (event.relatedTarget === null || !uiRoot.contains(event.relatedTarget)) {
    if (state.upload.dropHover) {
      state.upload.dropHover = false;
      render();
    }
  }
}

function handleDrop(event) {
  if (!uploadDropEnabled()) return;
  event.preventDefault();
  state.upload.dropHover = false;
  const files = event.dataTransfer && event.dataTransfer.files ? Array.from(event.dataTransfer.files) : [];
  if (configReady()) {
    addFiles(files);
  } else {
    render();
  }
}

function handleResize() {
  const desktop = window.innerWidth > 960;
  const widePanel = window.innerWidth > 1020;
  if (desktop !== lastDesktop || widePanel !== lastWidePanel) {
    render();
  }
}

function initialRoute() {
  const parsed = JSON.parse(parseAppUrl(window.location.href));
  if (parsed.route === 'file') {
    startFile(parsed.id, parsed.fragment, null);
    return;
  }
  state.route = parsed;
  if (parsed.route === 'upload' || parsed.route === 'upload_code') {
    render();
    loadConfig();
  } else {
    render();
  }
}

export function start() {
  limits = {
    maxFiles: maxFiles(),
    maxTotalSize: maxTotalSize(),
    passwordMaxChars: passwordMaxChars(),
    encryption: encryption(),
  };
  uiRoot = document.createElement('div');
  uiRoot.id = 'sendly-ui';
  uiRoot.setAttribute('data-sendly-ui', '');
  const app = document.querySelector('#app');
  if (!app) throw new Error('missing #app');
  const bootShell = app.querySelector('[data-site]');
  if (bootShell) bootShell.remove();
  app.appendChild(uiRoot);
  exitLayer = document.createElement('div');
  exitLayer.id = 'sendly-exit-layer';
  exitLayer.setAttribute('aria-hidden', 'true');
  exitLayer.setAttribute('inert', '');
  app.appendChild(exitLayer);
  uiRoot.addEventListener('click', handleClick);
  uiRoot.addEventListener('mousemove', handleTtlHover);
  uiRoot.addEventListener('input', (event) => handleInput(event.target));
  uiRoot.addEventListener('change', handleChange);
  document.addEventListener('keydown', handleKeydown);
  uiRoot.addEventListener('dragenter', handleDragEnter);
  uiRoot.addEventListener('dragover', handleDragOver);
  uiRoot.addEventListener('dragleave', handleDragLeave);
  uiRoot.addEventListener('drop', handleDrop);
  window.addEventListener('popstate', () => applyUrl(window.location.href, false));
  window.addEventListener('resize', handleResize);
  initialRoute();
}
