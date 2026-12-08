# Spectrum SCR thumbnails on Linux

An experimental `.thumbnailer` for GNOME-style file managers. It reuses
Play198x’s still renderer to make a PNG thumbnail from a raw 6,912-byte
SCREEN$ file. No emulator, animation, default file-opening association,
or claims for other desktop implementations.

## Build and try

From the repository root, build with its pinned Rust toolchain:

```sh
cargo build --release --locked --manifest-path linux/thumbnailer/Cargo.toml
linux/thumbnailer/target/release/play198x-scr-thumbnailer 128 sample.scr sample.png
```

Arguments are maximum size, local input path, then a fresh output path.
The helper never writes to the input and refuses an existing output.
It does not render larger than the native screen or stretch to fill a square.
A raw SCR has no magic bytes; detection is only by length and exclusion
of recognizable foreign formats (including Windows `MZ` executables).

Automatic thumbnails are registered only for `.zxscr`. The tested shared
MIME database already labels `.scr` as a Windows executable, and a raw
Spectrum screen has no signature to distinguish it by content alone.
A `.zxscr` is the same raw bytes under a different suffix; the command
above still accepts ordinary `.scr` inputs without renaming them.

The opt-in registration assumes the binary is in `/usr/local/bin` so it
is under the `/usr` bind mount used by GNOME's thumbnail sandbox. A custom
path outside that tree is not guaranteed to work. To try the registration
on your own system:

1. Place the executable in `/usr/local/bin/play198x-scr-thumbnailer`.
2. Copy `play198x-scr.thumbnailer` into
   `${XDG_DATA_HOME:-$HOME/.local/share}/thumbnailers/` and the XML into
   `${XDG_DATA_HOME:-$HOME/.local/share}/mime/packages/`.
3. Run `update-mime-database "${XDG_DATA_HOME:-$HOME/.local/share}/mime"`.
4. With thumbnails enabled, open a folder with a copy of a known screen
   named `sample.zxscr`. If another MIME rule wins, check what `gio info -a
   standard::content-type sample.zxscr` reports rather than changing the
   default application or clearing the whole thumbnail cache.

Remove only these two user registration files and refresh the MIME database
to undo registration. Remove the installed binary only if it came from
this experiment. Do not weaken GNOME's sandbox to make the helper work.

On Debian 13 with Nautilus 48.3, opening the fixture folder under Xvfb
invoked the helper through Bubblewrap with the input mounted read-only.
Nautilus cached a 256×192 thumbnail with the four expected colours for a
valid `.zxscr` and recorded a failed thumbnail for a 6,911-byte input.
The fixtures retained their original hashes, and the plain `.scr` kept its
Windows executable MIME type. This registration targets GNOME-style
thumbnailers.
