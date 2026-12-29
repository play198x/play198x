# Play198x for Mac

A native player and inspector for retro media, written in SwiftUI over
`play198x-core`. It shows ZX Spectrum, C64 and Amiga pictures, plays ProTracker
modules with their channels and patterns on view, plays ZX Spectrum `.ay`,
C64 PSID, NES `.nsf`, Game Boy `.gbs`, Atari 8-bit `.sap`, SNES `.spc` and Atari ST `.ym`
tunes with each channel on view, plays Amiga animations, and shows what each file says about itself. It lists the files inside ZIPs, LHA
archives and Amiga disk images. No ROM is included or needed.

It is read-only, and opens each file in its own window or tab. Starting one
tune pauses the others.

## Build

You need an Apple silicon Mac with macOS 15 or later, Xcode with the Swift 6
compiler, [XcodeGen](https://github.com/yonaskolb/XcodeGen) and the repository's
Rust toolchain. It may build on an Intel Mac too, but nobody tests that.

```sh
macos/app/build.sh
open "macos/app/.build/xcode/Build/Products/Release/Play198x.app"
```

This build is not signed for distribution; see [Release](#release). Open a file
from the File menu, drop one on a window or the Dock icon, or use **Open
With** in Finder. Press Space to play and pause.

## Test

```sh
macos/app/build.sh test
```

The tests check that the Mac's audio output carries exactly the samples the core
rendered, and that a picture's window draws exactly the core's pixels. Set
`TEST_RUNNER_PLAY198X_TUNE` to a real tune's path to also time
rendering and play 20 seconds of it, muted, on the real output.

## Release

`package.sh <folder>` builds the app and puts it in `Play198x.dmg`. On your own
Mac that image is unsigned, which is enough to try it there.

The **Mac release** workflow runs the same script with the Developer ID
certificate and has Apple notarise the result. Run it from `main`:

- **With no version**, it publishes nothing. The disk image is in the run's
  `mac-app` artifact.
- **With a version**, such as `0.1.0`, it also publishes a release tagged
  `mac-v0.1.0`. The app has its own versions, apart from the library's.

Then set the new version, and the oldest macOS it runs on, in `public/mac.json` in
the [website's repository](https://github.com/play198x/play198x.github.io). The
download button and the app's update check both read it, so do this only once the
download works.

It needs six organisation secrets, with the names and steps in
[Emu198x's signing guide](https://github.com/emu198x/emu198x/blob/main/.github/macos-signing.md).

`scripts/licences.py` writes the Licences page in Help from the libraries the app
contains. It stops the build if one has a licence nobody has checked.

## Icon and help

The icon is the Play tile from the 198x logo suite, placed on Apple's icon grid.
`icon/make.py` renders it again from the suite's `play-icon-colour.svg`.

`Help/` is the Help Book behind the Help menu. Update it in the same change as
anything it describes.

## How it fits together

[`crates/play198x-app`](../../crates/play198x-app) opens files, describes them and
tracks what a tune is playing, for this app and the ones to come. It keeps the last
second or so of what was played, so the display can match a Bluetooth speaker that
is running behind. `bridge/` is the C interface between that and Swift. The
[decision record](../../decisions/native-apps-per-platform.md) explains the
approach.
