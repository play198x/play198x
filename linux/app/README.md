# Play198x for Linux

A native app in GTK 4 and libadwaita. It isn't released yet. It opens every
tune, picture, animation and archive that `play198x-core` does.

`src/lib.rs` holds what works without a window: the sound, and a player for one
song. The rest of `src/` is the window. Opening files and driving the players is
shared with the other apps, in [`crates/play198x-app`](../../crates/play198x-app).

## Build it

On Ubuntu 24.04 or later:

```sh
sudo apt install libgtk-4-dev libadwaita-1-dev
cargo run --release --manifest-path linux/app/Cargo.toml -- a-tune.mod
```

To add it to your desktop, with its icon and file types, build it with
`--release`, then run `linux/app/install.sh ~/.local`.

`package.sh <folder>` makes a Flatpak of it, which needs `org.gnome.Platform` 51
from Flathub, where GNOME publishes its libraries. Flatpak's rules for file types
can't tell a Spectrum `.scr` from a Windows screen saver, or a SNES `.spc` from a
certificate, so those two open from the app and not from the file manager.

The **Linux release** workflow does the same for both kinds of processor. Run it
from `main`. With no version it publishes nothing, and leaves the packages in the
run's artifacts. With the version in `Cargo.toml`, it publishes a release tagged
`linux-v0.1.0`. Then set the version in `public/linux.json` in the
[website's repository](https://github.com/play198x/play198x.github.io), which the
app's update check reads.

`src/help.txt` is the help. `data/` holds what the desktop needs to know.

## Check the sound

The sound goes to PulseAudio, or to PipeWire, which speaks the same protocol.
The display follows what the speaker is playing, not what has been sent to it.

- `cargo run --release --example sync` clicks and flashes, so you can see
  whether they match. Try this on a real computer, with Bluetooth headphones too.
- `try.sh` runs the app with a pretend speaker and screen, and measures the
  delay. CI runs it on every change.
