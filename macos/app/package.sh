#!/usr/bin/env bash
# Build the app and package it as a disk image, the same way on your own Mac
# and in .github/workflows/mac-release.yml.
#
# Usage: package.sh <output directory>
#   Writes Play198x.dmg and Play198x.dmg.sha256 there.
#
#   VERSION            Version the app reports (default: project.yml's)
#   CODESIGN_IDENTITY  Full name of the Developer ID Application certificate.
#                      Default: an ad-hoc signature, which runs on this Mac but
#                      which macOS refuses in a download.
#   NOTARYTOOL_KEY_FILE, NOTARYTOOL_KEY_ID, NOTARYTOOL_ISSUER
#                      App Store Connect API key. With all three, Apple
#                      notarises the app and the image, and both carry the
#                      ticket, so the first launch needs no network.
set -euo pipefail

out=${1:?usage: package.sh <output directory>}
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$(dirname "$0")"
identity=${CODESIGN_IDENTITY:--}
image="$out/Play198x.dmg"

notarise=false
if [[ -n ${NOTARYTOOL_KEY_FILE:-} && -n ${NOTARYTOOL_KEY_ID:-} && -n ${NOTARYTOOL_ISSUER:-} && $identity != - ]]; then
  notarise=true
elif [[ -n ${NOTARYTOOL_KEY_FILE:-}${NOTARYTOOL_KEY_ID:-}${NOTARYTOOL_ISSUER:-} ]]; then
  echo "notarising needs CODESIGN_IDENTITY and all three NOTARYTOOL settings" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Apple's log explains a refusal.
notarise() {
  local result id status
  result=$(xcrun notarytool submit "$1" --key "$NOTARYTOOL_KEY_FILE" \
    --key-id "$NOTARYTOOL_KEY_ID" --issuer "$NOTARYTOOL_ISSUER" \
    --wait --timeout 1h --output-format json) || true
  id=$(jq -r '.id // empty' <<<"$result" 2>/dev/null || true)
  status=$(jq -r '.status // empty' <<<"$result" 2>/dev/null || true)
  if [[ $status != Accepted ]]; then
    echo "notarisation of $(basename "$1") ${status:-failed}: $result" >&2
    [[ -z $id ]] || xcrun notarytool log "$id" --key "$NOTARYTOOL_KEY_FILE" \
      --key-id "$NOTARYTOOL_KEY_ID" --issuer "$NOTARYTOOL_ISSUER" >&2 || true
    exit 1
  fi
  echo "Notarised $(basename "$1"): submission $id"
}

app=$(./build.sh | tail -1)

# What Apple would refuse, and what the app promises: it can only read the
# files it is given.
codesign -dvv "$app" 2>"$work/signature"
grep -Eq 'flags=0x[0-9a-f]+\([^)]*runtime' "$work/signature" || { echo "the app has no hardened runtime" >&2; exit 1; }
codesign -d --entitlements - --xml "$app" >"$work/entitlements.plist" 2>/dev/null
allowed=$(plutil -convert json -o - "$work/entitlements.plist" | jq -c 'to_entries | map(select(.value)) | map(.key) | sort')
[[ $allowed == '["com.apple.security.app-sandbox","com.apple.security.files.user-selected.read-only","com.apple.security.network.client"]' ]] ||
  { echo "unexpected permissions: $allowed" >&2; exit 1; }
[[ $(lipo -archs "$app/Contents/MacOS/Play198x") == arm64 ]] || { echo "the app is not for Apple silicon alone" >&2; exit 1; }
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
[[ -z ${VERSION:-} || $version == "$VERSION" ]] || { echo "the app says $version, not $VERSION" >&2; exit 1; }

if $notarise; then
  ditto -c -k --keepParent "$app" "$work/app.zip"
  notarise "$work/app.zip"
  xcrun stapler staple -q "$app"
fi

mkdir "$work/image"
ditto "$app" "$work/image/Play198x.app"
ln -s /Applications "$work/image/Applications"
cp ../../LICENSE "$work/image/Licence.txt"
rm -f "$image"
hdiutil create -quiet -volname Play198x -srcfolder "$work/image" -fs HFS+ -format ULFO "$image"
[[ $identity == - ]] || codesign --sign "$identity" --timestamp "$image"
if $notarise; then
  notarise "$image"
  xcrun stapler staple -q "$image"
  xcrun stapler validate -q "$app"
  xcrun stapler validate -q "$image"
  spctl --assess --type execute --verbose=2 "$app"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$image"
fi
(cd "$out" && shasum -a 256 Play198x.dmg >Play198x.dmg.sha256)
echo "Play198x $version: $image"
