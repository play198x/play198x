#!/usr/bin/env bash
# Build the app for this Mac. `build.sh test` runs the tests instead.
# package.sh sets VERSION and CODESIGN_IDENTITY for a release.
set -euo pipefail
cd "$(dirname "$0")"

manifest=bridge/Cargo.toml
MACOSX_DEPLOYMENT_TARGET=15.0 cargo build --locked --release \
  --manifest-path "$manifest" --target-dir "$PWD/.build/rust"
# Xcode would otherwise prefer the dynamic library, which the app cannot find.
test ! -e .build/rust/release/libplay198x_mac.dylib
# Help Viewer reads the second of these search indexes.
help=.build/Play198x.help
rm -rf "$help"
cp -R Help "$help"
pages="$help/Contents/Resources/en.lproj"
../../scripts/licences.py "$pages/licences.html" bridge/Cargo.toml aarch64-apple-darwin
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
# Xcode's debugging permission has no place in a release build.
release=(CODE_SIGN_INJECT_BASE_ENTITLEMENTS=NO)
[[ -z ${VERSION:-} ]] || release+=(MARKETING_VERSION="$VERSION" CURRENT_PROJECT_VERSION="$VERSION")
if [[ -n ${CODESIGN_IDENTITY:-} ]]; then
  team=${CODESIGN_IDENTITY##*(} # The bracketed end of the certificate's name.
  release+=(CODE_SIGN_IDENTITY="$CODESIGN_IDENTITY" DEVELOPMENT_TEAM="${team%)}" OTHER_CODE_SIGN_FLAGS=--timestamp)
fi
xcodebuild "${common[@]}" -configuration Release "${release[@]}" build
app="$PWD/.build/xcode/Build/Products/Release/Play198x.app"
codesign --verify --strict "$app"
printf '%s\n' "$app"
