#!/bin/sh
# Builds target/Nudge.app. macOS only delivers notifications from a bundled app.
set -eu
cd "$(dirname "$0")/.."

cargo build --release -p nudge -p nudge-mcp

app=target/Nudge.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/nudge target/release/nudge-mcp "$app/Contents/MacOS/"

# assets/icon.png is 1024px with the macOS grid margin already in it.
iconset=target/Nudge.iconset
rm -rf "$iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) assets/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Nudge.icns"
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
  <key>CFBundleIconFile</key><string>Nudge</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <!-- Reminders stay on screen until dismissed. Only read the first time macOS sees the app. -->
  <key>NSUserNotificationAlertStyle</key><string>alert</string>
</dict>
</plist>
PLIST

# macOS keys Accessibility and Screen Recording grants to the signature. An
# ad-hoc one is a hash of this exact build, so every rebuild loses the grants.
# A real certificate keeps them. NUDGE_SIGN_IDENTITY overrides; "-" is ad-hoc.
identity=${NUDGE_SIGN_IDENTITY:-$(security find-identity -v -p codesigning |
  sed -nE 's/.*"((Developer ID Application|Apple Development): .*)"/\1/p' | head -1)}
codesign --force --sign "${identity:--}" "$app/Contents/MacOS/nudge-mcp" "$app"
echo "$app"
