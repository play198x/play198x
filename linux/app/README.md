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

`src/help.txt` is the help. `data/` holds what the desktop needs to know.

## Check the sound

The sound goes to PulseAudio, or to PipeWire, which speaks the same protocol.
The display follows what the speaker is playing, not what has been sent to it.

- `cargo run --release --example sync` clicks and flashes, so you can see
  whether they match. Try this on a real computer, with Bluetooth headphones too.
- `try.sh` runs the app with a pretend speaker and screen, and measures the
  delay. CI runs it on every change.
