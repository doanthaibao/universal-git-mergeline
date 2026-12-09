#!/usr/bin/env bash
# Builds "Universal Git Mergeline.app" and a .dmg holding it, in target/bundle/.
#
# The app is ad-hoc signed: it runs on this Mac, and on another Mac after the
# user allows it once (right-click, Open). It is not notarised.
#
#   scripts/bundle.sh              build for this Mac's processor
#   scripts/bundle.sh --universal  build for Apple silicon and Intel
set -euo pipefail

cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
out="target/bundle"
name="Universal Git Mergeline"
app="$out/$name.app"

if [[ "${1:-}" == "--universal" ]]; then
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$target" > /dev/null
    cargo build --release -p mergeline-app --target "$target"
  done
  binary="target/universal-mergeline"
  lipo -create -output "$binary" \
    target/aarch64-apple-darwin/release/mergeline target/x86_64-apple-darwin/release/mergeline
  suffix="universal"
else
  cargo build --release -p mergeline-app
  binary="target/release/mergeline"
  suffix="$(uname -m)"
fi

rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/mergeline"

# The icon in every size macOS asks for.
iconset="$out/Mergeline.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" crates/mergeline-app/assets/icon.png \
    --out "$iconset/icon_${size}x${size}.png" > /dev/null
  sips -z "$((size * 2))" "$((size * 2))" crates/mergeline-app/assets/icon.png \
    --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Mergeline.icns"
rm -rf "$iconset"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>com.doanthaibao.universal-git-mergeline</string>
  <key>CFBundleExecutable</key><string>mergeline</string>
  <key>CFBundleIconFile</key><string>Mergeline</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

dmg="$out/Universal-Git-Mergeline-$version-$suffix.dmg"
staging="$out/dmg"
mkdir -p "$staging"
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
# hdiutil now and then fails with "Resource busy" right after the copy.
for attempt in 1 2 3; do
  hdiutil create -quiet -volname "$name $version" -srcfolder "$staging" -ov -format UDZO "$dmg" && break
  [[ "$attempt" == 3 ]] && { echo "hdiutil could not create the disk image" >&2; exit 1; }
  sleep 2
done
rm -rf "$staging"

echo "app: $app"
echo "dmg: $dmg"
