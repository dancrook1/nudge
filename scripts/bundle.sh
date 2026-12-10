#!/bin/sh
# Builds target/Nudge.app. macOS only delivers notifications from a bundled app.
set -eu
cd "$(dirname "$0")/.."

cargo build --release -p nudge -p nudge-mcp

app=target/Nudge.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/nudge target/release/nudge-mcp "$app/Contents/MacOS/"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>app.nudge.Nudge</string>
  <key>CFBundleName</key><string>Nudge</string>
  <key>CFBundleDisplayName</key><string>Nudge</string>
  <key>CFBundleExecutable</key><string>nudge</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature: enough for local notifications, not for distribution.
codesign --force --sign - "$app/Contents/MacOS/nudge-mcp" "$app"
echo "$app"
