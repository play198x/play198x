# Play198x for Mac

A native player and inspector for retro media, written in SwiftUI over
`play198x-core`. It shows ZX Spectrum, C64 and Amiga pictures, plays ProTracker
modules with their channels and patterns on view, plays ZX Spectrum `.ay` and
C64 PSID tunes with each channel on view, plays Amiga animations, and shows what
each file says about itself. It lists the files inside ZIPs and Amiga disk
images. No ROM is included or needed.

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

The app is built for this Mac only and is not signed for distribution. Open a
file from the File menu, drop one on a window or the Dock icon, or use **Open
With** in Finder. Press Space to play and pause.

## Test

```sh
macos/app/build.sh test
```

The tests check that the Mac's audio output carries exactly the samples the core
rendered, and that a picture's window draws exactly the core's pixels. Set
`TEST_RUNNER_PLAY198X_TUNE` to a real tune's path to also time
rendering and play 20 seconds of it, muted, on the real output.

## Icon and help

The icon is the Play tile from the 198x logo suite, placed on Apple's icon grid.
`icon/make.py` renders it again from the suite's `play-icon-colour.svg`.

`Help/` is the Help Book behind the Help menu. Update it in the same change as
anything it describes.

## How it fits together

`bridge/` is the C interface between Swift and Rust. It also keeps the last second
or so of what was played, so the display can match a Bluetooth speaker that is
running behind. The
[decision record](../../decisions/native-apps-per-platform.md) explains the
approach.
