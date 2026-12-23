# Explorer thumbnails for Amiga ILBM

This opt-in prototype for x64 and Arm64 Windows handles only .ilbm. It reads an IStream in the Shell's normal isolation model. It leaves Open, .iff, .scr and preview handlers alone. The provider rejects streams over 8 MiB and requires FORM ILBM. The core decoder bounds source dimensions at 4096. It returns an opaque top-down 32-bit bitmap at most 512 pixels on either side, accounting for Amiga pixel aspect.

## Build

Explorer needs a DLL that matches Windows itself, so build natively: Arm64 Windows cannot use the x64 DLL. In the matching x64 or ARM64 Native Tools command prompt with Rust's MSVC toolchain, from this folder:

```bat
cargo test --locked
cargo build --release --locked
cl /std:c++17 /EHsc /LD /MD provider.cpp target\release\play198x_ilbm_thumbnail.lib /link /DEF:exports.def /OUT:Play198x.dll gdi32.lib ole32.lib uuid.lib advapi32.lib bcrypt.lib userenv.lib ws2_32.lib ntdll.lib synchronization.lib
```

## Native acceptance

Passed on Windows 11 Pro Arm64, build 26300, in a UTM virtual machine on an Apple M2 Max, 23 December 2026. The Arm64 DLL was built with MSVC 14.44 and Rust 1.100.1, and registered from an unelevated account.

- Explorer drew test.ilbm as the red and blue checkerboard, red at top left, and gave the wrong-format file the fallback icon. The DLL loaded in dllhost.exe, not Explorer.
- A second install was refused.
- The default application was unchanged after install and after removal, both with no application set for .ilbm and with one set.
- After removal the provider registration was gone and a fresh ILBM had no thumbnail. An empty `.ilbm\ShellEx` key remained.

On x64, the `Windows thumbnail prototype` workflow builds the DLL with MSVC on Windows Server 2025 and runs `check.ps1` as a new standard user. It installs the provider, asks the Shell for the thumbnail of a good and a wrong-format file, then uninstalls. It also saves a screenshot of the files in Explorer, including sunset.ilbm, an original 320×200 picture. x64 desktop editions of Windows have not been tested.

Run Explorer and the installer as an ordinary user. Windows ignores per-user COM registration in elevated processes, so they show no thumbnail.

### Repeat the check

Record the Windows edition, build and CPU. Use a disposable test account and a directory the user controls. Keep the DLL there until unregistration. In native 64-bit PowerShell, record the current default application and the output of the following query before registration and after removal.

```powershell
reg.exe query HKCR\.ilbm /s
```

1. Run `./register.ps1 Install` without elevation. It refuses to replace a registered handler.
2. With thumbnails enabled, use large icons in Explorer. The included original test.ilbm should show a red and blue checkerboard, red at top left. Copy README.md under a fresh .ilbm filename and confirm it gets the fallback icon. Use fresh filenames for each test to avoid stale thumbnails.
3. Check that opening an ILBM still uses the same application. Run `./register.ps1 Uninstall` from this folder. Check that the provider registration is gone and Open is unchanged. Empty parent keys may remain. Repeat with fresh copies after signing out and back in if the Shell caches the association.
