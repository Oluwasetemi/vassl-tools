#!/usr/bin/env bash
# Wraps a release build of the desktop app in a macOS .app bundle, then packs it as the zip
# the in-app updater installs from and the DMG people install by hand.
#
#   script/bundle-macos.sh [target-triple] [asset-suffix]
#
# With no target it bundles the host build (target/release). The asset suffix names the
# outputs, e.g. `arm64` gives dist/VASSL-macos-arm64.{zip,dmg,zip.sha256}.
# Set SIGN_IDENTITY to sign with hardened runtime; notarising is left to the release workflow.
set -euo pipefail

cd "$(dirname "$0")/.."

TARGET="${1:-}"
SUFFIX="${2:-$(uname -m)}"
APP_NAME="VASSL Tools"
BIN_NAME="vassl-tools"
BUNDLE_ID="dev.oluwasetemi.vassl-tools"

if [[ -n "$TARGET" ]]; then
  BIN="target/$TARGET/release/$BIN_NAME"
else
  BIN="target/release/$BIN_NAME"
fi
[[ -x "$BIN" ]] || { echo "No release binary at $BIN; build it first" >&2; exit 1; }

VERSION="$(cargo metadata --no-deps --format-version 1 \
  | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="vassl-tools-desktop"))')"
# CFBundleVersion must be numbers and dots; keep the pre-release tag in the short version only.
BUILD_VERSION="${VERSION%%-*}"

DIST="dist"
APP="$DIST/$APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$BIN_NAME"
cp crates/desktop/assets/icons/vassl-tools.icns "$APP/Contents/Resources/vassl-tools.icns"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleExecutable</key><string>$BIN_NAME</string>
  <key>CFBundleIconFile</key><string>vassl-tools</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD_VERSION</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.business</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Copyright © 2026 Video Access Security Solutions Ltd.</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

if [[ -n "${SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --options runtime \
    --entitlements crates/desktop/entitlements.plist \
    --sign "$SIGN_IDENTITY" "$APP"
fi

ZIP="$DIST/VASSL-macos-$SUFFIX.zip"
DMG="$DIST/VASSL-macos-$SUFFIX.dmg"
rm -f "$ZIP" "$DMG"
# ditto keeps symlinks and extended attributes, which a signed bundle needs.
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
(cd "$DIST" && shasum -a 256 "$(basename "$ZIP")" > "$(basename "$ZIP").sha256")

STAGING="$(mktemp -d)"
cp -R "$APP" "$STAGING/"
ln -s /Applications "$STAGING/Applications"
for attempt in 1 2 3; do
  hdiutil create -volname "$APP_NAME" -srcfolder "$STAGING" -ov -format UDZO "$DMG" >/dev/null && break
  echo "hdiutil attempt $attempt failed; retrying" >&2
  sleep 5
done
rm -rf "$STAGING"

echo "Bundled $APP_NAME $VERSION:"
ls -lh "$ZIP" "$ZIP.sha256" "$DMG"
