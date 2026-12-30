# Plan: native DOM mobile frontend

Date: 2026-12-30

## Problem

Mobile users report that Sendly opens very slowly, sometimes only after a second
reload, and that every interaction is sluggish. Measurements on the current build
show two independent causes:

1. `/assets/app_bg.wasm` is 22,671,776 bytes and is served without compression.
   Under a 1.5 Mbit/s mobile profile the heading appeared after roughly 115 s.
2. The Rune web runtime only uses GPU rendering through WebGPU. On browsers
   without WebGPU (mobile Safari before 27 and older mobile Chrome), it paints
   the entire interface with a Wasm CPU rasterizer and uploads frames through
   WebGL2. At 4x CPU throttling, even a language-menu click took about 90-100 ms
   to the first frame, and the event dispatch itself took about 30 ms.

The earlier WebAssembly JSPI removal made startup possible on these browsers,
but it routed them into this slow CPU-rendering path. Disabling JSPI does not
change render latency; lean Rune feature builds still produce about 16 MB of
Wasm and remain CPU-rendered on non-WebGPU devices.

## Options

### A. Keep Rune and optimize delivery only

- Pros: small code change; no UI rewrite.
- Cons: minimal feature builds still produce about 15-20 MB of Wasm (about 6 MB
  gzip) because the runtime itself dominates code size. More importantly,
  browsers without WebGPU remain CPU-rasterized, so clicks, typing, and scrolling
  stay slow regardless of download size.

### B. Native DOM UI plus Rust/Wasm crypto core (chosen)

- Pros: the browser's own layout/compositor renders the interface on every
  browser, WebGPU/WebGL/JSPI are not required, bundle size drops by more than an
  order of magnitude, and interactions stay responsive on low-end phones. The
  tested Rust crypto, recovery, archive, validation, formatter, and translation
  logic remains in the small Wasm module, preserving the existing security
  contract and deterministic fixtures.
- Cons: the UI layer and its Rune-specific layout tests must be rewritten. The
  real DOM also becomes the accessibility tree instead of a generated mirror,
  so browser tests are adjusted to target real elements.

### C. Hybrid Rune desktop plus DOM mobile fallback

- Pros: preserves the Rune view for browsers with WebGPU.
- Cons: two UI implementations and two state/render layers must be kept in sync;
  most of the interaction logic would be duplicated, increasing bug and review
  surface for no benefit on phones that do support WebGPU.

### D. Move all UI and crypto to JavaScript/WebCrypto

- Pros: no Wasm at all.
- Cons: replaces the audited/tested Rust cryptobox, recovery capsule, archive,
  and deterministic fixture implementations; a much larger compatibility and
  security risk than keeping the Rust core.

## Decision

Choose **Option B**. It is the smallest change that addresses both measured
causes, removes the browser-feature dependency that breaks mobile devices, and
keeps the security-sensitive formats and fixtures in Rust.

## Scope

- Replace `frontend/src/app.rs`, `ui.rs`, `theme.rs`, and the Rune web platform
  with static `frontend/web` HTML/CSS/JS UI files served from the embedded asset
  map. Keep native Rust tests for crypto, recovery, archive, model, validation,
  locale, and QR modules.
- Expose a narrow `wasm_api` surface from `frontend` using `wasm-bindgen`:
  encryption, decryption, link inspection, recovery create/open/code-id,
  archive creation, selection/password validation, URL parsing, receive-link
  validation, size/expiry formatting, TTL options, error mapping, translation,
  and crypto availability.
- Build the Rust module with `opt-level = "z"`, fat LTO, one codegen unit, and
  `panic = "abort"`. The build script emits `app.js` glue and `app_bg.wasm` plus
  the static UI assets. No Rune snippets or Rune font checkout copy step remains.
- DOM UI uses real semantic elements (`button`, `input`, `h2`, `a`, listbox,
  dialog/alert/status roles), the same Russian/English copy, palette, geometry,
  responsive breakpoints, compact two-line header/GitHub link, upload/receive
  flows, drag and drop, clipboard feedback, cancellation, and stale-operation
  guards as the previous shell.
- Keep the existing security headers and no-store HTML / no-cache ETag asset
  contract. The production edge may additionally enable compression for the
  embedded assets.

## Test-first sequence

1. Update browser E2E contracts to target the DOM UI root (`[data-sendly-ui]`)
   and real controls, add a scenario that boots with WebGPU and WebGL disabled
   and asserts no canvas is used, and keep all existing 21 scenarios.
2. Add backend asset-budget/static contract assertions: UI JS/CSS are embedded,
   no Rune snippets are required, Wasm is below the documented mobile budget
   (under 2 MiB), and new assets route with the right content types.
3. Run the updated tests and record the expected red result before replacing
   the implementation.
4. Implement the Rust wasm API, static DOM UI, styles, and build changes.
5. Run frontend/backend/tooling unit tests, `make check`, `make build`, browser
   E2E, and the mobile no-WebGPU/network profile; fix until green.
6. Independent review, merge to `main`, deploy, and verify production on mobile
   Chromium/WebKit with WebGPU/JSPI/WebGL disabled and on the public origin.

## Validation criteria

- `make check`, `make build`, and `npm run test:e2e` pass.
- Browser E2E proves full flow behavior, accessibility audit with zero
  violations, two-line menu/GitHub geometry, and startup without JSPI, WebGPU,
  or WebGL in Chromium and WebKit mobile contexts.
- Embedded Wasm is well under 2 MiB and no `snippets/` Rune assets are shipped.
- Under a 1.5 Mbit/s mobile profile, first content is materially faster than the
  measured 115 s baseline; no main-thread CPU rendering path remains.
- Documentation and scenario catalog describe the native DOM frontend and the
  measured mobile limits honestly.
