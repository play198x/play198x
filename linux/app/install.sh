#!/usr/bin/env bash
# Installs the built app, its icon, its file types and its licences.
#
#   linux/app/install.sh <prefix>, such as ~/.local
#   linux/app/install.sh <prefix> --package, for a package's own files
set -euo pipefail

mkdir -p "$1"
prefix="$(realpath "$1")"
share="$prefix/share"
app=io.github.play198x.Play198x
cd "$(dirname "${BASH_SOURCE[0]}")"
install -Dm755 target/release/play198x "$prefix/bin/play198x"
install -Dm644 "data/$app.desktop" "$share/applications/$app.desktop"
install -Dm644 "data/$app.svg" "$share/icons/hicolor/scalable/apps/$app.svg"
install -Dm644 "data/$app.xml" "$share/mime/packages/$app.xml"
install -Dm644 "data/$app.metainfo.xml" "$share/metainfo/$app.metainfo.xml"
mkdir -p "$share/play198x"
../../scripts/licences.py "$share/play198x/licences.txt" Cargo.toml "$(uname -m)-unknown-linux-gnu"

# Whatever installs a package does the rest.
if [ "${2:-}" != --package ]; then
  # ~/.local/bin isn't on the desktop's path until the next login.
  sed -i "s|^Exec=play198x|Exec=$prefix/bin/play198x|" "$share/applications/$app.desktop"
  update-mime-database "$share/mime"
  update-desktop-database "$share/applications"
fi
