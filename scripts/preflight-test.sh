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

# Version extraction from rustc --version lines.
got="$(toolchain_parse_version 'rustc 1.95.0 (abc123 2026-01-01)')"
[ "$got" = "1.95.0" ]; check "parse rustc 1.95.0 line" 0 $?
got="$(toolchain_parse_version 'rustc 1.100.0-nightly (x)')"; 
# nightly suffix after patch still yields the numeric triple.
[ "$got" = "1.100.0" ]; check "parse rustc nightly line" 0 $?

# Version gate matrix against the pin (the M1 failure: stable 1.95
# and default 1.86 must REJECT; 1.96+ deps floor is below the pin).
for spec in "1.86.0:1" "1.95.0:1" "1.96.0:1" "1.99.9:1" "1.100.0:0" "1.100.1:0" "1.101.0:0" "2.0.0:0"; do
    ver="${spec%%:*}"
    want="${spec##*:}"
    if toolchain_version_ge "$ver" "1.100.0"; then st=0; else st=1; fi
    check "version_ge $ver vs 1.100.0 (want reject=$want)" "$want" "$st"
done

if [ "$fails" = 0 ]; then
    echo "all toolchain fixture checks passed"
else
    echo "$fails toolchain fixture check(s) FAILED" >&2
fi
exit "$fails"
