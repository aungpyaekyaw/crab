#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
cargo build --release

app_bundle="target/release/Tiny Editor.app"
mkdir -p "$app_bundle/Contents/MacOS"
cp target/release/tiny-editor "$app_bundle/Contents/MacOS/tiny-editor"
chmod +x "$app_bundle/Contents/MacOS/tiny-editor"

cat > "$app_bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
<key>CFBundleExecutable</key><string>tiny-editor</string>
<key>CFBundleIdentifier</key><string>dev.tiny-editor.app</string>
<key>CFBundleName</key><string>Tiny Editor</string>
<key>CFBundleDisplayName</key><string>Tiny Editor</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

plutil -lint "$app_bundle/Contents/Info.plist"
codesign --force --sign - "$app_bundle"
codesign --verify --verbose "$app_bundle"

printf 'Built %s\n' "$app_bundle"
