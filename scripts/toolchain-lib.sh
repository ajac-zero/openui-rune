# Shared toolchain-version helpers for preflight/package scripts.
# Sourced, not executed. Every probe here is read-only: helpers set
# RUSTUP_AUTO_INSTALL=0 inline per invocation so rustup can never
# download a toolchain as a side effect of merely checking. Callers
# that probe rustup outside these helpers (preflight exports the
# variable for its whole run) must follow the same rule; the only
# unguarded rustup invocations allowed anywhere are explicit opt-in
# installs (--install-toolchain / --install-target in package).

# Required channel from a rust-toolchain.toml file: prints X.Y.Z or
# nothing when absent/unparseable.
toolchain_required_channel() {
    local file="$1"
    [ -f "$file" ] || return 0
    sed -n 's/^channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$file" | head -n 1
}

# Version from a `rustc --version` line ONLY: the triple anchored
# immediately after the leading `rustc` token. Anchoring (instead of
# "last triple anywhere") matters: a greedy match would turn
# `rustc 12.1.0 (abc 9.9.9)` into 9.9.9 and `rustc 12.1.0` into 2.1.0.
# Non-rustc lines (e.g. cargo --version) yield nothing, deliberately.
toolchain_parse_version() {
    printf '%s\n' "$1" | sed -n 's/^[[:space:]]*rustc[[:space:]][[:space:]]*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n 1
}

# Active rustc version without installing anything. Prints X.Y.Z or
# nothing (no rustc, or pinned toolchain not installed).
toolchain_active_rustc_version() {
    local out
    out="$(RUSTUP_AUTO_INSTALL=0 rustc --version 2>/dev/null)" || return 0
    toolchain_parse_version "$out"
}

# True when `rustup target list --installed` contains triple $1.
# Read-only probe: guarded inline, so it can never auto-install a
# missing pinned toolchain even with no pin present (the exact hole
# a bare `rustup target list` probe had in preflight/package).
toolchain_target_installed() {
    RUSTUP_AUTO_INSTALL=0 rustup target list --installed 2>/dev/null | grep -qx "$1"
}

# True when version $1 >= version $2 (numeric X.Y.Z compare).
toolchain_version_ge() {
    local a="$1" b="$2" IFS=.
    local -a ap=($a) bp=($b)
    local i x y
    for i in 0 1 2; do
        x="${ap[$i]:-0}"
        y="${bp[$i]:-0}"
        if [ "$x" -gt "$y" ]; then
            return 0
        fi
        if [ "$x" -lt "$y" ]; then
            return 1
        fi
    done
    return 0
}
