# Changelog

## [0.3.1] - 2026-11-30

### Added

- Amiga ANIM animations play. `probe` names them `anim`, and an `Animation`
  plays one frame by frame on a clock the caller drives with `tick`, with
  `advance`, `restart`, play/pause, and a forced speed for files that don't set
  their own. Each frame is read through `rgbaPtr` and `rgbaLen` without a
  copy, or copied out with `rgba`. `maxInputBytes` gives the 16 MiB input
  limit to check before constructing.
- Amiga pictures in HAM6 and Extra Half-Brite now decode, from
  `play198x-core` 0.4.6.

Animation support adds 21.0 KiB to the `.wasm` (8.8 KiB gzipped).

## [0.3.0] - 2026-08-31

### Added

- Probe, metadata, subtune selection, and ROM-free playback for callable PSID tunes.
- A `playbackError` result for typed failures discovered after playback starts, including mapped C64 ROM reads.
