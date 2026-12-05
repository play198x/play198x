#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# Build the bridge for the architecture that Xcode will actually link.
cargo test --locked --manifest-path bridge/Cargo.toml --target-dir "$PWD/.build/rust"
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --locked --release \
  --manifest-path bridge/Cargo.toml --target-dir "$PWD/.build/rust"
xcodegen generate
xcodebuild -project Play198xDiskPreview.xcodeproj -target Play198xDiskPreview \
  -configuration Release -arch "$(uname -m)" SYMROOT="$PWD/.build/products" build
app="$PWD/.build/products/Release/Play198x Disk Preview.app"
test -d "$app/Contents/PlugIns/ADFPreview.appex"
codesign --verify --deep --strict "$app"
printf '%s\n' "$app"
