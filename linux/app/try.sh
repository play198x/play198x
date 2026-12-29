#!/usr/bin/env bash
# Runs the app where there is no speaker or screen: PipeWire with a pretend
# output, and a virtual display. Leaves pictures and logs in the given folder.
#
#   dbus-run-session -- linux/app/try.sh <folder>
set -euo pipefail

out="$1"
mkdir -p "$out"
cd "$(dirname "${BASH_SOURCE[0]}")"
XDG_RUNTIME_DIR="$(mktemp -d)"
export XDG_RUNTIME_DIR
chmod 700 "$XDG_RUNTIME_DIR"
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

pipewire >"$out/pipewire.log" 2>&1 &
# The others give up if this isn't there yet.
for _ in {1..60}; do
  [ -S "$XDG_RUNTIME_DIR/pipewire-0" ] && break
  sleep 0.5
done
wireplumber >"$out/wireplumber.log" 2>&1 &
pipewire-pulse >"$out/pipewire-pulse.log" 2>&1 &
for _ in {1..30}; do
  pactl info >/dev/null 2>&1 && break
  sleep 0.5
done
pactl load-module module-null-sink sink_name=pretend
# WirePlumber keeps the default. While it is starting, the server can accept the
# request and nothing comes of it, so ask until it has.
for _ in {1..60}; do
  pactl set-default-sink pretend 2>/dev/null || true
  [ "$(pactl get-default-sink 2>/dev/null)" = pretend ] && break
  sleep 0.5
done
[ "$(pactl get-default-sink)" = pretend ]
pactl info | tee "$out/server.txt"

target/release/examples/delay pretend.monitor 25 | tee "$out/delay.txt"

export DISPLAY=:97 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1
Xvfb "$DISPLAY" -screen 0 1280x800x24 >"$out/xvfb.log" 2>&1 &
sleep 2
target/release/examples/click "$out/click.mod"
target/release/play198x "$out/click.mod" >"$out/app.log" 2>&1 &
app=$!
window="$(timeout 20 xdotool search --sync --onlyvisible --name 'click.mod' | head -1)"
sleep 2
import -window root "$out/opened.png"
xdotool windowfocus "$window" || true
xdotool key space
sleep 4
for shot in 1 2 3; do
  import -window root "$out/playing-$shot.png"
  sleep 0.5
done
xdotool key space
sleep 1
import -window root "$out/paused.png"
xdotool key space
sleep 1
pactl list sink-inputs >"$out/streams.txt"
kill -0 "$app"
cat "$out/app.log"
grep -q 'Corked: no' "$out/streams.txt"
kill "$app"
wait "$app" || true

# A Spectrum screen where every cell flashes, which it does by itself.
{ head -c 6144 /dev/zero; head -c 768 /dev/zero | tr '\0' '\226'; } >"$out/flash.scr"
target/release/play198x "$out/flash.scr" >"$out/flash.log" 2>&1 &
app=$!
timeout 20 xdotool search --sync --onlyvisible --name 'flash.scr' >/dev/null
sleep 2
import -window root "$out/flash-1.png"
for _ in {1..20}; do
  import -window root "$out/flash-2.png"
  cmp -s <(convert "$out/flash-1.png" rgb:-) <(convert "$out/flash-2.png" rgb:-) || break
  sleep 0.1
done
kill -0 "$app"
if cmp -s <(convert "$out/flash-1.png" rgb:-) <(convert "$out/flash-2.png" rgb:-); then
  echo "The Spectrum screen did not flash."
  exit 1
fi
kill "$app"
wait "$app" || true

# Both of those files, in an archive. This home has no PulseAudio cookie, as in
# a Flatpak.
mkdir "$out/home"
(cd "$out" && python3 -m zipfile -c both.zip click.mod flash.scr)
HOME="$out/home" target/release/play198x "$out/both.zip" >"$out/archive.log" 2>&1 &
app=$!
window="$(timeout 20 xdotool search --sync --onlyvisible --name 'both.zip' | head -1)"
sleep 3
xdotool windowfocus "$window" || true
xdotool key space
sleep 2
import -window root "$out/archive.png"
pactl list sink-inputs >"$out/archive-streams.txt"
kill -0 "$app"
grep -q 'Corked: no' "$out/archive-streams.txt"

# The desktop's media controls can see it and pause it.
media() {
  gdbus call --session --dest org.mpris.MediaPlayer2.io.github.play198x.Play198x \
    --object-path /org/mpris/MediaPlayer2 --method "$@"
}
status() {
  media org.freedesktop.DBus.Properties.Get org.mpris.MediaPlayer2.Player PlaybackStatus
}
status | grep Playing
media org.mpris.MediaPlayer2.Player.Pause
sleep 1
status | grep Paused

# Linux knows the files it opens, but a Windows screen saver is still one.
./install.sh "$out/installed"
desktop-file-validate "$out"/installed/share/applications/*.desktop
printf 'MZ%0100d' 0 >"$out/windows.scr"
type_of() {
  XDG_DATA_HOME="$out/installed/share" gio info -a standard::content-type "$1"
}
type_of "$out/flash.scr" | grep spectrum-scr
type_of "$out/windows.scr" | grep -v spectrum-scr | grep 'content-type: application/'
