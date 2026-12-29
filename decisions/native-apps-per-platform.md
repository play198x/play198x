# Decision: Each desktop gets its own native app, Mac first

**Status:** Active
**Date:** 2026-12-23
**Issue:** [play198x/play198x#122](https://github.com/play198x/play198x/issues/122)

## Decision

1. Play198x's desktop apps use each system's own toolkit: **SwiftUI** on the
   Mac, **GTK4** on Linux and **WinUI** on Windows.
2. The **Mac app comes first** and settles how the app behaves. Linux and
   Windows wait until it has.
3. Every app is a thin layer over `play198x-core`. Format, playback and
   metadata logic goes in the core, so the web player gets it too.
4. The apps are **read-only**. They never change, convert or export a file.
   Writing media in another format is Build198x's job.
5. **One file, one window.** Several can be open, as windows or tabs, but only
   one tune plays at a time. A file opens paused. A ZIP or disk image is one
   file: its window lists what is inside.
6. The Mac app supports the **latest three versions of macOS**: today 15, 26 and
   27. The oldest is dropped each autumn, when a new one comes out, and the
   oldest supported version must be one the checks run on.
7. The Mac app is for **Apple silicon only**. macOS 27 is the first version that
   doesn't run on Intel, so support ends with it. Anyone can still build from
   source on an Intel Mac, but we don't test that or promise it works.

This replaces the choice of GPUI in the
[first design](https://github.com/play198x/docs/blob/main/specs/2026-08-25-data-driven-core-design.md).

## Why

Emu198x already works this way (`decisions/native-ui-strategy.md` in
`emu198x/emu198x`), after an earlier app built with egui felt like a game
engine's interface rather than an app. Sharing the approach means the two
projects can share what they learn.

GPUI would have given one codebase for three systems. It draws its own
controls, so it feels native on none of them, and it warns of frequent breaking
changes.

The cost is writing each screen up to three times. Keeping everything but the
interface in the core holds that down, and so does not starting the second app
until the first has settled.

Three versions of macOS are the ones Apple usually still sends security fixes
to. The app is developed on macOS 27, and GitHub tests it on 15 and 26. All three
are on Apple silicon.

## How the Mac app reaches the core

`crates/play198x-app` holds what every desktop app needs between the core and its
own interface: opening a file or an archive, putting what the core says into
words, and following a tune across threads. It has no unsafe code and knows
nothing about the Mac, so the Linux app can call it from Rust.

`macos/app/bridge` exposes it to Swift through a small C interface. Only its
`ffi` module may use unsafe code. The Mac's audio thread renders straight from the
core, without a queue or a lock, because the module engine never allocates while
rendering. Play, pause, mutes and position cross threads as atomic values. A seek is worked
out on the interface's thread and picked up by the audio thread, which never
waits for it.

`.ay` and SID tunes can allocate when a frame grows. Check that before they
render on the audio thread.

The app runs in the Mac's sandbox with read-only access to the files the
listener opens, so the system enforces rule 4 as well.

It can also reach the network, for one thing only: asking the website which
version is newest. It does that by itself only after the reader says yes, at most
once a week, and sends nothing about them, their Mac or their files. It opens the
download page and never installs an update itself, because an updater such as
Sparkle would be a new dependency with its own signing key to keep safe.

## Stop and re-read this if you are about to

- add a toolkit that draws its own controls
- put format or playback logic in an app
- add saving, exporting or converting
- use the network for anything but the update check
- support a macOS older than the one the checks run on
- start the Linux or Windows app before the Mac app has settled
