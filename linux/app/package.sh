#!/usr/bin/env bash
# Packages the built app as a Flatpak, which people can install by opening it.
# The program comes from `cargo build --release`, and GTK from GNOME's runtime.
#
#   linux/app/package.sh <output directory>
#     Writes Play198x-<arch>.flatpak and its .sha256 there.
#
# It needs flatpak, and org.gnome.Platform 51 from a remote called flathub.
set -euo pipefail

out="$(mkdir -p "$1" && cd "$1" && pwd)"
cd "$(dirname "${BASH_SOURCE[0]}")"
app=io.github.play198x.Play198x
runtime=51
arch="$(flatpak --default-arch)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Nothing is compiled in here, so the runtime stands in for the SDK.
flatpak build-init --arch="$arch" "$work/app" "$app" org.gnome.Platform org.gnome.Platform "$runtime"
./install.sh "$work/app/files" --package

# It can show windows, play sound and reach the internet, which only the update
# check does. It sees no files but the ones it is given.
flatpak build-finish "$work/app" --command=play198x \
  --socket=wayland --socket=fallback-x11 --share=ipc --device=dri \
  --socket=pulseaudio --share=network
allowed="$(sed -n '/^\[Context\]/,/^$/p' "$work/app/metadata" | tr -d '\n')"
[ "$allowed" = '[Context]shared=network;ipc;sockets=x11;wayland;pulseaudio;fallback-x11;devices=dri;' ] ||
  { echo "unexpected permissions: $allowed" >&2; exit 1; }

flatpak build-export --arch="$arch" "$work/repo" "$work/app"
package="Play198x-$arch.flatpak"
flatpak build-bundle --arch="$arch" \
  --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  "$work/repo" "$out/$package" "$app"
(cd "$out" && sha256sum "$package" >"$package.sha256" && ls -l "$package")
