#!/usr/bin/env bash
# Rebuilds the committed app icons after a change to crates/desktop/assets/icon-source.
# Needs Xcode 26 or later for the layered macOS icon, which CI's runners may not have; that is
# why the outputs are committed rather than built with the app.
set -euo pipefail

cd "$(dirname "$0")/.."
ASSETS="crates/desktop/assets"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

swift script/make-icons.swift "$WORK"
iconutil -c icns -o "$ASSETS/icons/vassl-tools.icns" "$WORK/vassl-tools.iconset"

# Assets.car holds the layered icon. actool also writes a fallback .icns, which is discarded in
# favour of the one above with every size.
mkdir "$WORK/car"
xcrun actool "$ASSETS/AppIcon.icon" --compile "$WORK/car" --app-icon AppIcon \
  --platform macosx --minimum-deployment-target 12.0 \
  --output-partial-info-plist "$WORK/partial.plist" --errors --warnings >/dev/null
cp "$WORK/car/Assets.car" "$ASSETS/icons/Assets.car"
echo "wrote $ASSETS/icons/vassl-tools.icns and Assets.car"
