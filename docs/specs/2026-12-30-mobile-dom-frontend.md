# Specification: native DOM mobile frontend

Date: 2026-12-30

## Runtime architecture

- `frontend` remains a Rust crate compiled to `wasm32-unknown-unknown`, but no
  longer depends on Rune. The Wasm module owns only browser-independent logic:
  - `crypto`: AES-256-GCM container encryption/decryption, PBKDF2 password
    wrapping, link parsing, file-name validation, limits.
  - `recovery`: access-code normalization, code identifier derivation, recovery
    capsule create/open.
  - `archive`: deterministic ZIP builder for `sendly.zip`.
  - `validation`: route parsing, receive-link validation, selection/password
    validation, TTL options, size and expiry formatting.
  - `model`: API error mapping and response data shapes.
  - `locale`: Russian/English phrase translation dictionary.
  - `qr`: native-tested QR utility (not linked into the browser path).
- `frontend/src/wasm_api.rs` exposes synchronous `wasm-bindgen` functions and
  opaque result structs for the UI. Binary payloads cross the boundary as
  `Uint8Array`; no base64 encoding is used for file bodies. Errors carry the
  existing stable error codes (`invalid_link`, `access_denied`,
  `decryption_failed`, `recovery_failed`, `invalid_code`, etc.).
- `frontend/web/index.html` is the static document shell with local font
  preloads, `boot.css`, `app.css`, and `boot.js`.
- `frontend/web/boot.js` imports the generated `/assets/app.js` glue, awaits
  Wasm initialization, calls the UI module's `start()` function, and removes
  `#boot-status`. Startup failures remain visible in `#boot-status`.
- `frontend/web/ui.js` owns all UI state and DOM rendering:
  - sections: send by link, send by code, receive by link, receive by code,
    plus `/f/<id>` recipient links and not-found; navigation is state-driven
    and leaves the browser URL unchanged;
  - upload state (selected files, optional/required password, TTL picker,
    drag/drop, upload/code recovery retry on 409, share/deletion views);
  - receive state (link/code forms, recovery, E2EE password unlock, decrypt,
    individual/archive downloads with server recheck, cancellation/retry);
  - legacy server-encrypted metadata/unlock/download behavior;
  - clipboard copy feedback, 1.5 s copied reset, error notice dismissal;
  - request sequence guards discard stale async results after navigation;
  - file reads use the browser `File.arrayBuffer()` API; downloads create a
    Blob URL anchor click.
- `frontend/web/app.css` defines the Sendly palette (light/dark via
  `prefers-color-scheme`), typography, desktop layout (max 1728 px page, five
  part grid with 24 px edge and 16 px gutter, maximum 560 px content column,
  32 px numbered sidebar steps), mobile layout (56 px topbar, 44x44 two-line
  menu toggle, 40x40 GitHub link with 2 px gap and 12 px right inset, 16 px
  content gutter, max 560 px content), form cards, popovers, modal, status and
  alert styles, focus rings, and transition/reduced-motion rules.

## Accessible DOM contract

- The rendered root carries `data-sendly-ui` and contains the semantic UI.
- Interactive controls are native `<button>`/`<input>`/`<a>` elements or have
  explicit ARIA roles; headings are `<h2>`; alerts use `role="alert"`; status
  messages use `role="status"`; the delete confirmation is a modal
  `role="dialog"` with `aria-modal="true"` and Escape closes it.
- Every input has an accessible `aria-label` (`Ссылка на файлы`, `Код получения`,
  `Пароль`, and so on), an explicit visible label or section title, `aria-invalid` when
  invalid, and password inputs expose the show/hide label and placeholder exactly as
  before.
- Keyboard support: Escape closes popovers/dialog; TTL combobox supports
  Arrow/Page/Home/End/Enter/Space; focus is restored to the appropriate field
  after validation errors and to the dialog trigger where applicable.
- Rendering preserves the active input's focus and caret/selection when state
  updates during typing.

## Build contract

- `scripts/build_web.sh` builds `frontend` for `wasm32-unknown-unknown`,
  runs the matching `wasm-bindgen --target web --out-dir <out> --out-name app
  --remove-name-section --no-typescript`, and copies `frontend/web` static files plus website
  fonts and licenses into the output. `scripts/patch_web_bridge.py` is removed.
- `backend/assets` contains `index.html`, `boot.js`, `boot.css`, `app.css`,
  `ui.js`, `app.js` (wasm-bindgen glue), `app_bg.wasm`, `favicon.svg`,
  `sendly-logo.svg`, and `fonts/*`; no `snippets/` tree is shipped.
- The embedded Wasm is under 2 MiB; the browser startup path requires no
  WebGPU, WebGL, or WebAssembly JSPI features.

## Verification

- `make check` covers backend/frontend Rust tests, formatting, clippy, and
  Python tooling tests; `make build` embeds the assets in `bin/sendly`.
- `npm run test:e2e` covers all transfer flows, accessibility audit, visual
  tokens/geometry, and mobile startup with WebGPU/WebGL/JSPI unavailable.
- Local mobile-profile measurement records download/boot and click latency.
- Production rollout verifies `/readyz`, `/api/v1/config`, E2EE roundtrip,
  mobile browsers without WebGPU/JSPI, and sibling sites.
