#!/usr/bin/env bash
# Build the app for this Mac. `build.sh test` runs the tests instead.
set -euo pipefail
cd "$(dirname "$0")"

manifest=bridge/Cargo.toml
MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --locked --release \
  --manifest-path "$manifest" --target-dir "$PWD/.build/rust"
# Xcode would otherwise prefer the dynamic library, which the app cannot find.
test ! -e .build/rust/release/libplay198x_mac.dylib
# Help needs both kinds of search index: macOS 14 and later read the second.
help=.build/Play198x.help
rm -rf "$help"
cp -R Help "$help"
pages="$help/Contents/Resources/en.lproj"
hiutil -I lsm -Caf "$pages/search.helpindex" "$pages"
hiutil -I corespotlight -Caf "$pages/search.cshelpindex" "$pages"
xcodegen generate --quiet
common=(-project Play198x.xcodeproj -scheme Play198x -derivedDataPath .build/xcode
  -destination "platform=macOS,arch=$(uname -m)" -quiet)
if [[ "${1:-build}" == test ]]; then
  results=.build/tests.xcresult
  rm -rf "$results"
  xcodebuild "${common[@]}" -resultBundlePath "$results" test && exit
  # -quiet names the failing tests but not why they failed.
  xcrun xcresulttool get test-results summary --path "$results" | grep '"failureText"'
  exit 1
fi
xcodebuild "${common[@]}" -configuration Release build
app="$PWD/.build/xcode/Build/Products/Release/Play198x.app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
