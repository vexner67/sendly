#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$root/backend/assets"
profile="release"
target="release"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --dev)
      profile="debug"
      target="debug"
      shift
      ;;
    --out)
      if [ "$#" -lt 2 ]; then
        echo "usage: $0 [--dev] [--out DIR]" >&2
        exit 2
      fi
      out="$2"
      shift 2
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo is required to build the Sendly frontend core" >&2
  exit 1
fi
if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "wasm-bindgen CLI matching frontend/Cargo.lock is required" >&2
  exit 1
fi

lock_version="$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = "|"/, ""); print; exit }' "$root/frontend/Cargo.lock")"
cli_version="$(wasm-bindgen --version | awk '{print $2}')"
if [ -z "$lock_version" ] || [ "$lock_version" != "$cli_version" ]; then
  echo "wasm-bindgen CLI version $cli_version does not match Cargo.lock $lock_version" >&2
  exit 1
fi

if [ "$profile" = "release" ]; then
  cargo build \
    --manifest-path "$root/frontend/Cargo.toml" \
    --lib \
    --target wasm32-unknown-unknown \
    --release
else
  cargo build \
    --manifest-path "$root/frontend/Cargo.toml" \
    --lib \
    --target wasm32-unknown-unknown
fi

wasm="$root/frontend/target/wasm32-unknown-unknown/$target/sendly_web.wasm"
if [ ! -f "$wasm" ]; then
  echo "missing wasm artifact: $wasm" >&2
  exit 1
fi

mkdir -p "$out"
find "$out" -mindepth 1 -maxdepth 1 ! -name '.keep' -exec rm -rf {} +
wasm-bindgen --target web --out-dir "$out" --out-name app --remove-name-section --no-typescript "$wasm"
cp "$root/frontend/web/favicon.svg" "$root/frontend/web/sendly-logo.svg" "$out/"
cp "$root/frontend/web/index.html" "$root/frontend/web/boot.js" \
  "$root/frontend/web/boot.css" "$root/frontend/web/app.css" \
  "$root/frontend/web/ui.js" "$out/"
mkdir -p "$out/fonts"
cp "$root/frontend/web/fonts/"* "$out/fonts/"
echo "built Sendly frontend into $out"
