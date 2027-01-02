# Changelog

## [0.11.1] - 2027-01-02

### Fixed

- A few Game Boy tunes that played at twice or half their speed now play at the
  right one, and the first pulse channel starts with the right tone.
- Game Boy and Atari ST tunes no longer whine where a channel rests at a
  frequency too high to hear.
- A YM2 tune's drums, which the file doesn't hold, are silent rather than a
  wrong note.

## [0.11.0] - 2026-12-29

### Added

- `Player` plays SNES music (`.spc`). `voiceCount` is 8, and `voiceNote` is
  always 0, because the voices play recorded sounds. `finished` becomes true
  when a tune that gives its length has faded out.
- `spcMeta` reads a tune's title, game, artist, publisher, year, comment and
  length.

## [0.10.0] - 2026-12-28

### Added

- `Player` plays Atari 8-bit music (`.sap`). `voiceCount` is 4, or 5
  when the computer's own speaker plays too, or 8 for a tune written for two
  sound chips, the left one's first. `finished` becomes
  true when a song that gives its length reaches it.
- `sapMeta` reads a tune's title, author, date and song count, whether it is in
  stereo, and each song's length.

## [0.9.0] - 2026-12-28

### Added

- `Player` plays Game Boy music (`.gbs`), with `voiceCount` 4 for its two
  pulses, wave channel and noise.
- `gbsMeta` reads a tune's title, author, copyright and song count.

## [0.8.0] - 2026-12-26

### Added

- `Player` plays YM tunes (`.ym`), which most Atari ST music is kept as, with
  `voiceCount` 3. `seek` works on them, as it does on modules.
- `ymMeta` reads a tune's title, author, comment and length.

## [0.7.0] - 2026-12-26

### Added

- `probe` and `decode_image` read Atari ST pictures from DEGAS, DEGAS Elite and
  NEOchrome, as `"degas"` and `"neochrome"`.
- `Motion` cycles the colours of the ST pictures that ask for it.

## [0.6.0] - 2026-12-25

### Added

- `Player` plays NES music (`.nsf`), with `voiceCount` 5 for its two pulses,
  triangle, noise and samples. A tune that needs a cartridge's extra sound chip
  is refused by name.
- `nsfMeta` reads a tune's title, author, copyright and songs.

## [0.5.0] - 2026-12-24

### Added

- `Motion` moves the colours in a picture as time passes: FLASH on a Spectrum
  screen, and colour cycling in an Amiga ILBM.

## [0.4.1] - 2026-12-24

### Added

- `Container` opens LHA archives (`.lha`, `.lzh`), and `kind` says `"lha"` for
  one.

## [0.4.0] - 2026-12-23

### Added

- `Player` hands over each voice's own samples through `voicesPtr` and
  `voiceCount`, says what each is playing with `voiceNote` and `voiceSample`,
  and mutes one with `setMuted`.
- `Player.seek` goes to a time in a module as if it had played to there, and
  `elapsedMs` says how far any tune has got.
- `modulePatterns` returns a module's patterns, for drawing as a tracker does.

### Changed

- A `.ay` song that gives its length fades out and stops there, and `finished`
  says so. It used to play on until paused.

### Fixed

- SID tunes that set their own speed on the C64's timer play at that speed.
  They were all played at 60 Hz.

## [0.3.3] - 2026-12-23

### Changed

- An `Animation` whose file sets no speed plays at 15 frames a second, rather
  than 60. `speedSet` is still false for it.

### Fixed

- Animations saved by Deluxe Paint play at the speed set there.
- Interlaced Amiga pictures report the right pixel shape. They were shown at
  half their proper width.
- SID tunes play with the corrected envelope timing from
  `emu198x-mos-sid-6581` 0.11.

## [0.3.2] - 2026-11-30

### Added

- `Container.kind` says what the bytes turned out to be: `zip`, `adf` or
  `plain`. A shell can open an entry that is itself an archive — a TOSEC ZIP
  holding an Amiga disk image — by opening the entry's bytes as a `Container`
  and checking that it is not `plain`, without repeating the core's sniffing.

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
