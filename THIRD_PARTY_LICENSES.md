# Third-party software

## OpenCode website assets

Source: https://opencode.ai (30 December 2026 homepage, `shell-CCeeNTUI.css`, `home-DsHsNPZx.css` and 14 WOFF2 font subsets).

The copied OpenCode website code (the shell HTML and extracted CSS rules) is licensed under the
MIT License, Copyright (c) 2025 opencode. The MIT notice from the archived reference
(`work/reference/LICENSE`) is preserved verbatim as
`frontend/web/fonts/OpenCode-LICENSE.txt` and embedded at `assets/fonts/OpenCode-LICENSE.txt`.
`frontend/web/boot.css` extracts the relevant shell and home rules and points at the local WOFF2
subsets, which `scripts/build_web.sh` copies to `assets/fonts/`. No remote stylesheet, script or
font URLs are shipped. The MIT license applies only to the website code, not to the fonts.

The 12 OpenMono WOFF2 subsets are OpenMono 1.001 (OpenMono Nerd), made by
`services/site/script/openmono.py` from the app build (no ligatures, every character one cell
wide), built on Iosevka by Renzhi Li (Belleve Invis). The font declares no Reserved Font Name.
OpenMono is licensed under the SIL Open Font License, Version 1.1, Copyright (c) 2015-2026,
Renzhi Li (aka. Belleve Invis); Copyright (c) 2025, Ahmed Hatem; Copyright (c) 2026, Anomaly. The
verified original OpenMono OFL notice from `services/site/src/asset/fonts/OpenMono-OFL.txt` at
`anomalyco/opencode` commit `8fac8325d69094699e886fca8bf236ec0c814113` is preserved verbatim as
`frontend/web/fonts/OpenMono-OFL.txt` and embedded at `assets/fonts/OpenMono-OFL.txt`.

The two Inter WOFF2 subsets (`inter-latin-BsVPJDxa.woff2` and `inter-rest-iSi_SaK4.woff2`) are
Inter 4.001, Copyright (c) 2016 The Inter Project Authors, licensed under the SIL Open Font
License 1.1. They are loaded directly by the native DOM interface from local assets.

## Inter

Source: https://github.com/rsms/inter

Copyright (c) 2016 The Inter Project Authors. License: SIL Open Font License 1.1.

The OpenCode website stylesheet ships two Inter WOFF2 subsets (`inter-latin-BsVPJDxa.woff2` and `inter-rest-iSi_SaK4.woff2`) under the SIL Open Font License 1.1. `scripts/build_web.sh` copies the local WOFF2 subsets and their notices into the web assets output; no external font request is made.

## Rust crates

The frontend uses published crates pinned in `frontend/Cargo.lock` (including `aes-gcm`, `sha2`, `pbkdf2`, `base64`, `zeroize`, `getrandom`, `serde`, `serde_json`, `qrcode`, `wasm-bindgen`, and `js-sys`). Their license texts are distributed with their crates and lockfile entries. The `qrcode` crate backs the tested native QR utility module; the visible Sendly interface does not render QR codes.

The Rust backend uses published crates pinned in `backend/Cargo.lock` (including `axum`, `tokio`, `tokio-util`, `tower`, `serde`, `serde_json`, `aes-gcm`, `pbkdf2`, `sha2`, `hmac`, `base64`, `getrandom`, `zeroize`, `subtle`, `time`, `libc`, `mime_guess`, `percent-encoding`, `url`, `bytes`, `futures-util`, `include_dir`, and `tempfile` for tests). Their license texts are distributed with their crates and lockfile entries.

## Development-only browser test tools

`playwright` (Apache-2.0) and `@axe-core/playwright` (MPL-2.0) are pinned in `package.json` / `package-lock.json` for browser E2E tests only. They are not shipped in the Rust backend binary or browser assets.
