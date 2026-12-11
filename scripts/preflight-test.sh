#!/usr/bin/env bash
# Fixture tests for scripts/toolchain-lib.sh (runs anywhere, no Mac
# or network needed). Exit non-zero on the first failed expectation
# summary; prints PASS/FAIL per case.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=toolchain-lib.sh
. "$SCRIPT_DIR/toolchain-lib.sh"

fails=0
check() { # check <label> <expected:0|1> <actual status>
    if [ "$2" = "$3" ]; then
        printf 'PASS  %s\n' "$1"
    else
        printf 'FAIL  %s (expected status %s, got %s)\n' "$1" "$2" "$3"
        fails=$((fails + 1))
    fi
}

# Channel parsing from a rust-toolchain.toml-shaped file.
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
printf '[toolchain]\nchannel = "1.100.0"\nprofile = "minimal"\n' > "$TMP/rust-toolchain.toml"
got="$(toolchain_required_channel "$TMP/rust-toolchain.toml")"
[ "$got" = "1.100.0" ]; check "parse pinned channel" 0 $?
got="$(toolchain_required_channel "$TMP/absent.toml")"
[ -z "$got" ]; check "absent file yields empty channel" 0 $?

# Version extraction from rustc --version lines. Anchored after the
# leading `rustc` token: multi-digit major/minor and nightly suffix
# parse whole; a later triple in the line must NOT win (the old
# greedy regex returned 9.9.9 / 2.1.0 for these).
got="$(toolchain_parse_version 'rustc 1.95.0 (abc123 2026-01-01)')"
[ "$got" = "1.95.0" ]; check "parse rustc 1.95.0 line" 0 $?
got="$(toolchain_parse_version 'rustc 1.100.0-nightly (x)')"
# nightly suffix after patch still yields the numeric triple.
[ "$got" = "1.100.0" ]; check "parse rustc nightly line" 0 $?
got="$(toolchain_parse_version 'rustc 12.1.0 (abc123 2026-01-01)')"
[ "$got" = "12.1.0" ]; check "parse two-digit major 12.1.0 (not 2.1.0)" 0 $?
got="$(toolchain_parse_version 'rustc 12.11.0-nightly (deadbeef 2026-01-01)')"
[ "$got" = "12.11.0" ]; check "parse 12.11.0-nightly (major+minor multi-digit)" 0 $?
got="$(toolchain_parse_version 'rustc 1.100.0 (abc123 2026-01-01) 9.9.9')"
[ "$got" = "1.100.0" ]; check "anchored triple wins over later 9.9.9 (not greedy-last)" 0 $?
got="$(toolchain_parse_version 'rustc 1.100.0')"
[ "$got" = "1.100.0" ]; check "parse bare rustc line (no suffix)" 0 $?
got="$(toolchain_parse_version 'cargo 1.100.0 (abc123 2026-01-01)')"
[ -z "$got" ]; check "non-rustc line yields nothing (anchored)" 0 $?

# Version gate matrix against the pin (the M1 failure: stable 1.95
# and default 1.86 must REJECT; 1.96+ deps floor is below the pin).
for spec in "1.86.0:1" "1.95.0:1" "1.96.0:1" "1.99.9:1" "1.100.0:0" "1.100.1:0" "1.101.0:0" "2.0.0:0"; do
    ver="${spec%%:*}"
    want="${spec##*:}"
    if toolchain_version_ge "$ver" "1.100.0"; then st=0; else st=1; fi
    check "version_ge $ver vs 1.100.0 (want reject=$want)" "$want" "$st"
done

# --- Mocked-Darwin read-only contract fixture ----------------------
# Fake uname/sw_vers/xcode-select/xcrun/codesign plus logging mock
# rustc/rustup/cargo. The rustc mock simulates the MISSING-PIN case
# (probe fails, as rustup does with RUSTUP_AUTO_INSTALL=0 and no pin
# installed) — nothing here can download anything: the mocks only
# log argv + the guard env var and exit. Assertions: preflight (and
# package, to its toolchain gate) FAIL with the install command,
# every rustc/rustup probe carried RUSTUP_AUTO_INSTALL=0, no probe
# invoked an install action, and the probes really happened.
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
MOCKBIN="$TMP/mockbin"
mkdir -p "$MOCKBIN" "$TMP/cargohome/git/checkouts/rune-0000000"
export MOCK_LOG="$TMP/mock-calls.log"
: > "$MOCK_LOG"

cat > "$MOCKBIN/uname" <<'EOF'
#!/bin/sh
case "${1:-}" in
    -s) echo Darwin ;;
    -m) echo arm64 ;;
    -r) echo 24.0.0 ;;
    *) echo Darwin ;;
esac
EOF
printf '#!/bin/sh\necho 15.0\n' > "$MOCKBIN/sw_vers"
printf '#!/bin/sh\necho /Library/Developer/CommandLineTools\n' > "$MOCKBIN/xcode-select"
printf '#!/bin/sh\nexit 1\n' > "$MOCKBIN/xcrun"
printf '#!/bin/sh\nexit 0\n' > "$MOCKBIN/codesign"
printf '#!/bin/sh\nexit 0\n' > "$MOCKBIN/cargo"
cat > "$MOCKBIN/rustc" <<'EOF'
#!/bin/sh
echo "rustc $* RUSTUP_AUTO_INSTALL=${RUSTUP_AUTO_INSTALL:-UNSET}" >> "$MOCK_LOG"
echo "error: toolchain '1.100.0-x86_64-unknown-linux-gnu' is not installed" >&2
exit 1
EOF
cat > "$MOCKBIN/rustup" <<'EOF'
#!/bin/sh
echo "rustup $* RUSTUP_AUTO_INSTALL=${RUSTUP_AUTO_INSTALL:-UNSET}" >> "$MOCK_LOG"
exit 1
EOF
chmod +x "$MOCKBIN"/*

mock_run() { # mock_run <label> <script> <want-exit>
    local label="$1" script="$2" want="$3" out st
    : > "$MOCK_LOG"
    out="$(env -i PATH="$MOCKBIN:/usr/bin:/bin" HOME="$TMP" CARGO_HOME="$TMP/cargohome" \
        MOCK_LOG="$MOCK_LOG" bash "$REPO_ROOT/$script" 2>&1)"
    st=$?
    check "$label exits $want under mock Darwin + missing pin" "$want" "$st"
    printf '%s\n' "$out" | grep -q 'rustup toolchain install 1.100.0 --profile minimal'
    check "$label prints actionable pinned-toolchain install command" 0 $?
    grep -q '^rustc .*RUSTUP_AUTO_INSTALL=0$' "$MOCK_LOG"
    check "$label rustc probe ran guarded (RUSTUP_AUTO_INSTALL=0)" 0 $?
    if grep -v 'RUSTUP_AUTO_INSTALL=0$' "$MOCK_LOG" | grep -q .; then st=1; else st=0; fi
    check "$label: NO unguarded rustc/rustup probe in mock log" 0 "$st"
    if grep -Eq 'rustup (toolchain install|target add)' "$MOCK_LOG"; then st=1; else st=0; fi
    check "$label: no install action invoked (toolchain install / target add)" 0 "$st"
}

mock_run "preflight-macos.sh" "scripts/preflight-macos.sh" 1
grep -q '^rustup target list --installed .*RUSTUP_AUTO_INSTALL=0$' "$MOCK_LOG"
check "preflight target probe ran guarded (the fixed hole)" 0 $?

mock_run "package-macos.sh" "scripts/package-macos.sh" 2

# Static guard: the bare probe must not reappear outside the lib.
if grep -n 'rustup target list' "$REPO_ROOT/scripts/preflight-macos.sh" \
        "$REPO_ROOT/scripts/package-macos.sh" >/dev/null 2>&1; then st=1; else st=0; fi
check "no bare 'rustup target list' probe outside toolchain-lib.sh" 0 "$st"
grep -q 'rustup target list' "$SCRIPT_DIR/toolchain-lib.sh"
check "guarded probe lives once in toolchain-lib.sh" 0 $?

# --- Mock-PlistBuddy fixture (Info.plist init regression) ----------
# Real failure on M1: `: > "$PLIST"` zero-length init ->
# PlistBuddy "Cannot parse a NULL or zero-length data". The mock
# reproduces that refusal; the helper must init a valid minimal
# plist so all Adds succeed. Control case proves the mock bites.
cat > "$MOCKBIN/PlistBuddy" <<'EOF'
#!/bin/sh
for last; do :; done
if [ -f "$last" ] && [ ! -s "$last" ]; then
    echo "Cannot parse a NULL or zero-length data / Error Reading File: $last" >&2
    exit 1
fi
printf '%s\n' "$2" >> "$last"
EOF
chmod +x "$MOCKBIN/PlistBuddy"

# shellcheck source=app-plist.sh
. "$SCRIPT_DIR/app-plist.sh"
PLISTBUDDY_BIN="$MOCKBIN/PlistBuddy" write_travelworkbench_plist "$TMP/Info.plist"
check "plist helper succeeds against mock PlistBuddy" 0 $?
for key in CFBundleName CFBundleDisplayName CFBundleIdentifier CFBundleExecutable \
           CFBundlePackageType CFBundleShortVersionString LSMinimumSystemVersion \
           NSHighResolutionCapable; do
    grep -q ":$key " "$TMP/Info.plist"
    check "plist contains $key" 0 $?
done
grep -q '<plist version="1.0">' "$TMP/Info.plist"
check "plist initialized as valid minimal document" 0 $?

: > "$TMP/Empty.plist"
"$MOCKBIN/PlistBuddy" -c "Add :CFBundleName string TravelWorkbench" "$TMP/Empty.plist" 2>/dev/null
check "control: mock PlistBuddy rejects zero-length plist (old bug)" 1 $?

if grep -Fq ': > "$PLIST"' "$REPO_ROOT/scripts/package-macos.sh"; then st=1; else st=0; fi
check "package script has no zero-length plist init" 0 "$st"
grep -q 'write_travelworkbench_plist "$PLIST"' "$REPO_ROOT/scripts/package-macos.sh"
check "package script uses the plist helper" 0 $?

if [ "$fails" = 0 ]; then
    echo "all toolchain fixture checks passed"
else
    echo "$fails toolchain fixture check(s) FAILED" >&2
fi
exit "$fails"
