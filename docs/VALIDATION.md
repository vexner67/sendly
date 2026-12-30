# Verification report

Date: 2026-12-30 (Europe/Moscow). Sendly platform.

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
  crypto, layout, license, locale, model, qr, recovery, theme, validation), and 55 Python
  tooling tests.
- `make build`: PASS — produced `bin/sendly` with embedded Sendly frontend assets.
- `npm run test:e2e`: PASS — 21 scenarios, including unprotected and protected flows,
  link and code sending/receiving, ZIP archive, deletion dialog and recheck, code conflict
  retry, validation limits, configuration retry, legacy unlock, dark mode and accessibility,
  clipboard feedback, stale-operation cancellation, language switch, visual tokens,
  startup without WebAssembly JSPI, responsive geometry, narrow header two-line menu and
  GitHub link, and desktop layout.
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
- Browser E2E exercises the built `bin/sendly` binary; the loopback load check exercises
  real uploads and downloads.
- Contract surface: routes, statuses, headers, metadata JSON, legacy cryptobox/cryptoframes,
  environment configuration (`SENDLY_*`), `X-Sendly-Encryption`, rate limits, and static
  asset behavior are exercised by the Rust suites and `docs/openapi.yaml`.

## Production deployment

Production deployment of Sendly follows [docs/DEPLOYMENT.md](DEPLOYMENT.md) and was completed
on 2026-12-30.

- Target: `https://sendly.vexner.tech` on `31.57.28.32`.
- Deployed commit: `cc0ba6331d79b91a408d2032a7b6ef7f1338b132` (`main`).
- Release: `/opt/sendly/releases/cc0ba6331d79b91a408d2032a7b6ef7f1338b132`, active symlink
  `/opt/sendly/current`, environment `/opt/sendly/shared/.env` (mode 0600, only
  `SENDLY_PUBLIC_URL=https://sendly.vexner.tech` and empty trusted-proxy list). Prior
  releases `c329df3d853e6b5b0047cf9358c21f79e1f9dbc4` and
  `8361f742af6eb6e13b6f97d241b65e734562bbbe` are retained for rollback.
- Image and container: `sendly-release:cc0ba6331d79b91a408d2032a7b6ef7f1338b132`,
  container `sendly-sendly-1`, Compose project `sendly`, volume `sendly_sendly-data`.
- Build path: local release WASM build and local
  `x86_64-unknown-linux-musl` static binary (`SDENC001` present and Sendly assets embedded);
  server runtime image assembled from `debian:bookworm-slim` with `ca-certificates`, `wget`,
  UID/GID `65532`, `/data` 0700.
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
  - `/assets/sendly-logo.svg` and `/assets/app_bg.wasm` served with `application/wasm`.
  - HTTPS E2EE upload (`X-Sendly-Encryption`, `SDENC001` payload), metadata read,
    byte-exact download and delete succeeded; the smoke file was removed and the data
    volume returned to empty `files/`.
  - `https://vexner.tech/` and `https://kinoteka.vexner.tech/` -> 200.
  - Mobile Safari compatibility verified on production: `/assets/app.js` contains no
    `WebAssembly.Suspending`; Chromium mobile and WebKit iPhone loaded the app with
    `WebAssembly.Suspending` and `WebAssembly.promising` undefined, rendered the upload
    heading, cleared the boot status and logged no page errors.
  - Compact header verified in Chromium at 390px: GitHub link 40x40 at `x=292, y=8`,
    `href=https://github.com/vexner67/sendly`, and the 44x44 two-line menu toggle at
    `x=334, y=6` to its right, matching the reviewed geometry.
- Container inspection: `health=healthy`, `User=65532:65532`, read-only rootfs,
  `CapDrop=["ALL"]`, `no-new-privileges:true`, `Pids=64`, memory `268435456`,
  volume `sendly_sendly-data` mounted at `/data`; logs contain only the JSON startup line.
- Rollback: releases use the atomic `/opt/sendly/current` symlink and Compose
  `up -d --no-build` procedure for switching to a retained release directory.

## Boundaries

No independent penetration or cryptographic audit has been performed. TLS termination,
edge abuse controls, and backup/restore operation remain deployment responsibilities. The
backend is intentionally single-process/local-disk.
