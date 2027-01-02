# The differential harness

`differential.rs` measures this engine against **libxmp**, an independent
ProTracker implementation nobody here wrote.

Every other test in this crate checks the engine against itself: arithmetic it
believes, verified by tests its author wrote. That catches mistakes, but it
cannot catch a *shared* misreading of the replayer. libxmp read the same
assembly independently, so where it agrees the reading is probably right, and
where it disagrees one of the two has something to learn.

## Running it

The harness is `#[ignore]`d, so it stays off the default run:

```sh
cargo test -p play198x-core --test differential -- --ignored --nocapture
```

It shells out to the `xmp` CLI (`brew install xmp`); set `XMP` to point at a
different binary. **When the tool is missing the harness panics rather than
returning.** A test that quietly returns looks identical to one that ran and
passed, and it is `#[ignore]`d precisely so that asking for it produces an
answer. There is no libxmp FFI dependency and no new crate — the harness runs
the binary and reads the WAV it writes.

`--nocapture` is worth passing: every measure prints with both players' readings
and the gap between them, which carries more than the assertion does.

## What it compares

Sample-exact comparison is **not achievable**, and pretending otherwise would
waste the harness. Different interpolation and different mixing make the
waveforms legitimately differ. So each comparison is of a derived measure:

| Measure | How | Fixture |
|---|---|---|
| Carrier pitch | per waveform cycle, from positive-going zero crossings | held C-2, no effect |
| Note onset | first frame past a tenth of the render's own peak | held C-2; `900`/`904` |
| Vibrato rate | Schmitt trigger over the pitch track | `4AF`, `45F` |
| Vibrato depth | period spread across the pitch track | `4AF`, `45F` |
| Portamento rate | median carrier per row span, back-converted to periods | `204` |
| Volume-slide rate | peak envelope per row, as a fraction of full scale | `A01` |
| Tremolo rate | Schmitt trigger over the envelope | `7A4` from volume 32 |
| Tremolo depth | envelope spread | `7A4` from volume 32 |
| Envelope shape | Pearson correlation over the 10 ms peak envelope | `A01`, `7A4` |

Fixtures are the synthetic single-effect modules the effect tests already use —
one held note, one effect, generated in code. **No media file is committed.**
Real music confounds these measurements: an attempt on 2026-08-25 measured a
real module's vibrato and got the *row* rate instead, because at speed 5 the
0.100 s row period dominated the envelope.

The measurement helpers are the ones the engine tests built (`tests/common`):
the pitch tracker that refuses a window under 100 ms, and the Schmitt trigger
that replaced a mean-crossing count which read 9.28 Hz for a 6.51 Hz vibrato.
They encode measurement mistakes this project actually made; a second set would
repeat them.

## What it deliberately does not compare

- **Sample values.** See above. Nothing here asserts on a waveform.
- **Absolute levels.** Mixer gain is an arbitrary constant on both sides. Every
  amplitude measure is a ratio, a fraction of the player's own full scale, or a
  correlation.
- **Stereo placement.** xmp is asked for mono and the result is duplicated
  across both channels, so its default pan separation never enters a number.
  Our hard panning is pinned by `engine.rs` instead.
- **Interpolation quality.** xmp is put in `nearest` mode to match this engine.
  Against its default spline the harness would be measuring the interpolator.
- **Anything past the first pattern.** Every fixture is one pattern of one
  effect. Sequencing is `engine.rs`'s and `duration.rs`'s business.

## Thresholds

Each tolerance was set **after** running the harness, from the agreement
actually observed, with the observed figure in a comment beside it. A threshold
chosen before measuring either passes everything or fails everything, and in
both cases says nothing.

Measured 2026-08-26 against xmp 4.3.1 linking libxmp 4.7.2, at 44.1 kHz:

| Measure | ours | libxmp | delta |
|---|---|---|---|
| Carrier pitch | 259.4118 Hz | 259.4118 Hz | +0.00% |
| Note onset, `904` | 0.0000 ms | 0.0000 ms | 0.0000 ms |
| Note onset, `900` | 123.5828 ms | 123.5147 ms | −0.068 ms |
| Envelope ripple, held note | 0.0000% | 0.0000% | +0.00% |
| Vibrato rate, `4AF` | 6.5065 Hz | 6.4874 Hz | −0.29% |
| Vibrato rate, `45F` | 3.2571 Hz | 3.2461 Hz | −0.34% |
| Vibrato depth, `4AF` | 28.904 periods | 27.647 periods | −4.35% |
| Portamento slide, `204` | 20.1071 per/row | 20.1071 per/row | +0.00% |
| Volume slide, `A01` | 0.0781 of full/row | 0.0781 of full/row | +0.00% |
| Volume-slide envelope | — | — | r = 1.0000 |
| Tremolo rate, `7A4` | 6.4865 Hz | 6.4854 Hz | −0.02% |
| Tremolo depth, `7A4` | 0.4688 of level | 0.4688 of level | +0.00% |
| Tremolo envelope | — | — | r = 0.9133 |

The carrier reads 259.4118 Hz in both against a replayer-derived 258.9730,
because a cycle of 170.29 frames at 44.1 kHz can only be counted as 170. Both
players quantise it identically, which is the point: the 0.17% is the frame
grid, not a disagreement.

## The one disagreement this harness found, and how it closed

### Tremolo depth — libxmp was right, and ProTracker's own source says why

**Closed 2026-08-26.** This section used to record an open difference. It is
settled, against this engine, and the engine has been changed.

**What the harness measured.** With `7A4` from a stored volume of 32, this
engine swung the volume by ±7 (0.2188 of the level) where libxmp swung it by
±15 (0.4688) — a ratio of 2.14. libopenmpt 0.8.9 agreed with libxmp, at 0.4351
on the same fixture. Rate (−0.02%), waveform and phase all matched; only the
scale differed. Two independent mature players agreeing against us was the
signal to go and find a better source, not to widen a tolerance.

**Why we had it wrong.** The engine was built from
`protracker-23b-playroutine.asm`, Frank Wille's Protracker V2.3B Playroutine
v6.3, which computes the tremolo table offset at line 2202 as

```
	; calculate tremolo table offset: 64 * amplitude + (pos & 63)
.4:	lsl.w	#6,d2
	moveq	#63,d0
	and.b	n_tremolopos(a2),d0
	add.w	d0,d2
```

and reads it out of `mt_VibratoSineTable` at line 2226 — the *same* table, at
the *same* offset formula, that `mt_vibrato` uses at lines 2127 and 2151. There
is only one such table in the file, so in that replayer tremolo and vibrato have
identical depth. The engine faithfully implemented what the file said.

**What settled it.** ProTracker's own source was acquired:
`protracker-23f-replay-cia.s`, Olav Sørensen's disassembly and re-source of
ProTracker 2.3D (BSD-3-Clause), published as the 8bitbubsy/pt23f repository on
GitHub.
It runs the identical multiply in both effects and shifts the product by one bit
less for tremolo:

| | |
|---|---|
| `mt_vib_set` | `MULU.W D0,D2` then `LSR.W #7,D2` |
| `mt_tre_set` | `MULU.W D0,D2` then `LSR.W #6,D2` |

One bit is exactly the factor of two. Wille's table-driven rewrite folds both
effects onto the one precomputed table and normalises the asymmetry away, which
makes it the better reading of *the algorithm* and the wrong authority for
*ProTracker's behaviour*. Tremolo is twice as deep as vibrato, and only
ProTracker's own source says so.

**What changed.** `effects.rs` divides the tremolo product by 64 and the vibrato
product by 128, with the citation at the tremolo site so the next reader does not
"fix" it back to match the rest of the engine's source. The harness now asserts
*agreement* on depth within 2% — measured at +0.00%, both players reading 0.4688
of the level — instead of asserting the 2.14x gap. The unit tests moved with it:
`tremolo_swings_the_volume_around_the_stored_one` uses amplitude 7 so the swing
keeps headroom and measures depth alone, and `tremolo_clamps_the_volume_at_both_ends`
is new, because doubling the swing put `mt_Tremolo3`'s `0..=64` clamp within
reach of a fixture where it never was before.

**The lesson, since the method generalises.** Two independent implementations
agreeing against a single source is a reason to go and find a better source.
The harness recorded the gap as an assertion rather than tolerating it, which is
what kept it findable until the source turned up.

### Not a difference: the vibrato rate

The reference document's *"⚠ The community spec is wrong about the vibrato
rate"* section records a measurement table in which libxmp 4.7.2 plays `4AF` at
6.20 Hz and libopenmpt 0.8.9 at 8.85 Hz against a replayer-derived 6.51 Hz, and
concludes that "two mature players disagree here".

**That table does not reproduce.** On the same fixture on 2026-08-26:

| player | `4AF` | `45F` |
|---|---|---|
| replayer-derived formula | 6.5104 Hz | 3.2552 Hz |
| this engine | 6.5065 Hz | 3.2571 Hz |
| libxmp 4.7.2 (via xmp 4.3.1) | 6.4874 Hz | 3.2461 Hz |
| libopenmpt 0.8.9 (via openmpt123) | 6.5069 Hz | 3.2571 Hz |

All four agree within 0.4%, and none is anywhere near the community
specification's 7.8125 Hz. libxmp gives the same figure in every player mode
(`auto`, `mod`, `protracker`, `noisetracker`), so the mode is not the
explanation either.

The reference's conclusion — that the replayer is the authority and the
community formula is 20% wrong — still holds and this harness confirms it. Only
the two measured columns are wrong, and both look like artefacts of the
measurement bugs this project has since fixed in its own helpers: an unbiased
span (libxmp's 6.20 ≈ counting over the whole buffer rather than between
triggers) and a Schmitt trigger (libopenmpt's 8.85 ≈ the 9.28 Hz a mean-crossing
count reports for this exact fixture).

The libopenmpt figures above are a one-off cross-check, not part of the harness,
which is scoped to libxmp. To reproduce:

```sh
openmpt123 --quiet --no-progress --samplerate 44100 --channels 1 --render fixture.mod
```

# Game Boy tunes against gbsplay

`src/player/gbs/differential.rs` compares our GBS player with **gbsplay**, an
older one by other people. It sits beside the player, and not here, because it
needs the log of sound chip writes that the library only keeps for its own
tests.

## Running it

Build gbsplay 0.0.104 from its source, with nothing that can reach a speaker:

```sh
CC=clang ./configure --disable-i18n --disable-zlib --disable-hardening --without-test
make gbsplay
GBSPLAY=/path/to/gbsplay PLAY198X_GBS=/path/to/gbs cargo test --release -p play198x-core --features gbs --lib differential -- --ignored --nocapture
```

`configure --help` lists the `--disable` option for each sound output; the test
only uses `iodumper` and `stdout`. Like the libxmp harness, this is `#[ignore]`d
and panics if the player or the folder is missing. No tune is in the repository.

## What it compares

It plays 20 seconds of each tune's first song in both.

| Measure | Tolerance | Why |
|---|---|---|
| Sound chip writes, in order | the same | both run the same code |
| When each write happens, less the usual gap between the players | 64 clocks | 15 microseconds, which is less than a sample; 24 was the most seen |
| The same, for a tune that asks for double speed | 3 ms | gbsplay speeds up the timer but not the processor; 2.5 ms was the most seen |
| Level of each pulse | 0.5 dB | the chip's steps are exact, so only filters differ |
| Level of the wave channel | 1.5 dB | gbsplay keeps bits that the hardware's volume shift drops |
| Level of noise | 2 dB | gbsplay's is 1.1 to 1.2 dB over the theoretical level at high rates |
| Likeness of the pulses and the wave | 0.95 | covers pitch and shape |

Level and likeness are taken over windows of 30 ms, so they follow the envelope
as well, and a channel's result is the middle of its windows. Likeness compares
how each sound matches itself a little later, for every delay up to 400
samples. That ignores where in its cycle a wave starts, which has no right
answer. Noise has no likeness test, as a short window of it is random.

At least 95% of channels must agree. The rest are the differences below.

## Results

Measured 2027-01-02 on 254 files from modland.com, of which 54 use the timer, 54
ask for double speed in their headers, and 82 switch banks.

| Measure | Agree |
|---|---|
| Writes, in order and on time | 244 of 244 compared |
| Pulse 1 | 228 of 234 |
| Pulse 2 | 230 of 234 |
| Wave | 204 of 209 |
| Noise | 183 of 186 |

Ten files had no full comparison. In five the tune asks for a bank that the file
doesn't have, where gbsplay reads ones and a cartridge ignores the number's
upper bits. gbsplay won't play two, and in two more it falls behind, with the
same writes as far as it goes. In the last the tune's own program stops the
processor.

## What it found in ours

- A header with every unused bit of its timer control set, such as `$FC`, was
  taken to ask for double speed. Those bits read as ones on a real machine, so
  such a value is only one that was read back. The tunes played too fast.
- A tune can ask for double speed by writing the same bit in its code. We missed
  that, and played it too slowly.
- The first pulse's shape register didn't start as the machine's start-up code
  leaves it, `$BF`. Tunes that read it back or never set it had the wrong tone.
- Some tunes rest a channel at a frequency far too high to hear. Averaging over
  each sample left an audible whine of it, so the output now has a proper
  low-pass filter.

## Where gbsplay differs, and ours follows the hardware

- It ignores the two overall volumes in `NR50`. The test divides them out of
  ours.
- It ignores a write to a volume register while a note plays, which changes the
  level on a real machine. Two tunes here depend on it.
- It is silent until a tune first writes a pulse's shape. Shape 0 is a real one,
  with one eighth high.
- It writes to wave memory while the channel plays. On the original Game Boy
  that reaches the byte being played, or nothing.

A tune that never fills wave memory plays whatever the machine had there, so the
test leaves the wave channel out for those.

# Atari ST tunes against AtariAudio

`ym_differential.rs` compares our YM player with **AtariAudio** 1.31, by Arnaud
Carré, who also designed the YM format. Its sound chip levels are measured from a
real Atari ST.

## Running it

Build its `AtariAudio2Wav` example from https://github.com/arnaud-carre/AtariAudio,
in `example/AtariAudio2Wav`. It only ever writes a file:

```sh
clang++ -std=c++20 -O2 -w -DNDEBUG -o AtariAudio2Wav ../../src/*.cpp ../../src/external/*.cpp ../../src/external/Musashi/*.cpp AtariAudio2Wav.cpp wavwriter.cpp
ATARIAUDIO2WAV=/path/to/AtariAudio2Wav PLAY198X_YM=/path/to/ym cargo test --release -p play198x-core --features ym --test ym_differential -- --ignored --nocapture
```

It is `#[ignore]`d, and panics if the player or the folder is missing. No tune
is in the repository.

## What it compares

A YM file is a list of register values, one set a frame, so there are no writes
to compare: both players get them from the file. The test takes the first 1,500
frames, silences two voices in the file itself, and plays that in both. It then
looks at windows of about 60 ms, sorted by what the voice does in them.

| Measure | Tolerance | Why |
|---|---|---|
| Level | 1.5 dB | less than the 2 to 4 dB between two volumes, once the usual gap at each volume is taken away |
| Likeness, except for noise | 0.9 | covers pitch and shape, as in the Game Boy test; a short window of noise is random |
| Level of an envelope fast enough to be a note | 4 dB | see below |
| Likeness of such an envelope | 0.7 | see below |

A voice's result is the middle of its windows, and at least 95% of voices must
agree.

The chip has 32 envelope levels, by its data sheet. AtariAudio's table has the
16 that were measured for fixed volumes, and uses each for two steps. Worked out
from both tables, that makes a triangle 1 to 4 dB louder and as little as 0.75
alike, for the periods that tunes use.

A SID voice, and a voice with a fast envelope, is compared without its own tone.
The two sounds are almost the same pitch, so how they add up depends on where
each started. The file doesn't say, and on a real machine it varies.

Both sounds first lose what is below 300 Hz. A voice only goes up from silence,
so each change of volume moves its middle, and the two players settle from that
in different ways.

## Results

Measured 2027-01-02 on 259 files from modland.com: every YM2 and YM3 file there,
every one with drums or special effects, and 150 others.

| Voice | Agree |
|---|---|
| Tone | 533 of 541 |
| Noise | 277 of 277 |
| Fast envelope | 99 of 99 |
| SID voice | 62 of 62 |
| Digital drum | 11 of 11 |

## What it found in ours

- A drum in a YM2 file is only a number, because the sound was in the original
  player. We played the voice's own tone through it, at a volume taken from that
  number. AtariAudio has its own recordings of those drums. We don't, so ours is
  now silent there.
- A tone period of 0 or 1 is 125 kHz, which tunes use as a rest. Averaging over
  each sample left a whine of it, at 19 kHz for a 48 kHz output and 7 kHz for
  44.1 kHz. The output now has a proper low-pass filter.

## Differences that are not faults

- A voice with a tone period of 0 is left out. AtariAudio holds it high, and its
  noise with it, as most programs that do this are playing samples. Ours
  switches at 125 kHz, which is half as loud. MAME does too, and cites the data
  sheet of Yamaha's related YM2203, where 0 is the same as 1.
- The sine wave effect in a few YM6 files is left out. The file doesn't hold the
  wave, and neither player has it.
- The sync buzzer isn't covered. No file here runs one.

## A difference that is ours

Our sound chip is the `emu198x-gi-ay-3-8910` crate, 0.6.6. When a period
changes, it waits for the old one to end, where AtariAudio's counters count up
and go by the new one at once. It also leaves the first step of an envelope at
once, where AtariAudio holds it for a full period. So a low note can start up to
16 ms late, and a slow fade is up to 1.5 dB quieter.

With a copy of the crate changed to count up, 540 of the 541 plain tones agree.

# Other test files

| File | Pins |
|---|---|
| `container.rs`, `container_adf.rs` | opening plain files, ZIPs, ADFs; PP20 decrunching |
| `probe.rs` | format identification and its confidence |
| `decode_images.rs`, `decode_module.rs` | Format198x dispatch and palette conversion |
| `engine.rs` | timing, Paula rates, panning, seeking, hostile input |
| `effects.rs` | the three effect dispatch tables, one effect at a time |
| `engine_allocations.rs` | `render` allocates nothing |
| `duration.rs` | silent playthrough and loop detection |
| `metadata.rs` | what an interface shows about a work |
| `gbs_player.rs`, `gbs_corpus.rs` | Game Boy tunes, and a sweep over a folder of real ones |
| `ym_player.rs`, `ym_corpus.rs` | Atari ST tunes, and a sweep over a folder of real ones |
| `public_api.rs` | the error type's distinctions |
| `common/mod.rs` | synthetic fixtures and the shared measurement helpers |
