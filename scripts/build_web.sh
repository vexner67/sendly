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

# Desktop keeps the original Rune frontend bytes. Mobile touch devices use the
# lightweight native DOM bundle above.
rune_root="$root/frontend/rune"
rune_out="$out/rune"
CARGO_TARGET_DIR="$root/frontend/target" cargo build \
  --manifest-path "$rune_root/Cargo.toml" \
  --lib \
  --target wasm32-unknown-unknown \
  --release \
  --locked
rune_wasm="$root/frontend/target/wasm32-unknown-unknown/release/sendly_web_rune.wasm"
if [ ! -f "$rune_wasm" ]; then
  echo "missing Rune wasm artifact: $rune_wasm" >&2
  exit 1
fi
mkdir -p "$rune_out"
wasm-bindgen --target web --out-dir "$rune_out" --out-name app --remove-name-section "$rune_wasm"
python3 "$root/scripts/patch_web_bridge.py" "$rune_out"

# Rune fetches its full browser Inter faces from the module directory when cut-Inter text is
# shaped. Copy them from the pinned Rune checkout so desktop stays self-hosted.
rev_short="$(sed -n 's/.*rev = "\([0-9a-f]*\)".*/\1/p' "$rune_root/Cargo.toml" | cut -c1-7)"
font_dir=""
for candidate in "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/rune-*/*/crates/rune/assets/web; do
  case "$candidate" in
    */"$rev_short"*/crates/rune/assets/web)
      if [ -d "$candidate" ]; then
        font_dir="$candidate"
        break
      fi
      ;;
  esac
done
if [ -z "$font_dir" ]; then
  echo "could not locate Rune web fonts for revision $rev_short" >&2
  exit 1
fi
for font in Inter-Regular.ttf Inter-Medium.ttf Inter-SemiBold.ttf; do
  if [ ! -f "$font_dir/$font" ]; then
    echo "missing Rune web font: $font_dir/$font" >&2
    exit 1
  fi
  cp "$font_dir/$font" "$rune_out/$font"
done
rune_dir="$(dirname "$(dirname "$font_dir")")"
license="$rune_dir/../rune-text-fonts/assets/Inter-LICENSE.txt"
if [ -f "$license" ]; then
  cp "$license" "$rune_out/Inter-LICENSE.txt"
fi
echo "built Sendly frontend into $out"
