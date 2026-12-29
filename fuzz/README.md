# Fuzzing

`play198x-core`'s readers run under [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz), looking for panics, hangs and runaway allocation on hostile input. The web player reads whatever file someone drops on the page, and the desktop thumbnailers run the core inside a file manager's process, so every byte it reads is untrusted. A crash is a bug in the reader: it should return a typed error instead. The family-wide rule is the 198x family's decision *Fuzz every reader of untrusted input* (private).

The fuzz crate builds the core with every optional player, `ay`, `gbs`, `nsf`, `sap`, `sid`, `spc` and `ym`, on. Each target formats every result and error with `{:?}`, and errors with `{}` as well, so a panic in a `Debug` or `Display` impl counts too. A value holding a bulk buffer, such as an image's pixels or a tune's payload, is formatted by its fields and the buffer's length: those `Debug` impls are derived, and printing a megabyte of pixels on every run would only slow the fuzzer down. `drive.rs` holds what the targets do with bytes, so the `pipeline` target drives each reader exactly as that reader's own target does.

| Target | What it reads |
|---|---|
| `probe` | `probe::identify`: naming a format from its bytes. |
| `container` | `Container::from_bytes`, then `entries` and `read` on up to 16 entries and on names that are not there: plain bytes, ZIP and LHA archives, Amiga ADF disk images, and PowerPacked entries decrunched on the way out. |
| `container-open` | The same walk from a path, through `Container::open`. Each run rewrites one temporary file per fuzzing process. |
| `image` | `decode::image` for every format, including the refusals for formats that are not pictures, and `metadata::image_meta`. |
| `module` | `decode::module`, `metadata::module_meta` (which times the whole song), and the engine: about 50 ticks of `render`, then a few ticks from each order through `seek_order`, then paused. |
| `anim` | `anim::Animation::open`, which applies every delta once, then playback by `tick`, `advance`, `restart` and forced speeds. |
| `ay-parse` | `player::ay::format::parse` and `metadata::ay_meta`, with nothing run. |
| `ay-play` | `AyPlayer::new`, which runs the tune's init routine on the ROM-free 128K Spectrum host, then four interrupts: two direct, two through `FramePump`. The first input byte picks the song, the second picks a sample rate from `drive::RATES`, and the rest is the file. |
| `sid-parse` | `player::sid::format::parse`, `SidFile::speed` and `metadata::sid_meta`, with nothing run. |
| `sid-play` | `SidPlayer::new`, which runs the init routine on the ROM-free C64 host, then four play calls, laid out like `ay-play`. |
| `nsf-parse` | `player::nsf::format::parse` and `metadata::nsf_meta`, with nothing run. |
| `nsf-play` | `NsfPlayer::new`, which runs the init routine on the small NES host, then four play calls, laid out like `ay-play`. |
| `gbs-parse` | `player::gbs::format::parse` and `metadata::gbs_meta`, with nothing run. |
| `gbs-play` | `GbsPlayer::new`, which runs the init routine on the small Game Boy host, then four pictures' worth of the tune, laid out like `ay-play`. |
| `sap-parse` | `player::sap::format::parse` and `metadata::sap_meta`, with nothing run. |
| `sap-play` | `SapPlayer::new`, which runs the init routine on the small Atari host, then four pictures' worth of the tune, laid out like `ay-play`. |
| `spc-parse` | `player::spc::format::parse` and `metadata::spc_meta`, with nothing run. |
| `spc-play` | `SpcPlayer::new`, then four frames of the snapshot running on the small SNES sound-module host. The first byte picks the sample rate. |
| `ym-play` | `YmPlayer::new` and `metadata::ym_meta`, then four frames of the tune with a seek half way. |
| `pipeline` | What a shell does with a dropped file: open the container, read its entries, identify each, then decode or play the first four. |

A player renders a bounded amount of audio, enough that the tune's own init and play routines run on the CPU and drive the chip. Running past the timeout there is a hang, and a hang is a bug.

A `Finding:` comment in a target marks input that crashes or hangs a reader in a way that stops the target from getting further. The target steps round that input so the run can go on. Remove the guard when the reader is fixed: a `Finding (#N):` guard must be removed in the PR that fixes issue #N.

## Running a target

Use the pinned stable toolchain with no sanitizer. The crate forbids `unsafe`, so a sanitizer would add nothing.

```sh
cargo install cargo-fuzz
(cd fuzz && cargo run --locked -p play198x-seedgen)   # writes fuzz/seeds/
cargo fuzz run --sanitizer none container fuzz/corpus/container fuzz/seeds/container -- -max_len=2097152
```

`-max_len` matters: without it libFuzzer stays near 4 KB, and an Amiga disk image is 901,120 bytes.

## Inputs

- `seeds/<target>/` is generated, not committed: `seedgen` builds synthetic files with the Format198x writers (ILBM, ProTracker, Koala, Art Studio, SCREEN$, ADF), the `zip` writer, and minimal hand-built headers and bitstreams for ANIM deltas, PowerPacker, `.ay`, PSID/RSID, NSF, GBS, SAP and SPC. The `.ay`, SID, NSF, GBS, SAP and SPC seeds carry a few hand-assembled Z80, 6502, Game Boy or SPC700 instructions that program the sound chip and return, so playback reaches the CPU and the chip. There is a seed at every length a length-only rule accepts. `seedgen` checks that each target's reader accepts every seed. They come to about 17 MB, mostly disk images, which is why CI generates them on each run.
- `regressions/<target>/` holds minimised inputs that once crashed. Add the input with the fix, so CI replays it on every pull request.

Never use real music, pictures, disk images or ROMs as seeds or regressions: they are usually copyrighted.

## CI

`.github/workflows/fuzz.yml` calls the family's shared `rust-fuzz.yml`. On a pull request it builds every target and replays the seeds and regressions once. A daily run fuzzes each target for a minute and opens an issue if anything crashes.

To see what a target reaches, `cargo fuzz coverage --sanitizer none <target> <corpus dirs>` writes coverage data that `llvm-cov` from the `llvm-tools-preview` component can report on.
