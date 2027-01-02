# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.2](https://github.com/play198x/play198x/compare/play198x-core-v0.6.1...play198x-core-v0.6.2) - 2027-01-02

### Fixed

- leave out the drums that YM2 files don't hold
- silence the whine in some Atari ST tunes
- silence the whine in some Game Boy tunes
- start the first Game Boy pulse with the right tone
- play more Game Boy tunes at the right speed

## [0.6.1](https://github.com/play198x/play198x/compare/play198x-core-v0.6.0...play198x-core-v0.6.1) - 2026-12-29

### Added

- play SNES music

## [0.6.0](https://github.com/play198x/play198x/compare/play198x-core-v0.5.3...play198x-core-v0.6.0) - 2026-12-28

### Added

- [**breaking**] play Atari 8-bit music

## [0.5.3](https://github.com/play198x/play198x/compare/play198x-core-v0.5.2...play198x-core-v0.5.3) - 2026-12-28

### Added

- play Game Boy music

## [0.5.2](https://github.com/play198x/play198x/compare/play198x-core-v0.5.1...play198x-core-v0.5.2) - 2026-12-26

### Added

- play Atari ST music

## [0.5.1](https://github.com/play198x/play198x/compare/play198x-core-v0.5.0...play198x-core-v0.5.1) - 2026-12-26

### Added

- open Atari ST pictures

## [0.5.0](https://github.com/play198x/play198x/compare/play198x-core-v0.4.13...play198x-core-v0.5.0) - 2026-12-26

### Added

- *(core)* [**breaking**] play NES music

## [0.4.13](https://github.com/play198x/play198x/compare/play198x-core-v0.4.12...play198x-core-v0.4.13) - 2026-12-24

### Added

- flash Spectrum screens and cycle Amiga colours

## [0.4.12](https://github.com/play198x/play198x/compare/play198x-core-v0.4.11...play198x-core-v0.4.12) - 2026-12-24

### Added

- look inside LHA archives

## [0.4.11](https://github.com/play198x/play198x/compare/play198x-core-v0.4.10...play198x-core-v0.4.11) - 2026-12-23

### Added

- *(core)* show, mute and end each voice of a chip tune

### Fixed

- *(core)* play SID tunes at the speed they ask for

## [0.4.10](https://github.com/play198x/play198x/compare/play198x-core-v0.4.9...play198x-core-v0.4.10) - 2026-12-23

### Added

- *(core)* go to any frame of an animation, and loop
- *(core)* seek in a module, mute channels and read them apart

### Fixed

- *(core)* play Amiga animations at the speed they were made for
- open 82-cylinder Amiga disk images
- *(core)* give interlaced Amiga pictures their proper shape

## [0.4.9](https://github.com/play198x/play198x/compare/play198x-core-v0.4.8...play198x-core-v0.4.9) - 2026-12-16

### Fixed

- *(sid)* play SID tunes with the envelope timing from emu198x-mos-sid-6581 0.11

## [0.4.8](https://github.com/play198x/play198x/compare/play198x-core-v0.4.7...play198x-core-v0.4.8) - 2026-12-15

### Fixed

- *(sid)* play SID tunes with the corrected envelope from emu198x-mos-sid-6581 0.10

## [0.4.7](https://github.com/play198x/play198x/compare/play198x-core-v0.4.6...play198x-core-v0.4.7) - 2026-12-08

### Fixed

- *(mod)* qualify the strict module decoder update

## [0.4.6](https://github.com/play198x/play198x/compare/play198x-core-v0.4.5...play198x-core-v0.4.6) - 2026-11-30

### Fixed

- An ANIM's initial frame with a second, larger BMHD could make
  `Animation::open` allocate past the 1,048,576-pixel limit before failing.
  Every BMHD is now checked against the limit.
- `Animation::open` and `restart` no longer hold extra frame buffers. Peak
  memory is two planar frames, one chunky frame and one RGBA frame, plus one
  planar frame during `restart`: 8 MiB at the pixel limit with eight planes.

Frames now match FFmpeg in 967 of 974 files from the TOSEC animation
collection. The seven that differ are Extra Half-Brite animations that
change palette, where FFmpeg keeps stale half-brite colours.

## [0.4.5](https://github.com/play198x/play198x/compare/play198x-core-v0.4.4...play198x-core-v0.4.5) - 2026-11-30

### Added

- Amiga ANIM animations play. `probe::identify` names them `Format::Anim`,
  and `anim::Animation` plays them frame by frame. It supports operation 5
  (byte vertical delta), the method Deluxe Paint and most players of the day
  used, in every display mode `decode` handles, including HAM6 and Extra
  Half-Brite, with palette changes between frames. Other operations, ANIM
  brushes, embedded audio, changes of size or mode, and frames over
  1,048,576 pixels are refused with a message that names the reason.
  A damaged file is refused when it opens, not partway through playback.
- `Animation` holds two frame buffers and never the whole animation. It
  opens paused, plays with `tick(elapsed)` or `advance()`, stops on the last
  frame, and goes back with `restart()`. Each frame is held for the time the
  next frame's header gives. A file that gives no timing (every `reltime` 0)
  plays at one frame per 1/60 s and reports `speed_set: false`, and
  `set_forced_jiffies` sets a speed of your own.

`Format::Anim` comes after every existing variant, so their values are
unchanged. This is an additive patch release; existing `0.4` Cargo
requirements accept it.

## [0.4.4](https://github.com/play198x/play198x/compare/play198x-core-v0.4.3...play198x-core-v0.4.4) - 2026-11-30

### Added

- Amiga pictures in hold-and-modify (HAM6) and Extra Half-Brite now decode.
  They used to fail with "pixel index N has no CMAP entry". The CAMG `HAM`
  and `EXTRA_HALFBRITE` bits choose the mode. HAM with any plane count other
  than five or six, including AGA's HAM8, is refused with a message that
  names it. Both modes match FFmpeg pixel for pixel.

### Dependencies

- The `ay` feature's Z80 moves to `emu198x-zilog-z80` 0.9.0. Default builds
  don't use it.

This is an additive patch release; existing `0.4` Cargo requirements accept it.

## [0.4.3](https://github.com/play198x/play198x/compare/play198x-core-v0.4.2...play198x-core-v0.4.3) - 2026-10-23

### Dependencies

- *(deps)* bump zip from 8.6.0 to 9.0.4
- *(deps)* bump emu198x-mos-sid-6581 from 0.7.0 to 0.9.0
- *(deps)* bump emu198x-zilog-z80 from 0.6.0 to 0.8.0

### Fixed

- Read zip entry names and lying entries the way zip 9 reports them

## [0.4.2](https://github.com/play198x/play198x/compare/play198x-core-v0.4.1...play198x-core-v0.4.2) - 2026-09-23

### Fixed

- *(core)* validate RSID header constraints ([#53](https://github.com/play198x/play198x/pull/53))

### Fixed

- validate RSID-only reserved fields and RAM address constraints before applying
  the deliberate playback-policy refusal

## [0.4.1](https://github.com/play198x/play198x/compare/play198x-core-v0.4.0...play198x-core-v0.4.1) - 2026-08-31

### Added

- add ROM-free PSID playback

## [0.4.0](https://github.com/play198x/play198x/compare/play198x-core-v0.3.0...play198x-core-v0.4.0) - 2026-08-30

### Added

- [**breaking**] one Player contract, a frame pump, and .ay at the boundary

### Added

- **One `Player` contract, and a pump for the players that think in frames.**
  `player::Player` — `render`, `set_playing`, `position` — is what a consumer
  holds instead of a type per format. `Engine` implements it directly; a tune
  that is really a program cannot, because it produces one 50Hz frame at a
  time while a Web Audio worklet asks for 128 samples, so
  `player::pump::FramePump` reconciles the two behind a `FrameSource` trait.
  That seam is where a 50Hz click would come from, so it is written and tested
  once rather than per format — SID, NSF and SAP implement one trait and
  inherit both.
- `player::Position` reports where playback has got to: `Module` for a tracker
  module walking an order table, `Frame { song, frame }` for everything driven
  by an interrupt. One variant per *shape* rather than per format, so adding
  SID will not change it.

### Changed

- **Breaking: `engine::Position` is now `engine::ModulePosition`.** The name
  was accurate when there was one kind of position and misleading now that
  `player::Position` holds both.
- **Breaking: `AyPlayer::render` is now `render_frame`.** It fills exactly one
  frame, while `Player::render` fills any request; two contracts sharing a
  name is how a caller asks for 128 samples and silently gets 960.
- **Breaking: `AyMeta::songs` is `Vec<AySong>` and `AyMeta::length_frames` is
  gone.** Each song carries its own length and fade. A single file-level
  figure was song 0's answer given to every question, which is wrong the
  moment an interface offers a choice of song — and 278 of the 696 files in
  the local archive are multi-song.

## [0.3.0](https://github.com/play198x/play198x/compare/play198x-core-v0.2.0...play198x-core-v0.3.0) - 2026-08-29

### Changed

- **Breaking: the `ay` host is a 128K Spectrum's memory, not a flat 64 KB.**
  It had been claiming to be a 128K in its frame length and its AY clock while
  its RAM had no banking at all, so a tune that paged memory ran code the host
  quietly threw away. `Memory` now holds eight 16 KB RAM banks: bank 5 fixed at
  `$4000`, bank 2 at `$8000`, and port `$7FFD` choosing which bank shows
  through `$C000-$FFFF`. The latch is decoded as the hardware decodes it — A15
  and A1 low, so `$5FFD` and `$3FFD` reach it too — and bit 5 locks paging for
  the rest of the song, there being no reset short of starting the next one.
  `$0000-$3FFF` stays RAM whatever the ROM-select bit asks for: there is no ROM
  to page in, and that region holds the `RET` stub the `.ay` format's player is
  required to supply. An `.ay` block names an address and never a bank, so the
  file's image of `$C000-$FFFF` is what every pageable bank starts with —
  otherwise a tune that pages would find its own code gone. `Memory::page`
  returns whether the latch accepted the write.
- **Breaking: the AY chip belongs to `SpectrumHost`, as `SpectrumHost::ay`,
  and answers its own ports.** An `IN` from the AY's register port used to
  return `0xFF`, which is the right answer for a port with nothing behind it
  and the wrong one for the port the sound chip is on: it tells a tune probing
  for the chip that there is no chip. The host now answers from the chip when
  one is fitted and as the unattached bus when none is, so every caller of the
  public `step` gets one answer rather than one per caller. `SpectrumHost` has
  gained `ay: Option<Ay3_8910>` (with `Ay3_8910` re-exported, since the field
  is public) and lost `ay_write`, which existed only so the player could drain
  chip writes it no longer has to.
- **Breaking: `AyPlayer::fffd_read` and `AyPlayer::fffd_read_would_differ` are
  now `ay_read` and `ay_reads_non_ff`.** Both are corpus-sweep instrumentation
  that no production code reads. The old pair counted what a read *would* have
  returned had the chip been asked; the chip is asked now, so the counter
  reports what reads actually got.

### Fixed

- **a returned play routine no longer leaves the CPU running for the rest of
  the frame.** `AyPlayer::frame` clocks the chip and the beeper through the
  remainder of a frame after the tune's routine returns, and it used to clock
  the CPU with them, relying on a `HALT` byte parked at the return address to
  stop it. Any block that covers that address overwrites the byte — 57 of the
  archive's 1,536 playable tunes ended a run with something else there — and
  banking adds a second way to lose it, since the address is inside the window
  `$7FFD` repoints. Those tunes spent most of every frame executing their own
  data as code, which does not sound like a crash: Ghosts'n'Goblins' play
  routine never touches the sound chip at all, and every note it appeared to
  make was the runaway. The remainder of a frame now advances the chip, the
  beeper and the clock without the CPU, which is what the machine does while
  the player waits for its next interrupt. Across the archive this takes tunes
  overrunning their frame budget from 128 to 85 and overrunning frames from
  17,599 to 14,085. Eight subtunes that rendered silence now play; three that
  appeared to play now render silence, and all three are the fault rather
  than a loss — Ghosts'n'Goblins, Target Renegade song 4 and Star Dragon
  song 2 were making their sound by executing their own data or by resuming
  a mis-detected return, and each writes neither the chip nor the speaker
  once that stops.
- **the sentinel return address is recognised at an instruction boundary.**
  A bare `PC == 0xFFFF` check matches part-way through an instruction whose
  operand fetches pass through that address, which matters now that the CPU is
  left where the check stopped it. The boundary is an edge on
  `Z80::instructions_retired`, not `Z80::instruction_complete`, which is a
  level that stays true throughout the following opcode fetch and so still
  matches mid-instruction — and it is not a hypothetical mismatch: Star
  Dragon's song 2 was stopped mid-instruction by it, and the corrupted resume
  was where its beeper writes came from. `call` also runs on to the end of the
  instruction in flight when its budget expires, so a routine that never
  returns no longer leaves the core part-way through one for the next frame to
  resume. That is a behaviour change as well as a measurement one: ten beeper
  subtunes turn out to overrun every frame rather than every other one, and
  one of them (Starfox song 7) moves its peak by 13%.
- **frame 0 no longer carries the init routine's output.** `new()` runs init
  through the whole host, so the chip had been accumulating output and the
  beeper buffer filling before the first frame was asked for — and since the
  two accumulate at different rates, the first rendered frame was not merely
  late but internally skewed. Both are drained after init, and the beeper's DC
  blocker reset.
- **a `sample_rate` of zero no longer produces infinities.** Flooring the rate
  is not what does it: at 1 Hz the DC blocker's pole is -218.9, far outside
  the region where a one-pole high-pass converges, and a tune that drives the
  speaker reaches an infinite peak by its eighteenth frame. The pole itself is
  floored at 0, which leaves a plain difference — still a DC blocker, and
  incapable of diverging. The rate keeps its floor of 1 for the division, and
  the frame's sample count one of its own, because the chip's downsampler
  takes it as a divisor.
- **`probe::identify` and the `.ay` parser agree on how short is too short.**
  An eight-byte `ZXAYEMUL` file identified as `Confidence::Certain` and then
  failed to parse as `NotAnAyFile`. Both now use `probe::AY_MIN_LEN`, which is
  declared in the ungated module so the gated parser can share it.

## [0.2.0](https://github.com/play198x/play198x/compare/play198x-core-v0.1.3...play198x-core-v0.2.0) - 2026-08-29

### Added

- play Spectrum `.ay` tunes, behind the optional `ay` feature. An `.ay` file is
  Z80 code plus the addresses to call, not sample data, so `AyPlayer` loads the
  tune's blocks into a bare 128K Spectrum host — RAM, a CPU, and the two ports a
  tune makes a noise with — runs its init routine, then calls its interrupt
  routine once per 50Hz frame and renders the AY chip and the beeper together.
  No ROM is loaded and none is needed. The feature is off by default: a consumer
  decoding a SCREEN$ should not acquire a Z80 and a sound chip to do it.
- identify an `.ay` file and report what it says about itself, with no feature
  needed. `probe::identify` returns the new `Format::Ay` from the eight-byte
  `ZXAYEMUL` magic, and `Metadata::Ay` carries the file's author, its misc
  field, and every song's name. Both are ungated because naming a format costs
  nothing a caller has to pay for; only playing it needs the CPU.

### Changed

- **Breaking: `Metadata` has a new `Ay` variant.** `Metadata` is deliberately
  not `#[non_exhaustive]` (see its own doc), so an exhaustive `match` on it in
  a consumer stops compiling until it handles `Metadata::Ay`. Taken knowingly:
  the alternative — marking the enum `#[non_exhaustive]` to avoid this — would
  force every consumer into a wildcard arm forever, which loses the compiler
  error that tells them a new format has arrived. `Format` gained an `Ay`
  variant too, but `Format` is already `#[non_exhaustive]`, so that one breaks
  nothing.

## [0.1.3](https://github.com/play198x/play198x/compare/play198x-core-v0.1.2...play198x-core-v0.1.3) - 2026-08-27

### Fixed

- The `probe` module's documentation claimed Art Studio bitmaps were identified
  with `Confidence::Certain`. The code has always returned `Confidence::Probable`
  for them, so the table on docs.rs contradicted the function it described. The
  table now matches, and states the fact it never did: what divides the certain
  formats from the probable ones is whether a wrong answer can be caught. A magic
  number or a checksum fails to match; a load address and a length do not.

## [0.1.2](https://github.com/play198x/play198x/compare/play198x-core-v0.1.1...play198x-core-v0.1.2) - 2026-08-27

### Added

- open a container from resident bytes, for callers with no filesystem

## [0.1.1](https://github.com/play198x/play198x/compare/play198x-core-v0.1.0...play198x-core-v0.1.1) - 2026-08-27

**Nothing changes for a caller.** This moves
`format198x-commodore-amiga-adf` from 0.2.3 to 0.3.0
([#7](https://github.com/play198x/play198x/pull/7)), which fixes `Disk::verify`
reporting ordinary data disks as corrupt — any disk whose boot-checksum field
is zero, which is what AmigaDOS `Format` leaves until `Install` writes a
bootstrap.

`play198x-core` does not call `verify`, so no behaviour here is affected today.
It is taken deliberately rather than left: the container layer was sitting on a
version that would have misreported an ordinary data disk the moment it started
verifying one, and a minor bump on a `0.x` crate is semver-incompatible in
Cargo, so it would never have arrived on its own.

### Other

- Dependency updated: `format198x-commodore-amiga-adf` 0.2.3 → 0.3.0. Its
  additions — a raw sector layer, high-density floppy support, an exhaustive
  `check` — are unused here.
- High-density images are still refused, but the reason has expired. `open`
  rejects a 1.76 MB image as `UnsupportedContainer`, on the grounds that it is
  real media this crate cannot read; as of this dependency it can. Wiring it up
  is a capability rather than a fix, so it is left for its own change.

## [0.1.0](https://github.com/play198x/play198x/releases/tag/play198x-core-v0.1.0) - 2026-08-26

### Added

- report what an interface shows about a work
- measure how long a module lasts by playing it silently
- run ProTracker's effects from its three dispatch tables
- play a module's samples at the right pitch and the right tempo
- decode Spectrum, C64 and Amiga images to RGBA
- identify a format from its bytes, and say how sure it is
- read Amiga disk images, decrunching PowerPacked entries in passing
- open plain files and ZIP archives as one kind of container
- scaffold the play198x-core library and its release pipeline

### Fixed

- swing tremolo the full depth ProTracker gives it
- report Art Studio as probable, because nothing downstream can catch a miss
- bound what opening a container allocates, and stop calling a refusal damage

### Other

- measure the engine against libxmp on derived measures
- narrow zip to the one deflate backend this crate reads with
