#!/usr/bin/env bash
set -euo pipefail

OUT="${1:-target/web}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

WB_VER="$(python3 -c 'import tomllib; print(next(p["version"] for p in tomllib.load(open("Cargo.lock","rb"))["package"] if p["name"]=="wasm-bindgen"))')"
if ! command -v wasm-bindgen >/dev/null 2>&1 || [[ "$(wasm-bindgen --version)" != "wasm-bindgen $WB_VER" ]]; then
  echo "error: install wasm-bindgen-cli $WB_VER: cargo install wasm-bindgen-cli --version $WB_VER --locked" >&2
  exit 1
fi

cargo build --locked --release --target wasm32-unknown-unknown -p travel-workbench --lib --features webgl

WASM="target/wasm32-unknown-unknown/release/travel_workbench.wasm"
rm -rf "$OUT"
mkdir -p "$OUT"
wasm-bindgen --target web --out-dir "$OUT" --out-name app --no-typescript "$WASM"

# Rune embeds a subset of Inter and fetches the full faces from beside app.js.
RUNE_FONTS="$(cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown |
  python3 -c 'import json,os,sys; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"]=="rune-text-fonts"))')/assets"
cp "$RUNE_FONTS"/web/Inter-{Regular,Medium,SemiBold}.ttf "$RUNE_FONTS/Inter-LICENSE.txt" "$OUT/"

if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -Oz -o "$OUT/app_bg.wasm.opt" "$OUT/app_bg.wasm"
  mv "$OUT/app_bg.wasm.opt" "$OUT/app_bg.wasm"
fi

hash16() {
  python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest()[:16])' "$1"
}

JS_HASH="$(hash16 "$OUT/app.js")"
WASM_HASH="$(hash16 "$OUT/app_bg.wasm")"

cat > "$OUT/index.html" <<HTML
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<meta name="color-scheme" content="dark light">
<title>OpenUI-Rune — Native UI as it streams</title>
<link rel="preload" as="fetch" href="./app_bg.wasm?v=${WASM_HASH}" crossorigin>
<style>
  html,body{margin:0;width:100%;height:100%;overflow:hidden;overscroll-behavior:none;touch-action:pinch-zoom;background:#0b0c11;color:#fff6e3}
  #status{font:15px/1.5 system-ui,-apple-system,sans-serif;padding:28px;color:#b4bcc9}
  :focus-visible{outline:2px solid var(--rune-focus,Highlight);outline-offset:2px}
</style>
<main id="status" aria-live="polite">Loading OpenUI-Rune (WebAssembly)…</main>
<script type="module">
import init from './app.js?v=${JS_HASH}';
try {
  await init({ module_or_path: './app_bg.wasm?v=${WASM_HASH}' });
  document.querySelector('#status')?.remove();
} catch (error) {
  document.querySelector('#status').textContent = 'Failed to start OpenUI-Rune: ' + String(error);
  console.error(error);
}
</script>
</html>
HTML

touch "$OUT/.nojekyll"
ls -lh "$OUT/index.html" "$OUT/app.js" "$OUT/app_bg.wasm"
