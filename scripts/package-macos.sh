#!/usr/bin/env bash
# Build the travel-workbench demo into a macOS .app bundle.
#
# Run this ON a Mac (it refuses elsewhere). It builds from the pinned
# Cargo.lock, stages TravelWorkbench.app/Contents/{MacOS,Resources},
# writes an Info.plist in the same shape Rune's own scripts/mac-app
# uses, and ad-hoc signs the bundle (override with MAC_APP_SIGN).
# No notarization, no App Store submission, no credentials.
#
# Usage:
#   scripts/package-macos.sh [--arch arm64|x86_64|host] [--install-target]
#
# First run on the target Mac: the bundle is ad-hoc signed, not
# notarized, so Gatekeeper may refuse a plain double-click. Either
# right-click the app and choose Open, or run:
#   xattr -dr com.apple.quarantine TravelWorkbench.app
# then open it normally.
set -euo pipefail

cd "$(dirname "$0")/.."

ARCH=host
INSTALL_TARGET=0
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) ARCH="$2"; shift 2 ;;
        --install-target) INSTALL_TARGET=1; shift ;;
        *) echo "unknown arg: $1" >&2; exit 2 ;;
    esac
done

if [ "$(uname -s)" != "Darwin" ]; then
    echo "error: this script must run on macOS (got $(uname -s))." >&2
    echo "It was prepared and reviewed on Linux; the macOS build itself is" >&2
    echo "unverified until run on a real Mac. See scripts/preflight-macos.sh." >&2
    exit 2
fi

case "$ARCH" in
    host)
        case "$(uname -m)" in
            arm64) TARGET=aarch64-apple-darwin ;;
            x86_64) TARGET=x86_64-apple-darwin ;;
            *) echo "error: unsupported host arch $(uname -m)" >&2; exit 2 ;;
        esac
        ;;
    arm64) TARGET=aarch64-apple-darwin ;;
    x86_64) TARGET=x86_64-apple-darwin ;;
    *) echo "error: --arch must be arm64, x86_64 or host (got $ARCH)" >&2; exit 2 ;;
esac

command -v cargo >/dev/null || { echo "error: cargo not on PATH (install Rust via rustup, then re-run)" >&2; exit 2; }

if ! rustup target list --installed 2>/dev/null | grep -qx "$TARGET"; then
    if [ "$INSTALL_TARGET" = 1 ]; then
        echo "installing Rust target $TARGET ..."
        rustup target add "$TARGET"
    else
        echo "error: Rust target $TARGET is not installed." >&2
        echo "Install it with: rustup target add $TARGET" >&2
        echo "(or re-run with --install-target)" >&2
        exit 2
    fi
fi

# One locked build path: prefetch pinned dependencies (network may
# be needed once on a fresh Mac), then build fully offline. A compile
# error surfaces once, as-is — never silently retried online.
echo "prefetching locked dependencies ..."
cargo fetch --locked
echo "building travel-workbench for $TARGET (locked, offline) ..."
cargo build --release --locked --offline -p travel-workbench --target "$TARGET"

BIN="target/$TARGET/release/travel-workbench"
[ -x "$BIN" ] || { echo "error: built binary missing at $BIN" >&2; exit 2; }

APP="dist/TravelWorkbench.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/travel-workbench"
chmod +x "$APP/Contents/MacOS/travel-workbench"

# Offline demo assets + attribution notices travel with the app.
# Required files: a missing notice/photo fails the package loudly
# (set -e) instead of silently shipping an unattributed bundle. The
# demo program text itself is embedded in the binary (program.rs);
# no mislabeled .openui copy is staged.
cp THIRD_PARTY.md "$APP/Contents/Resources/"
cp crates/openui-rune/lucide-LICENSE.txt "$APP/Contents/Resources/"
cp crates/travel-workbench/fixtures/test-photo.png "$APP/Contents/Resources/"

python3 - "$APP/Contents/Info.plist" <<'PY'
import plistlib, sys
plist = dict(
    CFBundleName="TravelWorkbench",
    CFBundleDisplayName="TravelWorkbench",
    CFBundleIdentifier="dev.local.openui-rune.travelworkbench",
    CFBundleExecutable="travel-workbench",
    CFBundlePackageType="APPL",
    CFBundleShortVersionString="0.1.0",
    LSMinimumSystemVersion="13.0",
    NSHighResolutionCapable=True,
)
with open(sys.argv[1], "wb") as f:
    plistlib.dump(plist, f)
PY

IDENTITY="${MAC_APP_SIGN:--}"
echo "signing with identity: $IDENTITY"
codesign --force --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict "$APP"

echo ""
echo "built: $APP"
file "$APP/Contents/MacOS/travel-workbench" || true
echo ""
echo "First run (unsigned ad-hoc build, not notarized):"
echo "  right-click $APP -> Open (choose Open in the Gatekeeper dialog)"
echo "The app opens on the keyless deterministic replay. For the local"
echo "network demo, in another terminal from the repo root:"
echo "  cargo build -p travel-workbench --bin fixture_server && ./target/debug/fixture_server --port 18765"
echo "  ./target/release/travel-workbench --url http://127.0.0.1:18765/sse"
echo "(adjust the binary path for the --target triple you built)."
