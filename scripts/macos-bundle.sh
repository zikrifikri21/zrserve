#!/bin/sh
# Build zrserve.app from release binaries (run on macOS).
# Usage: scripts/macos-bundle.sh <version> <folder with zrserve and zrserve-gui> <output folder>
set -eu

version=$1
binaries=$2
out=$3
app="$out/zrserve.app"

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binaries/zrserve-gui" "$binaries/zrserve" "$app/Contents/MacOS/"

# the icon, in every size macOS asks for
iconset=$(mktemp -d)/zrserve.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" assets/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size * 2))" "$((size * 2))" assets/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/zrserve.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>zrserve</string>
  <key>CFBundleDisplayName</key><string>zrserve</string>
  <key>CFBundleIdentifier</key><string>io.github.zikrifikri21.zrserve</string>
  <key>CFBundleExecutable</key><string>zrserve-gui</string>
  <key>CFBundleIconFile</key><string>zrserve</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# an ad-hoc signature is enough for the app to start; it is not a Developer ID signature
codesign --force --deep --sign - "$app"
echo "built $app"
