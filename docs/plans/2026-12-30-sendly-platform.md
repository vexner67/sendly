# Plan: Sendly platform, interface and deployment

Date: 2026-12-30

Note: the frontend presentation layer was later moved from the Rune canvas to a native DOM
interface backed by a small Rust/Wasm core; see `2026-12-30-mobile-dom-frontend.md`. The
product, protocol and deployment decisions below remain in force.

## Goal

Deliver the Sendly file-transfer platform with a complete, consistent Sendly identity in
source, cryptographic formats, tests, documentation, build artifacts and production. The
product runs at `https://sendly.vexner.tech` on `31.57.28.32`.

## Decisions

### Product and runtime naming

1. **Use Sendly everywhere** — chosen: product copy, package and binary names
   (`sendly-web`, `sendly_web`, `sendly-backend`, `sendly_backend`, `sendly`), environment
   variables `SENDLY_*`, upload header `X-Sendly-Encryption`, archive name `sendly.zip`,
   container format magic `SDENC001`, cryptographic AAD prefixes `sendly/...`, Docker image
   and service names, volume names, deployment directory `/opt/sendly` and public URL.
2. **Keep generic protocol identifiers** — rejected: distinct purpose-separated tags make
   logs, storage and protocol debugging unambiguous and keep the Sendly format
   self-describing.
3. **Rename only the visible UI** — rejected: leaves inconsistent binaries, environment
   variables, build scripts and documentation.

### Interface

1. **Four-section responsive SPA shell** — chosen. Send by link, send by code, receive by
   link and receive by code switch through application state without URL routing. The shell
   uses the Sendly logo and favicon, OpenMono Bold and Inter Text typography, revised tokens,
   shadows, a Russian/English language switch and the tested code-based transfer flow
   backed by a password-encrypted recovery capsule.
2. **Single-page link-only form** — rejected: hides the short-code flow and the language
   switch.
3. **Visible QR rendering in the shell** — rejected: the code flow covers cross-device
   access; the tested QR module remains available as a library utility without a visible
   QR requirement.

### Protocol and encryption

- AES-256-GCM remains the authenticated container cipher with per-file random keys and
  nonces; container magic is `SDENC001`.
- Password wrapping uses PBKDF2-HMAC-SHA256 (600000 iterations), random salt and
  AES-256-GCM with AAD `sendly/key/v1`.
- The short-code flow stores only a derived identifier and password-encrypted capsule of
  the protected fragment (`sendly/code/v1/` and `sendly/recovery/v1/`); raw codes, passwords
  and unwrapped keys never reach the server.
- Deterministic fixtures cover encryption, recovery capsules and code identifiers.

### Deployment architecture

1. **Clean Sendly stack with a neutral shared edge proxy** — chosen. The host receives
   `/opt/sendly` (releases, `current` symlink, private `shared/.env`), Compose project
   `sendly`, service `sendly`, volume `sendly_sendly-data` and container
   `sendly-sendly-1`. Edge routing uses neutral `vexner-caddy` with
   `/etc/vexner/Caddyfile` and neutral state volumes carrying existing certificates so
   `sendly.vexner.tech`, `vexner.tech` and `kinoteka.vexner.tech` stay available.
   Unrelated Kinoteka containers and volumes remain untouched.
2. **Reuse an application-specific directory layout from another service** — rejected:
   Sendly gets its own clean root, names and configuration.
3. **Build the release on the server** — rejected: the host has 1 CPU and about 1.9 GiB RAM.
   The WASM release build and static Linux binary are produced locally; only the binary is
   uploaded and assembled into a small runtime image on the server.

## Workstreams

1. **Sendly web interface**: frontend sources and assets, scripts, browser E2E and backend
   web asset tests. Owns `frontend/web/**`, `frontend/src/wasm_api.rs`,
   `scripts/build_web.sh`, `tests/e2e/**`, `backend/tests/web_tests.rs`.
2. **Backend runtime contracts**: `backend/**` crate identity, `SENDLY_*` configuration,
   `X-Sendly-Encryption`, `SDENC001`, backend fixtures and formatting.
3. **Build and tooling**: `Makefile`, `Dockerfile`, `compose.yaml`, packaging metadata,
   `scripts/evaluate.py`, `scripts/load_check.py`, `tests/tooling/**`.
4. **Documentation**: README, product/security/license/design docs, E2EE, architecture,
   scenarios, API contract and deployment guide.
5. **Crypto fixtures**: deterministic frontend encryption and recovery fixtures.
6. **Production rollout**: cross-compile the static binary, assemble the runtime image,
   deploy `/opt/sendly`, clean temporary host resources, switch edge routing and verify
   public behavior.

## Validation criteria

- `make check`, `make build` and `npm run test:e2e` pass.
- Repository search confirms Sendly identifiers only in tracked source, docs and
  filenames.
- Deterministic backend and frontend fixtures match the Sendly format constants.
- Git history contains only Sendly content and conventional commit messages.
- `https://sendly.vexner.tech` serves Sendly with `e2ee_aes_256_gcm_v1`, passes an E2EE
  upload/metadata/download/delete smoke, and `vexner.tech` / `kinoteka.vexner.tech`
  remain available.
- Host audit confirms only neutral and Sendly resources remain; unrelated services stay
  intact.
- Coverage is measured separately for backend, frontend and tooling and reported
  honestly against the 100% gate.
