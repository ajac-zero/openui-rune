#!/usr/bin/env bash
# Read-only macOS playtest preflight for openui-rune.
#
# Run this ON the Mac you plan to build on. It changes nothing: it
# reports PASS/WARN/FAIL per prerequisite and exits non-zero if any
# FAIL. Run on Linux it honestly reports FAIL for the Darwin-only
# items (that is the expected blocked state, not a packaging proof).
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
# shellcheck source=toolchain-lib.sh
. "$SCRIPT_DIR/toolchain-lib.sh"

# Read-only contract for the WHOLE run: exported here, before any
# rustc/rustup probe below, so every present and future probe in
# this script inherits it. A bare rustup target-list probe with
# the project pin missing would otherwise auto-install the pinned
# toolchain during a supposedly read-only check. Exporting
# changes no user/global config; nothing in preflight installs.
export RUSTUP_AUTO_INSTALL=0

fail=0
pass() { printf 'PASS  %s\n' "$1"; }
warn() { printf 'WARN  %s\n' "$1"; }
bad()  { printf 'FAIL  %s\n' "$1"; fail=1; }

echo "== openui-rune macOS preflight =="

# OS / arch
if [ "$(uname -s)" = "Darwin" ]; then
    pass "running on macOS ($(sw_vers -productVersion 2>/dev/null || uname -r))"
    case "$(uname -m)" in
        arm64) HOST_TARGET=aarch64-apple-darwin; pass "host arch arm64" ;;
        x86_64) HOST_TARGET=x86_64-apple-darwin; pass "host arch x86_64" ;;
        *) bad "host arch $(uname -m) is neither arm64 nor x86_64"; HOST_TARGET="" ;;
    esac
else
    bad "not macOS (uname -s = $(uname -s)); packaging must run on a Mac"
    HOST_TARGET=""
fi

# Xcode command line tools (C compiler/linker/SDK). The offline Metal
# shader compiler (`xcrun metal`) is NOT needed to build this app:
# Rune embeds committed .metallib files and its build script only
# warns if they are stale (verified in rune-render/build.rs and
# scripts/precompile-metal-shaders.sh: "App builds embed the committed
# libraries and do not run xcrun"). It is only needed to regenerate
# shader libraries. Metal itself is used at runtime via wgpu/MTL.
if [ "$(uname -s)" = "Darwin" ]; then
    if xcode-select -p >/dev/null 2>&1; then
        pass "Xcode CLT at $(xcode-select -p)"
    else
        bad "Xcode Command Line Tools missing (xcode-select --install)"
    fi
    if command -v codesign >/dev/null; then
        pass "codesign available"
    else
        bad "codesign not found (needed for ad-hoc signing)"
    fi
    if [ -x /usr/libexec/PlistBuddy ]; then
        pass "PlistBuddy available (Info.plist generation)"
    else
        bad "PlistBuddy not found at /usr/libexec/PlistBuddy (needed to write Info.plist)"
    fi
    if xcrun -sdk macosx --find metal >/dev/null 2>&1; then
        pass "xcrun metal available (only needed to regenerate Rune shader libraries)"
    else
        warn "xcrun metal absent — NOT required for this app build (committed metallibs are embedded); only shader regeneration needs it"
    fi
fi

# Rust toolchain: the project pins an exact tested channel in
# rust-toolchain.toml. This preflight is read-only — the export at
# the top sets RUSTUP_AUTO_INSTALL=0 for the whole run (and lib
# helpers guard inline too), so checking versions — including the
# rustup target probe below — never downloads a toolchain. (Cargo
# itself, run inside the repo, follows the pin and installs it
# minimal-profile on first use; that is rustup's project pin
# behavior and never changes your global default.)
REQUIRED="$(toolchain_required_channel "$REPO_ROOT/rust-toolchain.toml")"
ACTIVE="$(toolchain_active_rustc_version)"
if ! command -v rustc >/dev/null; then
    bad "rustc not on PATH (install Rust via https://rustup.rs, then the pinned toolchain below)"
elif [ -z "$REQUIRED" ]; then
    warn "no channel pin in rust-toolchain.toml; active rustc: ${ACTIVE:-<unavailable>}"
elif [ -z "$ACTIVE" ]; then
    bad "pinned toolchain $REQUIRED is not installed (active rustc probe failed); install it with: rustup toolchain install $REQUIRED --profile minimal"
elif toolchain_version_ge "$ACTIVE" "$REQUIRED"; then
    pass "rustc $ACTIVE >= pinned $REQUIRED (rust-toolchain.toml)"
else
    bad "rustc $ACTIVE is below pinned $REQUIRED (rust-toolchain.toml); locked deps need newer (e.g. parlance 0.1.2 requires rustc 1.96). Install the project toolchain with: rustup toolchain install $REQUIRED --profile minimal"
fi
if command -v rustup >/dev/null; then
    active_show="$(rustup show active-toolchain 2>/dev/null || true)"
    [ -n "$active_show" ] && pass "active toolchain: $active_show"
fi
if command -v rustup >/dev/null; then
    if [ -n "$HOST_TARGET" ] && toolchain_target_installed "$HOST_TARGET"; then
        pass "Rust target installed: $HOST_TARGET"
    elif [ -n "$HOST_TARGET" ]; then
        bad "Rust target $HOST_TARGET missing (rustup target add $HOST_TARGET)"
    fi
else
    warn "rustup not found; cannot verify installed targets"
fi

# Pinned dependencies already vendored in the cargo cache? First build
# needs network for the pinned Rune git rev + crates unless the cache
# is warm. The script only reports; it never downloads.
if [ -n "${CARGO_HOME:-}" ] && [ -d "${CARGO_HOME}/git/checkouts" ]; then
    if ls "${CARGO_HOME}/git/checkouts"/rune-* >/dev/null 2>&1; then
        pass "pinned Rune checkout present in $CARGO_HOME/git/checkouts"
    else
        warn "no Rune checkout in cargo cache yet (first build needs network, or a warm cache)"
    fi
else
    warn "CARGO_HOME unset or cache not found; first build may need network"
fi


echo ""
if [ "$fail" = 0 ]; then
    echo "preflight: OK — run scripts/package-macos.sh"
else
    echo "preflight: FAIL — fix the items above, then re-run"
fi
exit "$fail"
