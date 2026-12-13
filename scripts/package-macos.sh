#!/usr/bin/env bash
# Build Rune — Incident Desk (binary: travel-workbench) into a macOS .app bundle.
#
# Run this ON a Mac (it refuses elsewhere). It builds from the pinned
# Cargo.lock, stages RuneIncidentDesk.app/Contents/{MacOS,Resources},
# writes an Info.plist in the same shape Rune's own scripts/mac-app
# uses, and ad-hoc signs the bundle (override with MAC_APP_SIGN).
# No notarization, no App Store submission, no credentials.
#
# Usage:
#   scripts/package-macos.sh [--arch arm64|x86_64|host] [--install-target] [--install-toolchain]
#
# Toolchain: the repo pins an exact tested Rust in
# rust-toolchain.toml. This script checks it (without installing)
# and fails actionably when it is missing/too old, unless
# --install-toolchain is given explicitly. It never changes your
# rustup default toolchain.
#
# Metal: `xcrun metal` is NOT required to build this app — Rune
# embeds committed .metallib files (its build script only warns if
# they are stale). The offline Metal compiler is only needed to
# regenerate Rune's shader libraries, which this packaging does not do.
#
# First run on the target Mac: the bundle is ad-hoc signed, not
# notarized, so Gatekeeper may refuse a plain double-click:
# right-click the app and choose Open.
set -euo pipefail

cd "$(dirname "$0")/.."
# shellcheck source=toolchain-lib.sh
. scripts/toolchain-lib.sh

ARCH=host
INSTALL_TARGET=0
INSTALL_TOOLCHAIN=0
while [ $# -gt 0 ]; do
    case "$1" in
        --arch) ARCH="$2"; shift 2 ;;
        --install-target) INSTALL_TARGET=1; shift ;;
        --install-toolchain) INSTALL_TOOLCHAIN=1; shift ;;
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

# Pinned toolchain gate (read-only probe unless --install-toolchain).
REQUIRED="$(toolchain_required_channel rust-toolchain.toml)"
ACTIVE="$(toolchain_active_rustc_version)"
if [ -z "$REQUIRED" ]; then
    echo "error: no channel pin in rust-toolchain.toml" >&2
    exit 2
fi
if [ -z "$ACTIVE" ] || ! toolchain_version_ge "$ACTIVE" "$REQUIRED"; then
    CURRENT="${ACTIVE:-<pinned toolchain not installed>}"
    if [ "$INSTALL_TOOLCHAIN" = 1 ]; then
        echo "installing pinned Rust toolchain $REQUIRED (minimal profile) ..."
        rustup toolchain install "$REQUIRED" --profile minimal
        ACTIVE="$(toolchain_active_rustc_version)"
    fi
    if [ -z "$ACTIVE" ] || ! toolchain_version_ge "$ACTIVE" "$REQUIRED"; then
        echo "error: active rustc is $CURRENT, but this repo pins $REQUIRED (locked deps require it; e.g. parlance 0.1.2 needs rustc >= 1.96)." >&2
        echo "Install the project toolchain (does not change your rustup default):" >&2
        echo "  rustup toolchain install $REQUIRED --profile minimal" >&2
        echo "or re-run with --install-toolchain. Script downloads nothing by itself." >&2
        exit 2
    fi
fi
echo "using rustc $ACTIVE (pinned $REQUIRED)"

# Read-only target probe via the guarded lib helper (inline
# RUSTUP_AUTO_INSTALL=0): with an overridden/missing pin context
# this check must never auto-install a toolchain. The only
# unguarded rustup calls in this script are the explicit opt-ins
# (--install-toolchain above, --install-target below). Deliberately
# no script-wide export here: it would neuter those opt-ins.
if ! toolchain_target_installed "$TARGET"; then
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

APP="dist/RuneIncidentDesk.app"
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

# Info.plist via macOS-native PlistBuddy (no python3 dependency).
# $PLIST must NOT pre-exist as an empty file: PlistBuddy rejects
# zero-length files ("Cannot parse a NULL or zero-length data";
# the old `: >` init caused the real M1 failure at 277db4b). It
# creates a valid plist when the file is absent (probed on the M1:
# Add on a nonexistent path succeeds, plutil -lint PASS), and the
# .app dir was rm -rf'd and recreated above, so just Add directly.
PLIST="$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Add :CFBundleName string Rune Incident Desk" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :CFBundleDisplayName string Rune Incident Desk" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :CFBundleIdentifier string dev.local.openui-rune.incidentdesk" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :CFBundleExecutable string travel-workbench" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :CFBundlePackageType string APPL" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :CFBundleShortVersionString string 0.1.0" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :LSMinimumSystemVersion string 13.0" "$PLIST"
/usr/libexec/PlistBuddy -c "Add :NSHighResolutionCapable bool true" "$PLIST"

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
