# Explorer thumbnails for Amiga ILBM

This opt-in x64 prototype handles only .ilbm. It reads an IStream in the Shell's normal isolation model. It leaves Open, .iff, .scr and preview handlers alone. The provider rejects streams over 8 MiB and requires FORM ILBM. The core decoder bounds source dimensions at 4096. It returns an opaque top-down 32-bit bitmap at most 512 pixels on either side, accounting for Amiga pixel aspect.

## Build on x64 Windows

In an x64 Native Tools command prompt with Rust's MSVC toolchain, from this folder:

```bat
cargo test --locked
cargo build --release --locked
cl /std:c++17 /EHsc /LD /MD provider.cpp target\release\play198x_ilbm_thumbnail.lib /link /DEF:exports.def /OUT:Play198x.dll gdi32.lib ole32.lib uuid.lib advapi32.lib bcrypt.lib userenv.lib ws2_32.lib ntdll.lib synchronization.lib
```

## Native acceptance still pending

Record the Windows edition, build and CPU. Use a disposable test account and a directory the user controls. Keep the DLL there until unregistration. In 64-bit PowerShell, record the current default application and the output of the following query before registration and after removal.

```powershell
reg.exe query HKCR\.ilbm /s
```

1. Run `./register.ps1 Install` without elevation. It refuses to replace a registered handler.
2. With thumbnails enabled, use large icons in Explorer. The included original test.ilbm should show a red and blue checkerboard, red at top left. Copy README.md under a fresh .ilbm filename and confirm it gets the fallback icon. Use fresh filenames for each test to avoid stale thumbnails.
3. Check that opening an ILBM still uses the same application. Run `./register.ps1 Uninstall` from this folder. Check that the provider registration is gone and Open is unchanged. Empty parent keys may remain. Repeat with fresh copies after signing out and back in if the Shell caches the association.

The Rust tests and x64 GNU cross-link were checked on macOS. The MSVC build, PowerShell registration, actual Explorer rendering and removal have not been exercised on Windows.
