# Specification: Sendly platform, interface and deployment

Date: 2026-12-30

## Product identity

- Name: Sendly. Public origin: `https://sendly.vexner.tech`.
- Frontend routes: `/` (send by link), `/#send-code` (send by code), `/#receive`
  (receive by link), `/#receive-code` (receive by code), `/f/<id>` recipient file route,
  otherwise not found.
- Frontend package/library: `sendly-web` / `sendly_web`.
- Backend package/library/binary: `sendly-backend` / `sendly_backend` / `sendly`.
- Environment variables: `SENDLY_ADDR`, `SENDLY_PUBLIC_URL`, `SENDLY_DATA_DIR`,
  `SENDLY_MAX_FILE_BYTES`, `SENDLY_QUOTA_BYTES`, `SENDLY_MAX_FILES`,
  `SENDLY_CONCURRENCY`, `SENDLY_TRUSTED_PROXIES`, `SENDLY_MASTER_KEY`.
- New-file upload header: `X-Sendly-Encryption: e2ee_aes_256_gcm_v1`.
- Ciphertext container magic: `SDENC001`. Archive download name: `sendly.zip`.
- Cryptographic AAD prefixes: `sendly/key/v1/<id>`, `sendly/token/v1`,
  `sendly/blob/v1/<id>...`, `sendly/code/v1/<normalized>`,
  `sendly/recovery/v1/<id>` and recovery key salt prefix `sendly/recovery/v1/`.
- Deterministic fixtures in `frontend/tests/fixtures.json` and backend cryptobox tests
  cover the Sendly format constants.

## Sendly web interface behavior

- Responsive native DOM shell (updated by `2026-12-30-mobile-dom-frontend.md`): numbered
  sidebar navigation above 960 px, compact header at or below 960 px; four navigation
  entries for send/receive by link and by code; Sendly icon and `SENDLY` brand;
  Russian/English language switcher (`Language` control, options `Русский` and `English`)
  updates labels and titles.
- Send by link: choose up to 10 files (or drop them), optional password, retention
  selector (1 hour, 12 hours, 1 day, 3 days, 7 days, 14 days), submit `Создать ссылку`;
  show share link with copy action and feedback, file list, total size, expiry, delete
  dialog (`Удалить передачу?`, `Отмена`, `Удалить`).
- Send by code (`/#send-code`): same selection; password is required (`Заполните это
  поле` validation), submit `Создать код`; share view shows 10-character code with copy
  action (`Скопировать код`, `Скопировано`); code conflicts retry once with fresh capsule.
- Receive by link (`/#receive`): paste full URL and submit `Продолжить`; incomplete link
  shows field error; protected file prompts password (`Получить`); download each file
  or `Скачать все` archive; delete/unavailable states.
- Receive by code (`/#receive-code`): enter code and password, submit `Продолжить`;
  invalid code shows `Введите код из 10 символов`; wrong password/code shows
  `Неверный пароль или код получения`; success opens the recovered transfer.
- Errors: field-specific errors render inline next to fields; general errors render in a
  dismissible notice (`Закрыть ошибку`); all errors are exposed as alerts and tests assert
  they are visible.
- Legacy server-encrypted records stay readable with a clear legacy label and unlock
  form; mismatched fragment is rejected; new transfers always use E2EE.
- Visual tokens: light/dark palettes, OpenMono heading/nav/brand/button fonts, Inter
  fields/menu items, field fills/hover/focus, elevation shadows and layout radii from
  `frontend/web/app.css`, verified by browser tests.

## Build and tooling contract

- `Makefile` keeps targets `web`, `check`, `check-worker`, `test`, `build`, `bench`,
  `load-check`, `evaluate`; outputs `bin/sendly`.
- `scripts/build_web.sh` builds the small `sendly_web` Rust WASM core, runs
  `wasm-bindgen`, and places `index.html`, `boot.js`, `boot.css`, `app.css`, `ui.js`,
  `app.js` (Wasm glue), `app_bg.wasm`, fonts, `favicon.svg`, `sendly-logo.svg` and font
  license files in `backend/assets`. No Rune bridge patch or snippets are shipped.
- `Dockerfile` builds `sendly` multi-stage and runs as UID/GID 65532 with `/data`.
- Frontend runtime details are specified in `2026-12-30-mobile-dom-frontend.md`.
- `compose.yaml` defines service `sendly`, volume `sendly-data`, port
  `127.0.0.1:${SENDLY_PORT:-8080}:8080` and `SENDLY_*` environment variables.
- Python tooling (`scripts/evaluate.py`, `scripts/load_check.py`, bridge patcher) and
  `tests/tooling` use Sendly names and paths.

## Production server specification

- Target host: `root@31.57.28.32` with `~/.ssh/freenet-prod_ed25519`
  (`IdentitiesOnly=yes`).
- Host cleanup: on rollout remove temporary build contexts, caches and any runtime
  resources that are not part of Sendly, the unrelated Kinoteka site, `vexner-site` or the
  neutral edge proxy. Unrelated `kinoteka-*` containers/volumes and `/srv/vexner` stay
  intact.
- Neutral edge proxy: `/etc/vexner/Caddyfile` mounted read-only into `vexner-caddy`
  (`caddy:2-alpine`, host network, restart unless-stopped) with volumes
  `vexner-caddy-config` and `vexner-caddy-data`. It preserves `vexner.tech`,
  `kinoteka.vexner.tech`, HTTP-to-HTTPS redirects, `default_bind 31.57.28.32`, and
  proxies `sendly.vexner.tech` to `127.0.0.1:8080`.
- Sendly stack: `/opt/sendly/releases/<sha>`, `/opt/sendly/current` symlink,
  `/opt/sendly/shared/.env` mode 600 with `SENDLY_PUBLIC_URL=https://sendly.vexner.tech`,
  Compose project `sendly`, service `sendly`, image `sendly-release:<sha>`, container
  `sendly-sendly-1`, volume `sendly_sendly-data`, port `127.0.0.1:8080:8080`.
- Runtime image: `debian:bookworm-slim` plus `ca-certificates` and `wget`, user
  65532:65532, `/data` 0700, binary `/usr/local/bin/sendly`, plus Compose read-only
  rootfs, cap-drop ALL, no-new-privileges, 64 pids, 256 MiB memory, healthcheck
  `wget --spider http://127.0.0.1:8080/readyz`, stop grace 20s, restart unless-stopped.
- Build flow: build WASM frontend and embed assets locally; cross-compile
  `x86_64-unknown-linux-musl` static binary locally; copy only the binary into a server
  build context; verify a temporary loopback smoke container before switching
  `/opt/sendly/current`; then Compose `up -d --no-build`; record rollback path.

## Verification

- Local: `make check`, `make build`, `npm run test:e2e`, coverage measurements, and a
  repository-wide identifier check.
- Git: clean Sendly root history pushed to `main`.
- Server: `GET /healthz` and `/readyz` return 200; `GET /api/v1/config` reports
  `e2ee_aes_256_gcm_v1`; `GET /` returns Sendly HTML with `Cache-Control: no-store`;
  HTTPS E2EE upload/metadata/download/delete smoke returns exact bytes and deletes the
  file; `https://vexner.tech` and `https://kinoteka.vexner.tech` still respond; host
  inventory contains only Sendly, Kinoteka, `vexner-site`, neutral edge proxy and runtime
  infrastructure resources; container is healthy with expected restrictions and logs.
