#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
cargo build --release -p crab
bash build/mac/icon.sh
package_id="$(cargo pkgid -p crab)"
app_version="${package_id##*@}"

app_bundle="target/release/Crab.app"
mkdir -p "$app_bundle/Contents/MacOS" "$app_bundle/Contents/Resources"
# Rename existing bundles too, including on case-insensitive macOS volumes.
if [[ -f "$app_bundle/Contents/MacOS/crab" ]]; then
    mv "$app_bundle/Contents/MacOS/crab" "$app_bundle/Contents/MacOS/Crab-renaming"
    mv "$app_bundle/Contents/MacOS/Crab-renaming" "$app_bundle/Contents/MacOS/Crab"
fi
cp target/release/crab "$app_bundle/Contents/MacOS/Crab"
chmod +x "$app_bundle/Contents/MacOS/Crab"
cp target/app-icon/Crab.icns "$app_bundle/Contents/Resources/Crab.icns"

cat > "$app_bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
<key>CFBundleExecutable</key><string>Crab</string>
<key>CFBundleIdentifier</key><string>dev.crab.editor</string>
<key>CFBundleName</key><string>Crab</string>
<key>CFBundleDisplayName</key><string>Crab</string>
<key>CFBundleIconFile</key><string>Crab.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>${app_version}</string>
<key>CFBundleVersion</key><string>${app_version}</string>
<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

plutil -lint "$app_bundle/Contents/Info.plist"
codesign --force --sign - "$app_bundle"
codesign --verify --verbose "$app_bundle"

printf 'Built %s\n' "$app_bundle"
