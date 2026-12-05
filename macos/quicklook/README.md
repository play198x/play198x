# Play198x Disk Preview for macOS

An experimental, read-only Finder Quick Look preview for uncompressed
Amiga ADF floppy images. Select an ADF and press Space to see its label,
OFS/FFS type, size and directory tree. It neither boots nor edits the disk.
HDF, compressed ADF, thumbnails and media playback are outside this slice.

The native extension gets the selected file URL from Quick Look. A small
Rust bridge renders bounded, self-contained HTML using the same published
Format198x ADF parser as Play198x. It reads at most the largest supported ADF
plus one byte, limits the listing to 512 entries and 16 nested levels, and
escapes all disk labels and filenames. A failed preview is not a claim that
the disk cannot be opened by other Amiga tools.

## Build and try it

Requires macOS 13 or later, Xcode with selected command-line tools, the
repository's Rust toolchain, and [XcodeGen](https://github.com/yonaskolb/XcodeGen)
available on PATH. From the repository root:

```sh
macos/quicklook/build.sh
open "macos/quicklook/.build/products/Release/Play198x Disk Preview.app"
cargo run --locked --manifest-path macos/quicklook/bridge/Cargo.toml \
  --example fixture -- "$PWD/preview-demo.adf"
open -R "$PWD/preview-demo.adf"
```

Open the built app once so macOS discovers its embedded extension. In Finder,
press Space on `preview-demo.adf`. Check for **Preview Demo**, **OFS**,
**880 KiB**, and `Docs/Read Me`. Repeat with a malformed file ending in
`.adf`: it should show a readable failure. Check the source file hash before
and after. If another ADF Quick Look provider is installed, test with it
disabled in System Settings. This is a local ad-hoc build, not a signed and
notarized distribution.

The macOS CI job runs bridge tests and checks the signed app bundle; it does
not exercise Finder or file association on a logged-in desktop.
