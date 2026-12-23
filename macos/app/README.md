# Play198x for Mac

A native player and inspector for retro media, written in SwiftUI over
`play198x-core`. This first version plays ProTracker modules and shows what
they say about themselves. Pictures, animations, `.ay` and SID tunes, and
choosing a file inside a ZIP or disk image come next: see
[#122](https://github.com/play198x/play198x/issues/122).

It is read-only, and opens each file in its own window or tab. Starting one
tune pauses the others.

## Build

You need macOS 14 or later, Xcode with the Swift 6 compiler,
[XcodeGen](https://github.com/yonaskolb/XcodeGen) and the repository's Rust
toolchain.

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
rendered. Set `TEST_RUNNER_PLAY198X_MOD` to a real module's path to also time
rendering and play 20 seconds of it, muted, on the real output.

`bridge/` is the C interface between Swift and Rust. The
[decision record](../../decisions/native-apps-per-platform.md) explains the
approach.
