#!/usr/bin/env bash
# Installs the built app, its icon and its file types.
#
#   linux/app/install.sh <prefix>, such as ~/.local or /app
set -euo pipefail

share="$1/share"
app=io.github.play198x.Play198x
from="$(dirname "${BASH_SOURCE[0]}")"
install -Dm755 "$from/target/release/play198x" "$1/bin/play198x"
install -Dm644 "$from/data/$app.desktop" "$share/applications/$app.desktop"
install -Dm644 "$from/data/$app.svg" "$share/icons/hicolor/scalable/apps/$app.svg"
install -Dm644 "$from/data/$app.xml" "$share/mime/packages/$app.xml"

# A package's own tools do this instead.
if [ "$1" != /app ]; then
  # ~/.local/bin isn't on the desktop's path until the next login.
  sed -i "s|^Exec=play198x|Exec=$(realpath "$1")/bin/play198x|" "$share/applications/$app.desktop"
  update-mime-database "$share/mime"
  update-desktop-database "$share/applications"
fi
