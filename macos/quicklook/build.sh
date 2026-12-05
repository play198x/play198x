#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# Test on this Mac, then build both architectures for one downloadable app.
rust_dir="$PWD/.build/rust"
manifest=bridge/Cargo.toml
cargo test --locked --manifest-path "$manifest" --target-dir "$rust_dir"
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --locked --release --target "$target" \
    --manifest-path "$manifest" --target-dir "$rust_dir"
done
lib=libplay198x_adf_preview.a
mkdir -p "$rust_dir/release"
lipo -create "$rust_dir/aarch64-apple-darwin/release/$lib" \
  "$rust_dir/x86_64-apple-darwin/release/$lib" -output "$rust_dir/release/$lib"
xcodegen generate
xcodebuild -project Play198xDiskPreview.xcodeproj -target Play198xDiskPreview \
  -configuration Release ARCHS="arm64 x86_64" ONLY_ACTIVE_ARCH=NO SYMROOT="$PWD/.build/products" build
app="$PWD/.build/products/Release/Play198x Disk Preview.app"
test -d "$app/Contents/PlugIns/ADFPreview.appex"
test -d "$app/Contents/PlugIns/SCRThumbnail.appex"
for executable in "$app/Contents/MacOS/Play198x Disk Preview" \
  "$app/Contents/PlugIns/ADFPreview.appex/Contents/MacOS/ADFPreview" \
  "$app/Contents/PlugIns/SCRThumbnail.appex/Contents/MacOS/SCRThumbnail"; do
  lipo -verify_arch arm64 x86_64 "$executable"
done
codesign --verify --deep --strict "$app"
printf '%s\n' "$app"
