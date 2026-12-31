# Architecture

Dependencies point inward: the Rust composition root in `backend/src/main.rs` wires adapters; HTTP and disk adapters call transport-independent application and domain modules. The backend is a single Rust crate with a locked dependency manifest (`backend/Cargo.toml`, `backend/Cargo.lock`). Browser crypto and browser-independent file/recovery/validation logic use Rust crates (`aes-gcm`, `pbkdf2`, `sha2`, `hmac`) compiled to WebAssembly in the Rust frontend core (`frontend/`); the embedded bundle is built by `scripts/build_web.sh` into `backend/assets/` and served by the backend static adapter.

## Frontend

The frontend is a native HTML/CSS/JavaScript DOM interface embedded in the backend binary, backed by a small Rust WebAssembly core (`frontend/src/wasm_api.rs`). The DOM layer renders semantic controls directly, so it uses the browser layout and compositor and works without WebGPU, WebGL or WebAssembly JSPI. It is a state-driven SPA with four sections — send by link, send by code, receive by link and receive by code — whose navigation does not change the URL. The recipient file link `/f/<id>#...` remains an entry point, and a client-side Russian/English language switch changes labels without reloading. The desktop shell uses the Rune renderer, while mobile loads the lightweight native DOM interface. The visible interface has no QR screen or QR rendering flow; `frontend/src/qr.rs` is a tested native utility module. All encryption, decryption, password key wrapping, recovery-capsule creation/opening, ZIP archive creation and validation run locally in the browser through the Wasm core; file reads and downloads use standard browser Blob APIs. No third-party network requests are made.

## New uploads

Browser (send by link): choose files → generate a random file key → encrypt names, sizes and contents → optionally password-wrap the key → upload ciphertext → append the key only to the URL fragment.

Browser (send by code): require a password → encrypt files and password-wrap the key as above → derive a random `XXXXX-XXXXX` code and a password-encrypted recovery capsule → upload ciphertext with the derived `X-Recovery-ID` and `X-Recovery-Capsule` headers. A duplicate recovery ID returns `409`; the client retries once with a fresh code/capsule while reusing the same ciphertext.

Server: validate mode, container magic and limits → acquire a bounded operation slot → copy opaque ciphertext into a private staging file → reserve exact quota/count → atomically publish ciphertext and metadata → return link ID and independent deletion capability. Failure removes staging. Startup removes incomplete staging and tombstones.

## New downloads

Receive by link: read the local URL fragment → obtain ciphertext → locally unwrap the key if password-protected → authenticate/decrypt the entire container → validate encrypted metadata/size → display original names and offer Blob attachments.

Receive by code: normalize the code and password locally → derive the code ID → fetch the opaque recovery capsule → authenticate/decrypt it locally → replace the current URL with the restored `/f/<id>#...` fragment and open the transfer without asking for the password again.

Server downloads: validate existence and expiry → acquire an operation slot → open the ciphertext blob directly → check regular file and exact ciphertext size → recheck continued presence → stream generic attachment → close file and release the slot. No decryption key is needed and no temporary copy is written for E2EE files. The browser rechecks file availability before a subsequent save. Completed downloads cannot be recalled. Multiple authenticated files can be saved individually or as a browser-built `sendly.zip` archive.

## Legacy files

The existing vault, authenticated framing, master-key fingerprint, password unlock and grants remain only for reads of records without `client_encrypted=true`. They preserve existing user data. New uploads always use the E2EE mode; the API rejects plaintext filename and password headers. A pure E2EE store needs no master key. Legacy password-protected reads still use the server-side `/unlock` route and are explicitly labelled as server-decrypted in the interface.

## Storage

Each `files/{random-id}/` contains `metadata.json` and `blob`. New metadata has `client_encrypted=true`, ciphertext size and creation/expiry times, empty key envelope/name, an optional recovery capsule, and SHA-256 of the deletion capability. New blob bytes are exactly the browser ciphertext. Legacy records retain their old fields. No content transformation or scanning occurs.

The disk adapter bounds file count and ciphertext quota, indexes private metadata copies, serializes publication/deletion, fsyncs bundles and uses tombstones for crash recovery. Deletion compares capability hashes in constant time. One process owns a private local volume; use a database/object store for multi-process operation. HTTP/body/time/concurrency/rate limits remain server responsibilities; per-client limits use verified `X-Forwarded-For` only when the peer matches `SENDLY_TRUSTED_PROXIES`. Embedded static assets carry content hashes for conditional requests, and HTML remains `no-store`.
