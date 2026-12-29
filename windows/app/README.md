# Play198x for Windows

The native Windows app, built on WinUI. So far it plays every kind of tune, shows
every kind of picture and animation, and looks inside archives and disk images. It
is not packaged yet, so File Explorer doesn’t know which files it opens. The [plan](https://github.com/play198x/docs/blob/main/plans/2026-12-29-windows-app.md)
says what comes next.

It needs Windows 11 and version 2.6 of the
[Windows App Runtime](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/downloads).

```sh
cargo run --release -- tune.mod
```

`cargo run --release -- --sync-check` clicks about once a second. The wave should jump exactly when you
hear each click, over Bluetooth too.

`cargo run --release --example delay` measures the same thing without ears: it
records what Windows sends to the speaker, and compares it with what the app said
was playing. In a virtual machine on a Mac the two differ by 2 to 33 ms, in steps
of Windows' 10 ms mixing period, so it fails its own limit of 20 ms there. A real
computer hasn't been measured yet.

`try.ps1 <folder>` opens the built app, presses Play and takes a picture of its
window.
