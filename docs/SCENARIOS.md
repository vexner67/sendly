# Scenario catalog

Fast deterministic scenarios are mandatory for `make check` / `make check-worker`; the heavy
real-stack run is `make evaluate` and writes a Markdown report under `docs/performance/`.

| ID | Scenario | Inputs | Reference expectation | Metric / threshold |
| --- | --- | --- | --- | --- |
| S1 | Unprotected single-file roundtrip | Binary payload, key fragment | Byte-exact download, encrypted name/content absent from server | Rust backend + frontend crypto tests pass; tamper rejected |
| S2 | Password and short-code recovery | Password-protected link, and send-by-code transfer with required password and normalized code | Exact fragment recovery for the code flow; password/code/fragment absent from storage and API requests; no QR flow in the visible UI | Unit + browser E2E pass |
| S3 | Multi-file ZIP | 1–10 files, duplicate names, empty file | Valid UTF-8 ZIP named `sendly.zip`, collision-safe names, exact bytes | Archive tests pass |
| S4 | Tamper/truncation rejection | Modified ciphertext/key/tag | No plaintext blob or download event | Crypto tests pass; zero saves |
| S5 | Deletion and expiry | Sender delete token, expired time | New metadata/download/recovery return 404; existing page recheck blocks save | Rust backend + E2E pass |
| S6 | Legacy compatibility | Old server-encrypted record + master key | Explicit legacy note, password unlock, byte-exact download | Rust backend tests pass |
| S7 | Storage secrecy | Upload names/password/content | Metadata and blob exclude plaintext secrets | E2E/Rust backend assertions pass |
| S8 | Proxy rate limiting | Trusted/untrusted peer + forwarded chain | Trusted proxy uses rightmost untrusted client; untrusted ignores header | Unit tests pass |
| S9 | Static asset validation | GET asset, repeat with ETag | 200 + strong ETag; conditional GET 304; HTML no-store | Unit tests pass |
| S10 | Interface routes and upload validation UX | Four routes (`/`, `/#send-code`, `/#receive`, `/#receive-code`), language switch, invalid filename, required password on send-by-code, overlong password, recovery 409 | Routes and language switch render Sendly copy without a QR screen; live errors preserve selection; required code password is enforced; one fresh-code retry without re-encryption | Unit/E2E tests pass |
| S11 | Download streaming | E2EE record download | No staging copy; exact bytes; slot released once | App test + load check |
| S12 | Performance smoke | 1/8 MiB loopback transfers | Throughput and latency recorded; no regression beyond run variance | Report saved by `make evaluate` |
| S13 | Mobile native DOM startup | Chromium/WebKit mobile profile with WebGPU, WebGL and JSPI unavailable | Native DOM renders without canvas; Wasm below 2 MiB; all flows and accessibility pass | Backend asset-budget test + browser E2E pass |
| S14 | Desktop layout, state and motion parity | Wide desktop upload with selected files, route switch, network error, expiry/language menus, delete dialog, legacy cards, disabled controls, required-password bubble, progress status, reduced motion | Files card is 240 px right of the form with a 16 px gap and top alignment (stacked at 1020 px and below); fixed sidebar, legacy language coordinates, card/metadata spacing, hover/press/focus/disabled states, single TTL hover highlight, keyed fades/offsets and 120ms exit ghosts match the Rune reference; reduced motion zeroes them | Browser E2E pass |

Coverage note: the project-wide 100% line/branch policy is stronger than the current baseline and is
tracked as a separate blocker; reports must show measured values honestly.
