#!/usr/bin/env bash
# Build the app for this Mac. `build.sh test` runs the tests instead.
set -euo pipefail
cd "$(dirname "$0")"

manifest=bridge/Cargo.toml
MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --locked --release \
  --manifest-path "$manifest" --target-dir "$PWD/.build/rust"
# Xcode would otherwise prefer the dynamic library, which the app cannot find.
test ! -e .build/rust/release/libplay198x_mac.dylib
xcodegen generate --quiet
common=(-project Play198x.xcodeproj -scheme Play198x -derivedDataPath .build/xcode
  -destination "platform=macOS,arch=$(uname -m)" -quiet)
if [[ "${1:-build}" == test ]]; then
  exec xcodebuild "${common[@]}" test
fi
xcodebuild "${common[@]}" -configuration Release build
app="$PWD/.build/xcode/Build/Products/Release/Play198x.app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
