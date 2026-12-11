# Info.plist writer for TravelWorkbench.app. Sourced by
# package-macos.sh; fixture-tested by preflight-test.sh with a mock
# PlistBuddy (PLISTBUDDY_BIN override).
#
# Failure this guards (real M1 run): initializing with `: > "$PLIST"`
# creates a zero-length file, and PlistBuddy refuses it:
#   Cannot parse a NULL or zero-length data / Error Reading File: ...
# So initialize a valid minimal plist document first, then Add keys.

write_travelworkbench_plist() {
    local plist="$1"
    local pb="${PLISTBUDDY_BIN:-/usr/libexec/PlistBuddy}"
    cat > "$plist" <<'PLISTEOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict/>
</plist>
PLISTEOF
    "$pb" -c "Add :CFBundleName string TravelWorkbench" "$plist"
    "$pb" -c "Add :CFBundleDisplayName string TravelWorkbench" "$plist"
    "$pb" -c "Add :CFBundleIdentifier string dev.local.openui-rune.travelworkbench" "$plist"
    "$pb" -c "Add :CFBundleExecutable string travel-workbench" "$plist"
    "$pb" -c "Add :CFBundlePackageType string APPL" "$plist"
    "$pb" -c "Add :CFBundleShortVersionString string 0.1.0" "$plist"
    "$pb" -c "Add :LSMinimumSystemVersion string 13.0" "$plist"
    "$pb" -c "Add :NSHighResolutionCapable bool true" "$plist"
}
