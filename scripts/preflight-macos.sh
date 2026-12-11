#!/usr/bin/env bash
# Read-only macOS playtest preflight for openui-rune.
#
# Run this ON the Mac you plan to build on. It changes nothing: it
# reports PASS/WARN/FAIL per prerequisite and exits non-zero if any
# FAIL. Run on Linux it honestly reports FAIL for the Darwin-only
# items (that is the expected blocked state, not a packaging proof).
set -uo pipefail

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

# Xcode command line tools (compiler/linker/SDK for the Metal backend)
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
fi

# Rust toolchain + targets
if command -v cargo >/dev/null && command -v rustc >/dev/null; then
    pass "cargo/rustc: $(rustc --version)"
else
    bad "cargo/rustc not on PATH (install Rust via https://rustup.rs)"
fi
if command -v rustup >/dev/null; then
    if [ -n "$HOST_TARGET" ] && rustup target list --installed 2>/dev/null | grep -qx "$HOST_TARGET"; then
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

# python3 (used by package-macos.sh only to write Info.plist)
if command -v python3 >/dev/null; then
    pass "python3: $(python3 --version 2>&1)"
else
    bad "python3 not found (needed to write Info.plist)"
fi

echo ""
if [ "$fail" = 0 ]; then
    echo "preflight: OK — run scripts/package-macos.sh"
else
    echo "preflight: FAIL — fix the items above, then re-run"
fi
exit "$fail"
