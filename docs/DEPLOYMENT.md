# Deployment

Date: 2026-12-30

Status: target and release procedure for the Sendly stack. Production rollout verification is
recorded in [docs/VALIDATION.md](VALIDATION.md).

## Production target

- Host: `31.57.28.32`, SSH `root@31.57.28.32` with
  `ssh -i ~/.ssh/freenet-prod_ed25519 -o IdentitiesOnly=yes`.
- Public URL: `https://sendly.vexner.tech` (DNS points to `31.57.28.32`).
- Application root: `/opt/sendly` with `releases/<sha>`, atomic `current` symlink and
  private `shared/.env`.
- Compose project `sendly`, service `sendly`, container `sendly-sendly-1`, image
  `sendly-release:<sha>`, data volume `sendly_sendly-data`, loopback publish
  `127.0.0.1:8080:8080`.
- Shared edge reverse proxy: `/etc/vexner/Caddyfile` mounted read-only in container
  `vexner-caddy` (`caddy:2-alpine`, host network) with state volumes
  `vexner-caddy-config` and `vexner-caddy-data`. It routes `sendly.vexner.tech` to
  `127.0.0.1:8080` with `encode zstd gzip` for the static DOM assets, keeps
  `vexner.tech` (`127.0.0.1:8081`) and `kinoteka.vexner.tech` (`127.0.0.1:8082`) plus
  HTTP-to-HTTPS redirects.

## Build and release

The server has 1 CPU and about 1.9 GiB RAM, so the 191 KiB Rust/Wasm core build and static
Linux backend are produced on the local development machine:

```sh
make check
make build
scripts/build_web.sh
cargo build --manifest-path backend/Cargo.toml --release --locked \
  --target x86_64-unknown-linux-musl
```

The resulting static binary is uploaded as `sendly`, and a small runtime image is built
on the server from `debian:bookworm-slim` with `ca-certificates`, `wget`, UID/GID
`65532`, `/data` mode `0700`, and `/usr/local/bin/sendly`. The release directory is
populated from tracked files only with `git archive`; secrets are never committed.

## Release procedure

1. Record the current `main` commit and build the static binary and frontend assets
   from that exact revision.
2. Create `/opt/sendly/releases/<sha>` from `git archive`, write
   `/opt/sendly/shared/.env` (`0600`) with at least
   `SENDLY_PUBLIC_URL=https://sendly.vexner.tech`, and generate `image.override.yaml`:

   ```yaml
   services:
     sendly:
       image: sendly-release:<sha>
   ```

3. Build and smoke-test the new image in a temporary container on
   `127.0.0.1:18080` with the same read-only/cap-drop/UID/volume restrictions before
   touching production traffic.
4. Switch `/opt/sendly/current` atomically and run Compose in the release directory with
   `--env-file /opt/sendly/shared/.env -f compose.yaml -f image.override.yaml -p sendly`
   for the `sendly` service only. Never run `down -v` or remove volumes during updates.
5. Verify from the public Internet:

   - `GET https://sendly.vexner.tech/readyz` -> 200 `{"status":"ok"}`;
   - `GET /api/v1/config` reports `encryption: e2ee_aes_256_gcm_v1`;
   - `GET /` returns the Sendly HTML with `Cache-Control: no-store`, the four SPA
     sections switch in state without changing the URL and load without a visible QR flow,
     and `/assets/app_bg.wasm` is a native-DOM core under 2 MiB with no Rune snippets;
   - an E2EE upload (magic `SDENC001`, header `X-Sendly-Encryption`), metadata read,
     byte-exact download, short-code capsule retrieval and deletion succeed and cleanup
     removes the test file;
   - `https://vexner.tech` and `https://kinoteka.vexner.tech` stay available;
   - mobile Chromium and WebKit load the native DOM UI with WebGPU, WebGL, JSPI and canvas
     acceleration unavailable, with no page errors and no `<canvas>` element.

6. Record the deployed commit, image, release path, verification results and rollback
   path in `docs/VALIDATION.md`.

Rollback: point `/opt/sendly/current` back to the previous release directory and run
Compose `up -d --no-build` for `sendly` with the same environment file and volumes.
