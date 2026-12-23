//! Amiga IFF ANIM: a bounded slice of operation 5.
//!
//! The contract is `docs/specs/2026-08-31-amiga-anim.md` in `play198x/docs`,
//! as amended with the measured cohort on 2026-11-30. In short:
//!
//! - **Accepted:** an outer `FORM ANIM` whose first child is a complete
//!   `FORM ILBM`, followed by `FORM ILBM` delta frames carrying `ANHD` and
//!   `DLTA`, all operation 5 (byte vertical delta), default interleave and
//!   store, at fixed geometry and display mode, with optional palette changes.
//! - **Uninitialised headers:** a frame whose `ANHD` pad bytes are not all
//!   zero was written from a header nobody cleared, so its `interleave` and
//!   `bits` fields are ignored and it is read as operation 5 store. SPARTA's
//!   ShowANIM 4.2 and FFmpeg both play such files that way.
//! - **Refused, by name:** any other operation; a non-default interleave or
//!   non-zero `bits` in a frame whose pad bytes are zero; a change of
//!   geometry or display mode; embedded audio; any nested `FORM` that is not
//!   an `ILBM`; more than [`MAX_PIXELS`] pixels; and malformed structure.
//!
//! # Decoding
//!
//! Operation 5 applies each delta to the frame two back, so two planar
//! buffers alternate. Both start as the initial frame. Each delta patches the
//! buffer not on screen, which is then shown, and the two swap. No other
//! frame is kept, so [`Animation::restart`] decodes the initial frame again
//! and [`Animation::show`] replays from there to go back.
//!
//! Each `DLTA` starts with sixteen big-endian pointers, offsets from the
//! start of the chunk; the first `n_planes` locate each plane's data, and a
//! zero pointer leaves that plane unchanged. An empty `DLTA` changes nothing:
//! palette-cycling animations use one beside each frame's new `CMAP`. A plane's data is one op list per
//! byte column, left to right, each walking down the column from the top: a
//! count of ops, then per op either `0, count, value` (write `value` into
//! `count` rows), `1..=0x7F` (skip that many rows) or `0x80 | count` followed
//! by `count` bytes written one per row.
//!
//! [`Animation::open`] walks the whole file and applies every delta once
//! before handing anything back, so damage anywhere is refused when the file
//! is opened rather than discovered partway through playback.
//!
//! # Timing
//!
//! A delta frame's `reltime` is the time in jiffies (1/60 s) between showing
//! the previous frame and showing this one. So the frame on screen is held
//! for the next frame's `reltime`, and the last frame for the final interval.
//! A `reltime` of 0 among others is one jiffy, the next vertical blank.
//!
//! Deluxe Paint works differently. It writes 1 as every `reltime`, whatever
//! the speed, and keeps the real one as frames a second in the fifth byte of
//! a `DPAN` chunk in the initial frame. Commodore's published `DPAN` layout
//! calls that byte unused, but later software names it `fps`, and 584 of the
//! 664 measured files with a `DPAN` set it. [`Animation::rate`] reports it,
//! and it replaces every `reltime`.
//!
//! When every `reltime` is 0, or there is a `DPAN` with no rate, the file does
//! not say how fast it plays: on the measured disks the speed came from the
//! player's command line. [`AnimationInfo::speed_set`] is then false, frames
//! last [`DEFAULT_JIFFIES`], and a caller can force another duration with
//! [`Animation::set_forced_jiffies`].

use std::num::{NonZeroU8, NonZeroU32};
use std::ops::Range;
use std::time::Duration;

use format198x_commodore_amiga_ilbm::{self as ilbm, Planar};

use crate::decode::{amiga_pixel_aspect, amiga_rgba};
use crate::{Error, probe::Format};

/// The most pixels an animation may have. Two planar buffers, a chunky
/// frame and an RGBA frame at this size and eight planes take 7 MiB, and
/// [`Animation::restart`] holds one more planar frame (1 MiB) while it
/// decodes the initial frame again.
pub const MAX_PIXELS: u32 = 1_048_576;

/// How long a frame lasts when the file does not say: 15 frames a second, the
/// speed the scripts on the measured disks asked their players for most often.
pub const DEFAULT_JIFFIES: u32 = 4;

const FORMAT: Format = Format::Anim;

/// Nanoseconds in a second, for exact jiffy arithmetic: a jiffy is
/// `1_000_000_000 / 60` ns, which is not a whole number, so elapsed time is
/// kept multiplied by 60 instead.
const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// What an animation is, independent of where playback has got to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationInfo {
    /// Width in mode pixels.
    pub width: u32,
    /// Height in mode pixels.
    pub height: u32,
    /// Bitplane count, 1..=8.
    pub n_planes: u8,
    /// Frames, counting the initial frame: one more than the delta count.
    pub frames: usize,
    /// Width : height of one mode pixel, as [`crate::decode::Image`] reports it.
    pub pixel_aspect: (u32, u32),
    /// The CAMG viewmode word of the initial frame.
    pub camg: u32,
    /// Whether the file sets its own speed: false when every delta frame's
    /// `reltime` is 0, or when Deluxe Paint wrote it without a rate. Frames
    /// then last [`DEFAULT_JIFFIES`] unless [`Animation::set_forced_jiffies`]
    /// says otherwise. True for an animation with no deltas.
    pub speed_set: bool,
}

/// One delta frame: where its data sits in the file, and its timing.
#[derive(Debug, Clone)]
struct Delta {
    dlta: Range<usize>,
    cmap: Option<Range<usize>>,
    reltime: u32,
}

/// A playing Amiga ANIM. See the [module documentation](self).
#[derive(Debug, Clone)]
pub struct Animation {
    bytes: Vec<u8>,
    initial: Range<usize>,
    initial_palette: Vec<[u8; 3]>,
    deltas: Vec<Delta>,
    info: AnimationInfo,
    /// `[shown, other]`: the frame on screen, and the one two back.
    buffers: [Planar; 2],
    palette: Vec<[u8; 3]>,
    chunky: Vec<u8>,
    rgba: Vec<u8>,
    index: usize,
    rate: Option<NonZeroU8>,
    forced: Option<NonZeroU32>,
    playing: bool,
    looping: bool,
    /// Time spent on the shown frame, in nanoseconds × 60.
    elapsed: u128,
}

impl Animation {
    /// Open an animation, check it against the accepted cohort, and decode
    /// it once through to the end. The result is paused at frame 0.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] naming [`Format::Anim`] for anything outside the
    /// accepted cohort — the message names the operation, interleave, `bits`
    /// value or feature — and for malformed or truncated structure,
    /// a delta that reaches outside its data or the picture, or a frame
    /// above [`MAX_PIXELS`].
    pub fn open(bytes: Vec<u8>) -> Result<Self, Error> {
        let layout = parse(&bytes)?;
        let first = ilbm::decode_planar(&bytes[layout.initial.clone()])
            .map_err(|err| refuse(format!("initial frame: {err}")))?;
        // `FORM`, its length and `ILBM` come before the first chunk.
        let dpan = chunks(&bytes, layout.initial.start + 12..layout.initial.end)?
            .into_iter()
            .find(|chunk| &chunk.id == b"DPAN")
            .map(|chunk| bytes[chunk.payload].get(4).copied().unwrap_or(0));
        let rate = dpan.and_then(NonZeroU8::new);
        let timed = dpan.is_none() && layout.deltas.iter().any(|delta| delta.reltime != 0);
        let info = AnimationInfo {
            width: u32::from(first.width()),
            height: u32::from(first.height()),
            n_planes: first.n_planes(),
            frames: layout.deltas.len() + 1,
            pixel_aspect: amiga_pixel_aspect(first.camg(), FORMAT)?,
            camg: first.camg(),
            speed_set: layout.deltas.is_empty() || rate.is_some() || timed,
        };
        let initial_palette = first.palette().to_vec();

        // Every delta once, so damage is refused here and not mid-playback.
        // Scoped so the two scratch buffers are freed before the frame
        // buffers and the rendered frame are allocated.
        {
            let mut dry = [first.clone(), first.clone()];
            for (number, delta) in layout.deltas.iter().enumerate() {
                let [_, other] = &mut dry;
                apply(other, &bytes[delta.dlta.clone()])
                    .map_err(|what| refuse(format!("delta frame {}: {what}", number + 1)))?;
                dry.swap(0, 1);
            }
        }

        let mut animation = Self {
            bytes,
            initial: layout.initial,
            initial_palette: initial_palette.clone(),
            deltas: layout.deltas,
            info,
            buffers: [first.clone(), first],
            palette: initial_palette,
            chunky: Vec::new(),
            rgba: Vec::new(),
            index: 0,
            rate,
            forced: None,
            playing: false,
            looping: false,
            elapsed: 0,
        };
        animation.render()?;
        Ok(animation)
    }

    /// What the animation is.
    #[must_use]
    pub fn info(&self) -> &AnimationInfo {
        &self.info
    }

    /// The frame on screen as row-major RGBA8, `width × height × 4` bytes.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The palette the frame on screen is drawn from.
    #[must_use]
    pub fn palette(&self) -> &[[u8; 3]] {
        &self.palette
    }

    /// Which frame is on screen, from 0.
    #[must_use]
    pub fn frame_index(&self) -> usize {
        self.index
    }

    /// Whether the frame on screen is the last.
    #[must_use]
    pub fn at_end(&self) -> bool {
        self.index + 1 >= self.info.frames
    }

    /// The frames a second Deluxe Paint recorded for the whole file, if any.
    #[must_use]
    pub fn rate(&self) -> Option<NonZeroU8> {
        self.rate
    }

    /// How long the frame on screen is held, in jiffies (1/60 s): the forced
    /// duration if one is set, otherwise the file's [`Self::rate`] to the
    /// nearest whole jiffy, otherwise the next frame's `reltime` (the final
    /// interval for the last frame) with 0 read as 1, or [`DEFAULT_JIFFIES`]
    /// if the file sets no speed. [`Self::tick`] keeps to a rate exactly.
    #[must_use]
    pub fn frame_jiffies(&self) -> u32 {
        if let Some(forced) = self.forced {
            return forced.get();
        }
        if let Some(rate) = self.rate {
            let rate = u32::from(rate.get());
            return ((60 + rate / 2) / rate).max(1);
        }
        if !self.info.speed_set {
            return DEFAULT_JIFFIES;
        }
        let next = self
            .deltas
            .get(self.index)
            .or_else(|| self.deltas.last())
            .map_or(1, |delta| delta.reltime);
        next.max(1)
    }

    /// Replace every frame's duration with `jiffies`, or go back to the
    /// file's own timing with `None` — what ShowANIM's `+#` option did.
    pub fn set_forced_jiffies(&mut self, jiffies: Option<NonZeroU32>) {
        self.forced = jiffies;
    }

    /// The forced duration, if one is set.
    #[must_use]
    pub fn forced_jiffies(&self) -> Option<NonZeroU32> {
        self.forced
    }

    /// Start or pause playback. An animation opens paused.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    /// Whether [`Self::tick`] advances frames.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Start again after the last frame, once it has been held for its time,
    /// rather than stopping on it. Off when an animation opens.
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    /// Whether playback starts again after the last frame.
    #[must_use]
    pub fn is_looping(&self) -> bool {
        self.looping
    }

    /// Show frame `frame`, or the last if there are not that many. Going back
    /// applies every delta from the start; nothing between is rendered.
    /// Playing or paused is left as it was.
    ///
    /// # Errors
    ///
    /// As [`Self::advance`].
    pub fn show(&mut self, frame: usize) -> Result<(), Error> {
        let frame = frame.min(self.info.frames - 1);
        if frame < self.index {
            self.rewind()?;
        }
        while self.index < frame && self.step()? {}
        self.elapsed = 0;
        self.render()
    }

    /// Show the next frame. Returns `false`, and changes nothing, on the last
    /// frame: the stream stops there, and looping is the caller's choice,
    /// made with [`Self::restart`].
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] if the frame cannot be rendered — a palette change
    /// that leaves a pixel's index without a colour. Structure and deltas
    /// were checked when the animation was opened.
    pub fn advance(&mut self) -> Result<bool, Error> {
        let stepped = self.step()?;
        if stepped {
            self.render()?;
        }
        Ok(stepped)
    }

    /// [`Self::advance`] without rendering.
    fn step(&mut self) -> Result<bool, Error> {
        let Some(delta) = self.deltas.get(self.index) else {
            return Ok(false);
        };
        let frame = self.index + 1;
        let [_, other] = &mut self.buffers;
        apply(other, &self.bytes[delta.dlta.clone()])
            .map_err(|what| refuse(format!("delta frame {frame}: {what}")))?;
        self.buffers.swap(0, 1);
        if let Some(cmap) = &delta.cmap {
            for (at, rgb) in self.bytes[cmap.clone()]
                .as_chunks::<3>()
                .0
                .iter()
                .enumerate()
            {
                match self.palette.get_mut(at) {
                    Some(entry) => *entry = *rgb,
                    None => self.palette.push(*rgb),
                }
            }
        }
        self.index = frame;
        self.elapsed = 0;
        Ok(true)
    }

    /// Go back to frame 0, decoding the initial frame again. Playing or
    /// paused is left as it was.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] only if the initial frame no longer decodes, which
    /// [`Self::open`] has already ruled out.
    pub fn restart(&mut self) -> Result<(), Error> {
        self.rewind()?;
        self.render()
    }

    /// [`Self::restart`] without rendering.
    fn rewind(&mut self) -> Result<(), Error> {
        let first = ilbm::decode_planar(&self.bytes[self.initial.clone()])
            .map_err(|err| refuse(format!("initial frame: {err}")))?;
        // Copied into the buffers already held rather than replacing them, so
        // restarting holds one extra frame for a moment, not two.
        for buffer in &mut self.buffers {
            for plane in 0..first.n_planes() {
                if let (Some(to), Some(from)) = (buffer.plane_mut(plane), first.plane(plane)) {
                    to.copy_from_slice(from);
                }
            }
        }
        self.palette.clone_from(&self.initial_palette);
        self.index = 0;
        self.elapsed = 0;
        Ok(())
    }

    /// Let `elapsed` pass. While playing, shows every frame that falls due,
    /// and stops playing on the last frame unless looping. Returns whether the frame on
    /// screen changed.
    ///
    /// # Errors
    ///
    /// As [`Self::advance`].
    pub fn tick(&mut self, elapsed: Duration) -> Result<bool, Error> {
        if !self.playing {
            return Ok(false);
        }
        self.elapsed = self
            .elapsed
            .saturating_add(elapsed.as_nanos().saturating_mul(60));
        let mut changed = false;
        loop {
            let end = self.at_end();
            if end && (!self.looping || self.info.frames == 1) {
                self.playing = false;
                self.elapsed = 0;
                return Ok(changed);
            }
            let due = match (self.forced, self.rate) {
                (None, Some(rate)) => 60 * NANOS_PER_SECOND / u128::from(rate.get()),
                _ => u128::from(self.frame_jiffies()) * NANOS_PER_SECOND,
            };
            if self.elapsed < due {
                return Ok(changed);
            }
            let left = self.elapsed - due;
            if end {
                self.restart()?;
            } else {
                self.advance()?;
            }
            self.elapsed = left;
            changed = true;
        }
    }

    fn render(&mut self) -> Result<(), Error> {
        let [shown, _] = &self.buffers;
        shown.write_chunky(&mut self.chunky);
        amiga_rgba(
            &self.chunky,
            usize::from(shown.width()),
            shown.n_planes(),
            &self.palette,
            self.info.camg,
            FORMAT,
            &mut self.rgba,
        )
    }
}

fn refuse(what: impl Into<String>) -> Error {
    Error::Decode {
        format: FORMAT,
        what: what.into(),
    }
}

/// Where the initial frame and each delta sit in the file.
struct Layout {
    initial: Range<usize>,
    deltas: Vec<Delta>,
}

/// One IFF chunk: its ID, its payload's range, and the whole chunk's range.
struct Chunk {
    id: [u8; 4],
    payload: Range<usize>,
    whole: Range<usize>,
}

/// The chunks inside `range` of `bytes`, which must tile it: each a four-byte
/// ID and big-endian length, then the payload, then a pad byte when the
/// length is odd.
fn chunks(bytes: &[u8], range: Range<usize>) -> Result<Vec<Chunk>, Error> {
    let mut found = Vec::new();
    let mut at = range.start;
    while at + 8 <= range.end {
        let id = read_array::<4>(bytes, at).ok_or_else(|| refuse("chunk header truncated"))?;
        let len = read_u32(bytes, at + 4).ok_or_else(|| refuse("chunk header truncated"))?;
        let start = at + 8;
        let end = usize::try_from(len)
            .ok()
            .and_then(|len| start.checked_add(len))
            .filter(|&end| end <= range.end)
            .ok_or_else(|| refuse(format!("{} chunk overruns its parent", name(&id))))?;
        found.push(Chunk {
            id,
            payload: start..end,
            whole: at..end,
        });
        at = end + (end - start) % 2;
    }
    Ok(found)
}

fn parse(bytes: &[u8]) -> Result<Layout, Error> {
    if bytes.get(0..4) != Some(b"FORM") || bytes.get(8..12) != Some(b"ANIM") {
        return Err(refuse("not a FORM ANIM"));
    }
    let size = read_u32(bytes, 4).ok_or_else(|| refuse("FORM header truncated"))?;
    let end = usize::try_from(size)
        .ok()
        .and_then(|size| size.checked_add(8))
        .filter(|&end| end >= 12 && end <= bytes.len())
        .ok_or_else(|| refuse("FORM ANIM truncated"))?;

    let mut initial: Option<(Range<usize>, Vec<u8>, u32)> = None;
    let mut deltas = Vec::new();

    for chunk in chunks(bytes, 12..end)? {
        match &chunk.id {
            b"FORM" => {
                let kind = read_array::<4>(bytes, chunk.payload.start)
                    .filter(|_| chunk.payload.len() >= 4)
                    .ok_or_else(|| refuse("nested FORM has no type"))?;
                match &kind {
                    b"ILBM" => {}
                    b"8SVX" => return Err(refuse("embedded audio (FORM 8SVX) is not supported")),
                    other => {
                        return Err(refuse(format!(
                            "a nested FORM {} is not supported",
                            name(other)
                        )));
                    }
                }
                let frame = chunks(bytes, chunk.payload.start + 4..chunk.payload.end)?;
                match &initial {
                    None => initial = Some(initial_frame(bytes, &frame, chunk.whole)?),
                    Some((_, bmhd, camg)) => {
                        let number = deltas.len() + 1;
                        deltas.push(
                            delta_frame(bytes, &frame, bmhd, *camg)
                                .map_err(|what| refuse(format!("delta frame {number}: {what}")))?,
                        );
                    }
                }
            }
            b"SBDY" => return Err(refuse("embedded audio (SBDY) is not supported")),
            _ => {}
        }
    }

    let (initial, _, _) = initial.ok_or_else(|| refuse("no initial FORM ILBM"))?;
    Ok(Layout { initial, deltas })
}

/// The initial frame: its range, its BMHD geometry bytes and CAMG, after
/// checking the pixel cap before anything is allocated.
fn initial_frame(
    bytes: &[u8],
    frame: &[Chunk],
    whole: Range<usize>,
) -> Result<(Range<usize>, Vec<u8>, u32), Error> {
    // The ILBM decoder takes the last BMHD before BODY and the last CAMG, so
    // the geometry compared against later frames is that one, and every BMHD
    // is held to the pixel limit: checking only the first would let a second,
    // larger one through to the allocation.
    let mut bmhd: Option<&[u8]> = None;
    for chunk in frame {
        if &chunk.id == b"BODY" {
            break;
        }
        if &chunk.id != b"BMHD" {
            continue;
        }
        let payload = bytes
            .get(chunk.payload.clone())
            .filter(|payload| payload.len() >= 10)
            .ok_or_else(|| refuse("initial frame's BMHD is too short"))?;
        let width = u64::from(u16::from_be_bytes([payload[0], payload[1]]));
        let height = u64::from(u16::from_be_bytes([payload[2], payload[3]]));
        let pixels = width * height;
        if pixels > u64::from(MAX_PIXELS) {
            return Err(refuse(format!(
                "{width}x{height} is {pixels} pixels, above the {MAX_PIXELS}-pixel animation limit"
            )));
        }
        bmhd = Some(payload);
    }
    let bmhd = bmhd.ok_or_else(|| refuse("initial frame has no BMHD"))?;
    let camg = frame
        .iter()
        .rev()
        .find(|chunk| &chunk.id == b"CAMG" && chunk.payload.len() >= 4)
        .and_then(|chunk| read_u32(bytes, chunk.payload.start))
        .unwrap_or(0);
    Ok((whole, bmhd[..10].to_vec(), camg))
}

/// A delta frame, checked against the cohort.
fn delta_frame(bytes: &[u8], frame: &[Chunk], bmhd: &[u8], camg: u32) -> Result<Delta, String> {
    let mut anhd = None;
    let mut dlta = None;
    let mut cmap = None;
    for chunk in frame {
        let payload = &bytes[chunk.payload.clone()];
        match &chunk.id {
            b"ANHD" => anhd = Some(payload),
            b"DLTA" => dlta = Some(chunk.payload.clone()),
            b"CMAP" => {
                if !payload.len().is_multiple_of(3) || payload.len() / 3 > 256 {
                    return Err(format!(
                        "a CMAP of {} bytes is not a palette",
                        payload.len()
                    ));
                }
                cmap = Some(chunk.payload.clone());
            }
            b"BMHD" if payload.get(..10) != Some(bmhd) => {
                return Err("the picture's geometry changes, which is not supported".to_owned());
            }
            b"CAMG" if read_u32(payload, 0) != Some(camg) => {
                return Err("the display mode changes, which is not supported".to_owned());
            }
            b"SBDY" => return Err("embedded audio (SBDY) is not supported".to_owned()),
            _ => {}
        }
    }
    let anhd = anhd.ok_or("no ANHD")?;
    let dlta = dlta.ok_or("no DLTA")?;
    if anhd.len() < 24 {
        return Err(format!("an ANHD of {} bytes is too short", anhd.len()));
    }
    let operation = anhd[0];
    if operation != 5 {
        return Err(format!(
            "operation {operation} is not supported; only operation 5 is"
        ));
    }
    // A header nobody cleared fills interleave and bits with junk. Its pad
    // bytes give it away, and then those two fields mean nothing.
    let cleared = anhd[19] == 0 && anhd.get(24..).is_none_or(|pad| pad.iter().all(|&b| b == 0));
    if cleared {
        let interleave = anhd[18];
        if interleave != 0 {
            return Err(format!(
                "interleave {interleave} is not supported; only the default two-frame interleave is"
            ));
        }
        let bits = read_u32(anhd, 20).unwrap_or(0);
        if bits != 0 {
            return Err(format!(
                "bits {bits:#x} are not supported; only store deltas are (XOR and other options are not)"
            ));
        }
    }
    Ok(Delta {
        dlta,
        cmap,
        reltime: read_u32(anhd, 14).unwrap_or(0),
    })
}

/// Apply one operation-5 store delta to `planar`.
fn apply(planar: &mut Planar, dlta: &[u8]) -> Result<(), String> {
    if dlta.is_empty() {
        return Ok(());
    }
    let row_bytes = planar.row_bytes();
    let height = usize::from(planar.height());
    for plane in 0..planar.n_planes() {
        let pointer = read_u32(dlta, usize::from(plane) * 4)
            .ok_or("the DLTA is too short for its plane pointers")?;
        if pointer == 0 {
            continue;
        }
        let mut at = usize::try_from(pointer)
            .ok()
            .filter(|&at| at < dlta.len())
            .ok_or_else(|| format!("plane {plane}'s pointer {pointer} is outside the DLTA"))?;
        let bitplane = planar
            .plane_mut(plane)
            .ok_or_else(|| format!("plane {plane} does not exist"))?;
        let mut next = || {
            let byte = dlta.get(at).copied();
            at += 1;
            byte.ok_or_else(|| format!("plane {plane}'s data runs past the DLTA"))
        };
        for column in 0..row_bytes {
            let mut row = 0usize;
            let mut write = |row: &mut usize, value: u8| -> Result<(), String> {
                let cell = (*row < height)
                    .then(|| bitplane.get_mut(*row * row_bytes + column))
                    .flatten()
                    .ok_or_else(|| {
                        format!("plane {plane} column {column} writes below the picture")
                    })?;
                *cell = value;
                *row += 1;
                Ok(())
            };
            for _ in 0..next()? {
                match next()? {
                    0 => {
                        let count = next()?;
                        let value = next()?;
                        for _ in 0..count {
                            write(&mut row, value)?;
                        }
                    }
                    skip @ 1..=0x7F => row += usize::from(skip),
                    literal => {
                        for _ in 0..literal & 0x7F {
                            let value = next()?;
                            write(&mut row, value)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn read_array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    read_array::<4>(bytes, at).map(u32::from_be_bytes)
}

/// A chunk ID for a message, with anything unprintable shown as `?`.
fn name(id: &[u8; 4]) -> String {
    id.iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}
