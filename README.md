# Play198x

The retro media player/viewer for the 198x family — plays and previews vintage media without booting a whole machine.

Audio (SID, AY/YM, NES, tracker formats), images (IFF/ILBM, C64 koala/hires, Spectrum SCR), and animation (Amiga ANIM, FLI/FLC). The boundary with [Emu198x](https://github.com/emu198x): Emu198x *executes programs* (boots a machine); Play198x *renders media* (a tune, image, or animation that isn't a bootable program).

## Status — the core and the web player are live

`play198x-core` is the published library underneath everything else: it
opens a retro media file from a plain path, a ZIP, an LHA archive or an Amiga ADF, identifies
it from its bytes, and hands back an image or something playable. Containers,
PowerPacker decrunching, identification, image decoding, the ProTracker engine
ZX Spectrum `.ay`, ROM-free callable PSID, NES `.nsf`, Game Boy `.gbs`, Atari 8-bit `.sap`,
SNES `.spc` and Atari ST `.ym` playback are all in. AY, SID, NSF, GBS, SAP, SPC and YM have separate optional features, so an image-only consumer acquires no CPU
or sound chip.

`@play198x/web` is the WebAssembly build of that library, and
[play198x.github.io](https://play198x.github.io) is a page that *is* the
player: drop a file on it and it draws or plays in the browser. It reads ZX
Spectrum SCREEN$ and `.ay`, Commodore 64 Koala Paint, Art Studio and PSID, Amiga IFF
ILBM, Atari ST DEGAS and NEOchrome, and ProTracker MOD. An `.ay` tune's own Z80 code runs against Emu198x's
published CPU and AY crates on a ROM-free 128K Spectrum host, including its
beeper, subtunes, memory paging and AY register reads. A callable PSID's 6502
code runs against Emu198x's SID core; RSID, self-driven, multi-SID and
ROM-dependent tunes are identified and explicitly declined. An NSF tune's runs
against its NES sound chip; tunes that need a cartridge's extra sound chip are
declined by name. A GBS tune's runs on a small Game Boy host.
Open replacement ROMs do not extend that callable slice; the measured benefit
does not justify a firmware distribution surface or output that cannot be
claimed compatible with an original C64. See the
[decision record](decisions/open-roms-do-not-extend-callable-sid-playback.md).
Self-driven SID remains the emulator's job: RSID and zero-play-address PSID
require continuously scheduled C64 interrupt hardware, not another callable
media routine. The [self-driven SID decision](decisions/self-driven-sid-belongs-to-a-c64-emulator.md)
records the corpus and reference-player evidence.

There's a native Mac app in [`macos/app`](macos/app/README.md):
[download it](https://play198x.github.io),
for Apple silicon and macOS 15 or later. It plays modules, `.ay` and SID
tunes, NES, Game Boy, Atari ST and Atari 8-bit tunes, and SNES tunes from the next version, shows pictures and animations, and looks inside ZIPs, LHA archives and Amiga disk
images. Linux and Windows get their own native apps once the
Mac one has settled; the
[decision record](decisions/native-apps-per-platform.md) explains why. Each is
deliberately thin: anything an app can do is an operation the core exposes.

Design lives in [`play198x/docs`](https://github.com/play198x/docs): the
[core design](https://github.com/play198x/docs/blob/main/specs/2026-08-25-data-driven-core-design.md)
and the [website design](https://github.com/play198x/docs/blob/main/specs/2026-08-26-website-design.md).

A guiding rule: Play198x is a **thin consumer of Emu198x's chip and CPU cores** (SID/AY/Paula/VIC, 6502/Z80) for the formats that need a player, and decodes pure-data formats (IFF/SCR images) directly. It never reimplements chip emulation.

## Building and checking

The web shell is deliberately excluded from the root Cargo workspace, so a
plain workspace command does not cover the whole repository. Run
`scripts/check` to apply the same format, lint, test, lockfile and WebAssembly
build contract as CI to both Cargo trees. It requires `wasm-pack` and the
`wasm32-unknown-unknown` Rust target.

Before committing, `scripts/check prepare` formats both trees and refreshes the
web shell's path-dependency lock entries without updating unrelated transitive
dependencies. Individual CI-sized phases are listed by `scripts/check --help`.

The cargo-fuzz targets in [`fuzz/`](fuzz/README.md) are a third Cargo tree,
outside `scripts/check`. The Fuzz workflow builds them and replays their seeds
on every pull request, and fuzzes each one daily.

Play198x is the media player/viewer sibling in the 198x family. Its boundary is governed by the 198x family's decision *Play198x is a sibling — the retro media player/viewer (audio, image, animation)* (private).
