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
- `npm run test:e2e`: PASS — 19 scenarios, including unprotected and protected flows,
  link and code sending/receiving, ZIP archive, deletion dialog and recheck, code conflict
  retry, validation limits, configuration retry, legacy unlock, dark mode and accessibility,
  clipboard feedback, stale-operation cancellation, language switch, visual tokens,
  responsive geometry, and desktop layout.
- `cargo llvm-cov` measurements: the project-wide 100% line and branch coverage gate is
  not met; earlier local reports recorded roughly 90% backend lines and a larger frontend
  gap, and this remains an explicitly documented limitation rather than a passing gate.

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

Production deployment of Sendly is documented in [docs/DEPLOYMENT.md](DEPLOYMENT.md).
Rollout verification results are appended below after the actual production checks run;
unverified checks are not recorded as passed.

## Boundaries

No independent penetration or cryptographic audit has been performed. TLS termination,
edge abuse controls, and backup/restore operation remain deployment responsibilities. The
backend is intentionally single-process/local-disk.
