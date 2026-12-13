#!/usr/bin/env bash
# Wraps a release build of the desktop app in a macOS .app bundle, then packs it as the zip
# the in-app updater installs from and the DMG people install by hand.
#
#   script/bundle-macos.sh [target-triple] [asset-suffix] [--app-only|--package-only]
#
# With no target it bundles the host build (target/release). The asset suffix names the
# outputs, e.g. `arm64` gives dist/VASSL-macos-arm64.{zip,dmg,zip.sha256}.
# Set SIGN_IDENTITY to sign with hardened runtime; notarising runs between --app-only and
# --package-only in the release workflow so the updater zip receives the stapled app too.
set -euo pipefail

cd "$(dirname "$0")/.."

TARGET=""
SUFFIX=""
PHASE="all"
for arg in "$@"; do
  case "$arg" in
    --app-only) PHASE="app" ;;
    --package-only) PHASE="package" ;;
    *)
      if [[ -z "$TARGET" ]]; then
        TARGET="$arg"
      elif [[ -z "$SUFFIX" ]]; then
        SUFFIX="$arg"
      else
        echo "Unexpected argument: $arg" >&2
        exit 1
      fi
      ;;
  esac
done
SUFFIX="${SUFFIX:-$(uname -m)}"

APP_NAME="VASSL Tools"
BIN_NAME="vassl-tools"
BUNDLE_ID="dev.oluwasetemi.vassl-tools"

VERSION="$(cargo metadata --no-deps --format-version 1 \
  | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="vassl-tools-desktop"))')"
# Apple requires numeric dot-separated integers in CFBundleShortVersionString and CFBundleVersion;
# keep the full SemVer string in VASSLFullVersion for updater checks.
BUILD_VERSION="${VERSION%%-*}"

DIST="dist"
APP="$DIST/$APP_NAME.app"

if [[ "$PHASE" == "all" || "$PHASE" == "app" ]]; then
  if [[ -n "$TARGET" ]]; then
    BIN="target/$TARGET/release/$BIN_NAME"
  else
    BIN="target/release/$BIN_NAME"
  fi
  [[ -x "$BIN" ]] || { echo "No release binary at $BIN; build it first" >&2; exit 1; }

  rm -rf "$APP"
  mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
  cp "$BIN" "$APP/Contents/MacOS/$BIN_NAME"
  # macOS 26 and later take the layered icon from Assets.car; earlier versions use the .icns.
  cp crates/desktop/assets/icons/vassl-tools.icns "$APP/Contents/Resources/vassl-tools.icns"
  cp crates/desktop/assets/icons/Assets.car "$APP/Contents/Resources/Assets.car"

  cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleExecutable</key><string>$BIN_NAME</string>
  <key>CFBundleIconFile</key><string>vassl-tools</string>
  <key>CFBundleIconName</key><string>AppIcon</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$BUILD_VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD_VERSION</string>
  <key>VASSLFullVersion</key><string>$VERSION</string>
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
fi

if [[ "$PHASE" == "all" || "$PHASE" == "package" ]]; then
  [[ -d "$APP" ]] || { echo "No app bundle at $APP; run with --app-only first" >&2; exit 1; }

  ZIP="$DIST/VASSL-macos-$SUFFIX.zip"
  DMG="$DIST/VASSL-macos-$SUFFIX.dmg"
  rm -f "$ZIP" "$DMG"
  # ditto keeps symlinks and extended attributes, which a signed bundle needs.
  ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
  (cd "$DIST" && shasum -a 256 "$(basename "$ZIP")" > "$(basename "$ZIP").sha256")

  # dmgbuild writes the window layout itself, so no Finder session is needed on CI.
  VENV="target/dmg-venv"
  REQUIREMENTS="script/dmg-requirements.txt"
  if ! cmp -s "$REQUIREMENTS" "$VENV/requirements.txt"; then
    rm -rf "$VENV"
    python3 -m venv "$VENV"
    "$VENV/bin/pip" install --quiet --disable-pip-version-check --require-hashes -r "$REQUIREMENTS"
    cp "$REQUIREMENTS" "$VENV/requirements.txt"
  fi
  built=""
  for attempt in 1 2 3; do
    if "$VENV/bin/dmgbuild" -s script/dmg-settings.py \
      -D app="$APP" \
      -D background=crates/desktop/assets/dmg/background.png \
      -D icon="$APP/Contents/Resources/$BIN_NAME.icns" \
      "$APP_NAME" "$DMG"; then
      built=yes
      break
    fi
    echo "dmgbuild attempt $attempt failed; retrying" >&2
    sleep 5
  done
  [[ -n "$built" ]] || { echo "Could not build $DMG" >&2; exit 1; }

  echo "Bundled $APP_NAME $VERSION:"
  ls -lh "$ZIP" "$ZIP.sha256" "$DMG"
fi
