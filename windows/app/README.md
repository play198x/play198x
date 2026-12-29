# Play198x for Windows

The native Windows app, built on WinUI. It plays every kind of tune, shows every
kind of picture and animation, and looks inside archives and disk images. It isn’t
released yet. The [plan](https://github.com/play198x/docs/blob/main/plans/2026-12-29-windows-app.md)
says why it is built this way.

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

## Packaging

`package/package.ps1` makes the MSIX file that the Microsoft Store takes, with the
app, its icons, its file types and its licences. The Windows App Runtime isn't in it,
because Windows fetches that itself. The package isn't signed, so Windows won't
install it: the Store signs it. `package/try.ps1` installs the files that went into
it instead, on a computer in developer mode. For anyone else to test, there is a ZIP
of the program, which runs from its folder.

The Windows package workflow does both for each processor, and publishes nothing. The
Store gives each app an identity, which goes in the repository variables
`WINDOWS_STORE_IDENTITY`, `WINDOWS_STORE_PUBLISHER` and `WINDOWS_STORE_AUTHOR`.
Raise `version` in `Cargo.toml` for each release. The Store wants it to start at 1 or
more.
