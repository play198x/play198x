# @play198x/web

Decode retro computer image files, play Amiga animations and play tracker music,
in the browser or in a build step. WebAssembly, no dependencies, nothing uploaded anywhere.

This is the browser build of [`play198x-core`](https://crates.io/crates/play198x-core),
the library behind [Play198x](https://github.com/play198x/play198x) — a media
player for vintage formats.

## What it reads

| Format | Machine |
|---|---|
| SCREEN$ (`.scr`) | ZX Spectrum |
| ZXAY/EMUL (`.ay`) | ZX Spectrum 128K |
| PSID (`.sid`, callable and ROM-free) | Commodore 64 |
| NSF (`.nsf`, without extra sound chips) | Nintendo Entertainment System |
| GBS (`.gbs`) | Nintendo Game Boy and Game Boy Color |
| SAP (`.sap`) | Atari 400, 800, XL and XE |
| SPC (`.spc`) | Super Nintendo Entertainment System |
| YM (`.ym`: YM2, YM3, YM5 and YM6) | Atari ST, mostly |
| Koala Painter | Commodore 64 |
| Advanced Art Studio | Commodore 64 |
| ILBM / IFF, including HAM and Extra Half-Brite | Commodore Amiga |
| DEGAS and DEGAS Elite (`.pi1` to `.pc3`) | Atari ST |
| NEOchrome (`.neo`) | Atari ST |
| ANIM / IFF animation (operation 5, the Deluxe Paint method) | Commodore Amiga |
| ProTracker module (`.mod`) | Commodore Amiga |

Files may be plain, inside a ZIP or LHA archive, or inside an Amiga ADF disk image — PowerPacked
entries are decrunched in passing.

## Use

```js
import init, { probe, decode_image } from '@play198x/web';

await init();

const bytes = new Uint8Array(await file.arrayBuffer());
const found = probe(bytes);
if (!found) throw new Error('not a format this recognises');

const image = decode_image(bytes, found.format);
found.free();

const canvas = document.querySelector('canvas');
canvas.width = image.width;
canvas.height = image.height;
canvas.getContext('2d').putImageData(
  new ImageData(new Uint8ClampedArray(image.rgba), image.width, image.height),
  0, 0,
);
image.free();
```

`free()` isn't cleanup you can skip. Every object this package hands back —
`Probed`, `DecodedImage`, `ImageMeta`, `ModuleMeta`, `AyMeta`, `Container`,
`Player`, `Animation` — holds
`wasm-bindgen`-managed memory on the wasm side, and JavaScript's garbage
collector cannot see it: it only knows about the small JS object wrapping a
pointer, not what that pointer holds in linear memory. Call `free()` once you
are done with a value, or that memory sits until the page unloads.

### Metadata, not a reimplementation of it

`DecodedImage.metadata(source)` reports the same facts a file browser or a
thumbnail strip wants — format, dimensions, palette — plus the `source` string
you pass it, for display. Read it from here rather than re-deriving a label,
a dimensions string, or swatches from `width`/`height`/`format`/`palette`
yourselves: this is the one place that logic is allowed to live, and a second
copy can only drift from it.

```js
const image = decode_image(bytes, found.format);
const meta = image.metadata(file.name);

console.log(meta.format, `${meta.width}×${meta.height}`, meta.source);
meta.free();
image.free();
```

### Opening archives and disk images

A visitor drops a ZIP, an LHA archive or an Amiga ADF disk image, not a single file. `Container`
opens it once and keeps it open, so clicking through several entries — a music
disk's tunes — never re-sends or re-parses the whole archive per click:

```js
import init, { Container } from '@play198x/web';

await init();

const bytes = new Uint8Array(await file.arrayBuffer());
const container = new Container(bytes, file.name);

for (let i = 0; i < container.entry_count; i++) {
  console.log(container.entry_path(i), container.entry_len(i));
}

const moduleBytes = container.read('mod.title_tune');
container.free();
```

A plain file — not an archive, not an ADF — is a `Container` of exactly one entry,
named by `file.name`. `entry_path`/`entry_len` return `undefined` past the last
index, and `read` throws when no entry answers to the name given.

Call `free()` on it the same as any other value from this package — and mean
it here especially: a `Container` is sized for up to 64 MiB, and a visitor
opening several archives in a session (the music-disk case above) leaks one
whole archive's worth of wasm memory per `Container` left unfreed.

**Check `file.size` before this.** `Container`'s constructor takes ownership of
the bytes you hand it, so it cannot undo an oversized `Uint8Array` your own code
already allocated to build them. Refuse a huge `File` before reading it, rather
than after.

### Playing audio

`Player` wraps a decoded ProTracker module, ZX Spectrum `.ay` tune, callable PSID tune,
NES `.nsf`, Game Boy `.gbs`, Atari 8-bit `.sap`, SNES `.spc` or Atari ST `.ym` tune behind one transport. It is built for an `AudioWorkletProcessor`: construct it
once inside the worklet, then call `render` from `process()` — called roughly
every 2.7 ms at 48 kHz, 128 frames (`Player.renderQuantum()`) at a time.

The constructor's `song` argument selects an `.ay`, PSID, NSF, GBS or SAP subtune; SPC and YM tunes and modules
ignore it.
Use `ayMeta(bytes)` before constructing the player to read the tune's author,
notes, song count, song names, and each song's declared play and fade lengths.
Choosing another `.ay` song constructs a new player because each song is a
separate Z80 entry point, not a seek position.

**`render` takes no buffer and returns no samples.** A version that did —
`render(outputBuffer)` — reads as allocation-free in Rust, but the JS glue
`wasm-bindgen` generates for a mutable array parameter mallocs a scratch
buffer, copies your array in, calls the wasm function, copies the result back
out, and frees the buffer: a malloc, two copies and a free, every single
call, on the audio-rendering thread — the exact failure the engine's
allocation-free design exists to prevent, reintroduced one layer up. Instead,
`Player` owns its output buffers itself. `render()` fills them in
place; you read them through a `Float32Array` **view** over wasm memory, built
once and reused, so nothing crosses the JS↔wasm boundary on a steady-state
call but a frame count in and a frame count out — no allocation, no copy:

```js
import init, { Player, ayMeta, wasmMemory } from '@play198x/web';

await init();

const bytes = new Uint8Array(await file.arrayBuffer());
const meta = ayMeta(bytes); // only for .ay; use moduleMeta for a module
console.log(meta.author, meta.songCount(), meta.songName(0));
meta.free();

const player = new Player(bytes, 0, sampleRate);
const quantum = Player.renderQuantum(); // 128

// Build once. See "Views detach when memory grows" below for when you
// must not just hold onto these forever.
let memory = wasmMemory();
let left = new Float32Array(memory.buffer, player.leftPtr, quantum);
let right = new Float32Array(memory.buffer, player.rightPtr, quantum);

// Inside AudioWorkletProcessor.process(inputs, outputs):
if (left.buffer !== wasmMemory().buffer) {
  // Rare: some allocation elsewhere in this wasm instance grew memory
  // and detached the old view. Rebuild both before using them.
  memory = wasmMemory();
  left = new Float32Array(memory.buffer, player.leftPtr, quantum);
  right = new Float32Array(memory.buffer, player.rightPtr, quantum);
}
const rendered = player.render(quantum);
outputs[0][0].set(left.subarray(0, rendered));
outputs[0][1].set(right.subarray(0, rendered));

// Later, from the main thread via a message to the worklet:
player.setPlaying(false); // pauses; render keeps filling with silence
if (player.positionKind() === 'module') {
  player.seekOrder(4); // modules only; returns false for .ay
  player.seek(30_000); // milliseconds; also modules only
  console.log(player.order, player.pattern, player.row, player.tick);
} else {
  console.log(player.song, player.frame); // frame-driven .ay position
}

player.setMuted(1, true); // the second voice
console.log(player.elapsedMs, player.finished);

player.free();
```

To draw what each voice is doing, read `player.voicesPtr` the same way as
`leftPtr`: it holds `renderQuantum()` samples for each of `voiceCount` voices,
one voice after another, from the last `render`. `voiceNote(n)` and
`voiceSample(n)` say what a voice is playing, and `modulePatterns(bytes)` gives
a module's patterns for drawing as a tracker does.

`render` always fills a full quantum, playing or paused — a paused player
writes silence rather than fewer frames than it was asked for, because a
starved Web Audio callback clicks. Pause and resume hold the song's position
and its clock, so resuming continues the row it stopped in. Its return value
is the frame count actually written (`min(frames, renderQuantum())` — a
request past the quantum clips rather than growing the buffers); a worklet
that always asks for exactly the quantum can ignore it, but read it if you
ever call `render` with anything else.

`left`/`right` are one frame per element, not interleaved — that is what a
Web Audio output channel wants directly, with no reshaping on your side.

#### Views detach when memory grows

A `Float32Array` built over `memory.buffer` **detaches** the moment this wasm
instance's linear memory grows, because the runtime hands the module a new,
larger `ArrayBuffer` rather than resizing the old one in place. Per the
`ArrayBuffer` spec, a detached buffer's `byteLength` drops to `0`, and every
view over it inherits that: `left.length` and `right.length` both become `0`
too, silently, with no exception. That does not mean "reads of zero forever"
— it means `left.subarray(0, rendered)` yields an *empty* view, and
`outputs[0][0].set(...)` with an empty source writes nothing at all to the
worklet's output. Web Audio pre-zeroes every render quantum's output buffers
before calling `process()`, so a `set()` that silently writes nothing leaves
those pre-zeroed buffers exactly as they were — the audible result is
silence, not garbage, but it is still wrong output from a caller's
perspective that thinks it just wrote real samples. `Player`'s own
buffers never cause this (`render` never reallocates them), but *another*
allocation in the same wasm instance can: decoding bytes for a second
`Player` in the same worklet, for one. `wasm-bindgen` cannot stop
memory from growing, so neither can this package — the fix is the reference
check in the example above: compare `view.buffer` against a fresh
`wasmMemory().buffer`, and rebuild the view when they differ. That comparison
costs nothing (it is not an allocation, just a reference test) and is cheap
enough to run on every `render` call.

### Moving a picture's colours

Some still pictures move: a Spectrum screen can flash, and an Amiga picture can
cycle parts of its palette. `Motion.open(bytes, format)` returns `undefined` for
one that doesn't. Drive it as you would an animation:

```js
const motion = Motion.open(bytes, 'ilbm');
if (motion?.tick(elapsedMs)) draw(motion.rgba);
```

`kind` is `flash` or `cycle`. Start `flash` by itself, unless the visitor asks
for reduced motion. Put `cycle` behind a button: many Amiga pictures have it
switched on without meaning to move.

### Playing an animation

`probe` names an Amiga ANIM `anim`. `decode_image` refuses one; open it as an
`Animation` instead. It opens paused, on its first frame, and your code drives
the clock: pass the milliseconds since the last call to `tick`, and redraw when
it returns `true`.

```js
import init, { probe, Animation, wasmMemory } from '@play198x/web';

await init();

const bytes = new Uint8Array(await file.arrayBuffer());
if (bytes.length > Animation.maxInputBytes()) throw new Error('too large');
if (probe(bytes)?.format !== 'anim') throw new Error('not an animation');

const anim = new Animation(bytes);
const canvas = document.querySelector('canvas');
canvas.width = anim.width;
canvas.height = anim.height;
const context = canvas.getContext('2d');

let image;
function draw() {
  if (!image || image.data.buffer !== wasmMemory().buffer) {
    const view = new Uint8ClampedArray(wasmMemory().buffer, anim.rgbaPtr(), anim.rgbaLen());
    image = new ImageData(view, anim.width, anim.height);
  }
  context.putImageData(image, 0, 0);
}

const loop = true;
let last = performance.now();
let held = 0; // ms the frame on screen has been shown
function frame(now) {
  const elapsed = now - last;
  last = now;
  if (anim.tick(elapsed)) {
    draw();
    held = 0;
  } else {
    held += elapsed;
  }
  // Playback stops on the last frame; hold it for its own time, then loop.
  if (loop && anim.atEnd && held >= (anim.frameJiffies * 1000) / 60) {
    anim.restart();
    draw();
    anim.setPlaying(true);
    held = 0;
  }
  requestAnimationFrame(frame);
}

draw();
anim.setPlaying(true);
requestAnimationFrame(frame);
```

- **Check the size first.** `maxInputBytes()` is 16 MiB. The constructor checks
  it too, but by then wasm-bindgen has already copied the bytes into wasm
  memory. At that size, plus the decoder's 8 MiB working set at its largest
  frame, an animation holds about 24 MiB.
- **The frame never moves.** `rgbaPtr()` points at a buffer the animation
  refills in place, so one `ImageData` over a view of it serves every frame,
  with no copy or allocation per frame. Like `Player`'s views, it detaches if
  wasm memory grows; the `buffer` check above rebuilds it. `anim.rgba` copies
  the frame out instead, if you'd rather not hold a view.
- **No seeking.** The decoder keeps two frame buffers, not the whole
  animation, so the way back is `restart()`. Whether to loop is your call: the
  file doesn't say, so stop or restart when `atEnd`.
- **Some files don't set their own speed.** When `speedSet` is false, every
  frame's timing is 0 and it plays at 60 frames a second. On the original
  disks the speed was given on the player's command line, so offer a control:
  `setForcedJiffies(n)` holds every frame for `n` sixtieths of a second, and
  `setForcedJiffies(0)` goes back to the file's timing.

### Two things worth knowing

**`confidence` is not decoration.** `probe` returns `certain` or `probable`. A
ZX Spectrum SCREEN$ has no magic number — its length, exactly 6912 bytes, is the
entire signal — so it is always `probable`. If you render a `probable` result
without saying so, a file that happens to be 6912 bytes renders as garbage with
nothing to tell anyone.

**Mode pixels are not display pixels.** `pixel_aspect_w` and `pixel_aspect_h`
describe the shape of one pixel against the machine's own square one. A C64
multicolour bitmap is 160×200 mode pixels at 2:1 — draw it 160 wide and you have
halved it. Set the canvas buffer from `width`/`height` and its CSS size from the
aspect.

## Licence

GPL-2.0-or-later.
