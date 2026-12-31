# Verification report

Date: 2026-12-31 (Europe/Moscow). Sendly platform.

## Commands

- `make check` (delegates to `make check-worker`): builds web assets, runs
  `cargo fmt --check` for `backend/` and `frontend/`, `cargo clippy --all-targets -- -D
  warnings` and `cargo test` for `backend/`, `cargo test` for `frontend/`, and Python
  tooling unit tests.
- `make test`: builds web assets and runs `cargo test --manifest-path backend/Cargo.toml`.
- `make build`: builds the locked release Rust binary and copies it to `bin/sendly` with
  embedded frontend assets.
- `make bench`: runs `cargo bench --manifest-path backend/Cargo.toml --locked`.
- `make evaluate`: runs build, check-worker, Rust backend coverage with
  `cargo llvm-cov --manifest-path backend/Cargo.toml --summary-only` when available,
  frontend coverage, browser E2E, and the loopback load check, then writes
  `docs/performance/evaluation-<date>.md`.
- `npm run test:e2e`: runs the browser scenarios against the built `bin/sendly` binary
  using Playwright and Chromium.

## Local validation

- `make check`: PASS — web build, backend format/clippy/tests, frontend tests (archive,
  crypto, locale, model, qr, recovery, validation), and 56 Python tooling tests. The
  removed Rune-specific layout/theme/license tests were replaced by browser tests for the
  native DOM layout, tokens and WebKit/Chromium mobile flows.
- `make build`: PASS — produced `bin/sendly` (4,879,352 bytes) with the 191 KiB Rust/Wasm
  core and native DOM assets embedded; no Rune snippets or generated `.d.ts` files are
  shipped.
- `npm run test:e2e`: PASS — 40 scenarios, including all previous flows plus full desktop
  Rune parity: selected-files right panel above 1020 px and stacked at/below 1020 px,
  fixed sticky sidebar, legacy language coordinates, 12 px card / 4 px metadata spacing,
  upload password error placement, floating required-password bubble without layout
  shift, single TTL hover/keyboard highlight, nav/input/button/picker/remove/share/
  dialog hover, press and focus rings, disabled appearance and cursor, keyed enter fades
  (screen, panel, notice, menus, dialog overlay, required bubble, upload/file/config/
  inline errors) with no replay, 120 ms exit ghosts for screens/menus/dialog/notice/
  bubbles/status/panel/errors, reduced-motion zero durations and skipped ghosts, and
  mobile WebKit upload/receive without GPU APIs.
- Local mobile-profile measurement (Chromium, 390x844, 4x CPU throttle, 1.5 Mbit/s,
  100 ms latency, WebGPU/WebGL/JSPI disabled): DOMContentLoaded 2.0 s, upload heading
  3.31 s, upload controls ready 3.33 s, native menu click-to-DOM 3.8 ms, 0 canvases, no
  page errors. WebKit iPhone profile without GPU APIs: heading 0.12 s, controls ready
  0.14 s, click 2 ms, 0 canvases, no page errors. The previous Rune build took about
  115 s to render the heading under the same network profile and 90–100 ms to first
  paint at 4x CPU because its 22.6 MB Wasm was CPU-rasterized without WebGPU.
- Coverage gate: the project-wide 100% line and branch coverage requirement is not met by
  the current backend and frontend suites and is recorded here as an open limitation
  rather than a passing gate.

## Behavior covered

- Cryptobox tests cover empty, exact-chunk, and multiple-chunk round trips, wrong
  password/key/ID, tampering, truncation, trailing data, reordered frames, output limits,
  token integrity, and deterministic format fixtures with `SDENC001` and `sendly/...` AAD.
- Storage tests cover process locking, private volume layout, persistence, quota
  reclamation, expiry, traversal rejection, recovery capsule persistence, publish
  ownership, and key/volume identity matching.
- Application and HTTP tests cover upload/download, short-code capsule retrieval, wrong
  password, token and file expiry, cross-file grants, revocation, metadata secrecy,
  validation, rate limits, trusted proxies, cancellation, bounded concurrency, static
  assets, ETag/range/304 behavior, Content-Disposition, CSP override, and error mappings.
- Browser E2E exercises the built `bin/sendly` binary in Chromium and mobile WebKit; the
  backend asset-budget test enforces a Wasm size below 2 MB and forbids Rune snippet
  assets; the loopback load check exercises real uploads and downloads. The desktop UI
  parity layer keeps the 191 KiB native DOM core while restoring the Rune reference
  tokens, layout, interaction states, focus rings and keyed enter/exit motion; mobile
  keeps the compact native DOM shell. Visible nav-index contrast uses accessible faint
  tokens `#747474`/`#848484` (≥4.5:1) instead of Rune `#888888`/`#6a6a6a`.
- Contract surface: routes, statuses, headers, metadata JSON, legacy cryptobox/cryptoframes,
  environment configuration (`SENDLY_*`), `X-Sendly-Encryption`, rate limits, and static
  asset behavior are exercised by the Rust suites and `docs/openapi.yaml`.

## Production deployment

Production deployment of Sendly follows [docs/DEPLOYMENT.md](DEPLOYMENT.md) and was completed
on 2026-12-31.

- Target: `https://sendly.vexner.tech` on `31.57.28.32`.
- Deployed commit: `966715048171b42565e3f0e275923c89a892200d` (`main`).
- Release: `/opt/sendly/releases/966715048171b42565e3f0e275923c89a892200d`, active symlink
  `/opt/sendly/current`, environment `/opt/sendly/shared/.env` (mode 0600, only
  `SENDLY_PUBLIC_URL=https://sendly.vexner.tech` and empty trusted-proxy list). Prior
  releases `a3d8585b65fa84be4992e0a0fc1321d702e8161f`,
  `cc0ba6331d79b91a408d2032a7b6ef7f1338b132`,
  `c329df3d853e6b5b0047cf9358c21f79e1f9dbc4` and
  `8361f742af6eb6e13b6f97d241b65e734562bbbe` are retained for rollback.
- Image and container: `sendly-release:966715048171b42565e3f0e275923c89a892200d`,
  container `sendly-sendly-1`, Compose project `sendly`, volume `sendly_sendly-data`.
- Build path: local release Wasm-core build and local
  `x86_64-unknown-linux-musl` static binary (4,879,352 bytes, `SDENC001` and native-DOM/
  exit-layer markers present, no `WebAssembly.Suspending`; server-side smoke passed on
  loopback `127.0.0.1:18080` before switching); server runtime image assembled from
  `debian:bookworm-slim` with `ca-certificates`, `wget`, UID/GID `65532`, `/data` 0700.
- Edge: the `sendly.vexner.tech` Caddy block adds `encode zstd gzip`; Caddy validation
  passed and the proxy restarted cleanly while `vexner.tech` and `kinoteka.vexner.tech`
  stayed 200.
- Pre-switch smoke passed on loopback `127.0.0.1:18080` with the same read-only, cap-drop,
  no-new-privileges, pids and memory restrictions.
- Edge: `/etc/vexner/Caddyfile` mounted into `vexner-caddy` with neutral volumes
  `vexner-caddy-config` and `vexner-caddy-data`; Caddy state contains only current domains.
  `vexner.tech` and `kinoteka.vexner.tech` remained served. Host cleanup removed temporary
  build contexts and temporary runtime resources; host audit by filename and volume content
  confirmed only Sendly, Kinoteka, `vexner-site` and neutral `vexner-caddy` resources remain.
- Public checks:
  - `GET https://sendly.vexner.tech/readyz` -> 200 `{"status":"ok"}`.
  - `GET https://sendly.vexner.tech/api/v1/config` -> 200 with
    `encryption: e2ee_aes_256_gcm_v1`.
  - `GET https://sendly.vexner.tech/` -> 200 Sendly HTML with `Cache-Control: no-store`,
    strict CSP (`'wasm-unsafe-eval'`, no `'unsafe-eval'`), HSTS and security headers.
  - `/assets/sendly-logo.svg` and `/assets/app_bg.wasm` served with the expected types;
    native DOM assets `ui.js` and `app.css` are embedded and routed.
  - Gzip transfer sizes verified against production: `app_bg.wasm` 195,276 bytes raw /
    81,688 gzip, `ui.js` 87,118 / 20,454, `app.js` 33,158 / 5,891, `app.css` 26,224 /
    5,301, `boot.css` 62,743 / 14,352 (compared with the previous 22,671,776-byte
    uncompressed Wasm).
  - HTTPS E2EE upload (`X-Sendly-Encryption`, `SDENC001` payload), metadata read,
    byte-exact download and delete succeeded; the smoke file was removed and the data
    volume returned to empty `files/`.
  - `https://vexner.tech/` and `https://kinoteka.vexner.tech/` -> 200.
  - Desktop production parity check at 1440×1000: page ready in 1.56 s; sticky sidebar
    1000 px high; language trigger at right 1416 / bottom 980 (24 px / 20 px insets);
    active nav label/index `rgb(22,22,22)`, inactive label `rgb(92,92,92)` / index
    `rgb(116,116,116)`; route change entered with `screen-enter` and spawned the
    `screen-exit` 0.12 s ghost; with two selected files the form was at x=460 width 520,
    the panel at x=996 (16 px gap) y=137 width 240, top aligned, no horizontal overflow;
    hovering TTL `1 час` produced only that highlight and ArrowDown moved to only
    `12 часов`; focused password input used an inset 1px accent ring with no browser
    outline; 0 canvases, no page errors.
  - Mobile production checks in Chromium mobile and WebKit iPhone with `navigator.gpu`,
    `WebAssembly.Suspending`, `WebAssembly.promising` and WebGL/WebGPU canvas contexts
    unavailable: upload heading and controls rendered at 1.31 s / 1.59 s and 1.60 s /
    2.10 s respectively; selected-files panel stacked below the form inside the viewport;
    language trigger at 366/824 and 366/644 (24 px / 20 px insets); 0 canvases; no page
    errors; title `Отправить по ссылке | Sendly`.
  - Container inspection after rollout: `health=healthy`, `User=65532:65532`,
    read-only rootfs, `CapDrop=["ALL"]`, `no-new-privileges:true`, `Pids=64`, memory
    `268435456`; release `9667150…` active with earlier releases retained for rollback.
  - GitHub Actions run `52957672080` for the merge commit was still in progress at
    rollout time; local gates above passed and CI success is not claimed.
- Rollback: releases use the atomic `/opt/sendly/current` symlink and Compose
  `up -d --no-build` procedure for switching to a retained release directory; the new
  release also retains `a3d8585…`, `cc0ba633…`, `c329df3d…` and `8361f742…`.

## Boundaries

No independent penetration or cryptographic audit has been performed. TLS termination,
edge abuse controls, and backup/restore operation remain deployment responsibilities. The
backend is intentionally single-process/local-disk.
