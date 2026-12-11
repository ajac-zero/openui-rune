# Shared toolchain-version helpers for preflight/package scripts.
# Sourced, not executed. All probes here are read-only: callers set
# RUSTUP_AUTO_INSTALL=0 so rustup never downloads a toolchain as a
# side effect of merely checking versions.

# Required channel from a rust-toolchain.toml file: prints X.Y.Z or
# nothing when absent/unparseable.
toolchain_required_channel() {
    local file="$1"
    [ -f "$file" ] || return 0
    sed -n 's/^channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$file" | head -n 1
}

# First X.Y.Z-looking version in a string (e.g. rustc --version line).
toolchain_parse_version() {
    printf '%s\n' "$1" | sed -n 's/.*\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\).*/\1/p' | head -n 1
}

# Active rustc version without installing anything. Prints X.Y.Z or
# nothing (no rustc, or pinned toolchain not installed).
toolchain_active_rustc_version() {
    local out
    out="$(RUSTUP_AUTO_INSTALL=0 rustc --version 2>/dev/null)" || return 0
    toolchain_parse_version "$out"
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
