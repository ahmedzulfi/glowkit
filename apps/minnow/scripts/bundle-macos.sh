#!/usr/bin/env bash
# Build Minnow.app into target/small/. Run on a Mac: ./apps/minnow/scripts/bundle-macos.sh
set -euo pipefail
cd "$(dirname "$0")/../../.."
cargo build --locked --profile small -p minnow
app=target/small/Minnow.app
version="$(cargo metadata --no-deps --format-version 1 --locked | jq -r '.packages[] | select(.name == "minnow") | .version')"
rm -rf "$app" target/small/minnow.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" target/small/minnow.iconset
for s in 16 32 128 256 512; do
  sips -z $s $s apps/minnow/assets/icon.png --out "target/small/minnow.iconset/icon_${s}x${s}.png" > /dev/null
  sips -z $((s * 2)) $((s * 2)) apps/minnow/assets/icon.png --out "target/small/minnow.iconset/icon_${s}x${s}@2x.png" > /dev/null
done
iconutil -c icns target/small/minnow.iconset -o "$app/Contents/Resources/minnow.icns"
cp target/small/minnow "$app/Contents/MacOS/minnow"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Minnow</string>
  <key>CFBundleDisplayName</key><string>Minnow</string>
  <key>CFBundleIdentifier</key><string>dev.glowkit.minnow</string>
  <key>CFBundleExecutable</key><string>minnow</string>
  <key>CFBundleIconFile</key><string>minnow</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
echo "$app"
