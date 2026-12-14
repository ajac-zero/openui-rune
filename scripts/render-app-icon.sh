#!/usr/bin/env bash
# Optional artwork rebuild on macOS (librsvg + iconutil). Packaging uses
# the checked-in ICNS so a normal offline build needs no graphics tools.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
icons="$tmp/OpenUIRune.iconset"
mkdir "$icons"

# The same silhouette as the header, on a dark continuous-corner tile.
cat > "$tmp/tile.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2=".35" y2="1">
      <stop stop-color="#263754"/><stop offset="1" stop-color="#090e1a"/>
    </linearGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">
      <stop stop-color="#647796"/><stop offset="1" stop-color="#151d30"/>
    </linearGradient>
    <linearGradient id="ink" x1=".15" y1="0" x2=".65" y2="1">
      <stop stop-color="#86f5ff"/><stop offset=".53" stop-color="#459fff"/>
      <stop offset="1" stop-color="#7572ff"/>
    </linearGradient>
  </defs>
  <path fill="url(#tile)" stroke="url(#rim)" stroke-width="6"
        d="M390 103H634Q808 103 865 159Q921 216 921 390V634Q921 808 865 865Q808 921 634 921H390Q216 921 159 865Q103 808 103 634V390Q103 216 159 159Q216 103 390 103Z"/>
  <g transform="translate(218 213) scale(23)">
SVG
sed -n '/<path /s/currentColor/url(#ink)/p' assets/rune.svg >> "$tmp/tile.svg"
grep -q '<path fill="url(#ink)"' "$tmp/tile.svg"
echo '</g></svg>' >> "$tmp/tile.svg"

for size in 16 32 128 256 512; do
    file="$icons/icon_${size}x${size}"
    rsvg-convert -w "$size" "$tmp/tile.svg" -o "$file.png"
    rsvg-convert -w "$((size * 2))" "$tmp/tile.svg" -o "$file@2x.png"
done
iconutil -c icns "$icons" -o assets/OpenUIRune.icns
