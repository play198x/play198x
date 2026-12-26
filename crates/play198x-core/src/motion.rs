//! Pictures that move: FLASH on a Spectrum screen, and colour cycling in an
//! Amiga ILBM.
//!
//! Neither has frames. One picture is drawn again as time passes, with its ink
//! and paper swapped or its palette rotated. [`crate::decode::image`] gives the
//! still picture; [`Motion`] gives the rest, for a caller with a clock.
//!
//! # FLASH
//!
//! Bit 7 of an attribute byte swaps that cell's INK and PAPER every 16 frames.
//! A 48K Spectrum's frame is 69,888 cycles of its 3.5 MHz clock, so that is
//! every 319.488 ms.
//!
//! # Colour cycling
//!
//! Atari ST pictures cycle too: DEGAS Elite and NEOchrome give runs of
//! registers that work like `CRNG`'s. The rest of this is about ILBM.
//!
//! From the ILBM documentation in Commodore's *Amiga ROM Kernel Reference
//! Manual: Devices* (3rd edition). At each step every colour in a range moves
//! to the next register up, and the last goes round to the first.
//!
//! - **`CRNG`**, from Deluxe Paint: a run of registers. A rate of 16384 is 60
//!   steps a second, and slower ones scale down.
//! - **`CCRT`**, from Graphicraft: a run of registers, with the time between
//!   steps in seconds and microseconds.
//! - **`DRNG`**, from Deluxe Paint IV: registers in any order, which may be
//!   mixed with colours that are in no register.
//!
//! A range counts only if stepping it would change the picture: a pixel must
//! use one of its registers, and its colours must not all be the same. One that
//! names a register the file's palette lacks is ignored, and so is one slower
//! than a step every five seconds. The manual warns that one popular paint
//! package leaves the active flag set and writes a rate of 36, a step every 7.6
//! seconds, to mean off. Real pictures hold other rates as low. The manual leaves
//! overlapping ranges undefined; here they apply in file order.
//!
//! A range being switched on does not prove the artist wanted it, since Deluxe
//! Paint writes four with every picture it saves. A caller should offer the
//! motion rather than assume it.

use std::time::Duration;

use crate::anim::MAX_PIXELS;
use crate::decode::{CAMG_EXTRA_HALFBRITE, CAMG_HAM, amiga_rgba, spectrum_screen_at};
use crate::{Error, probe::Format};

/// How long a FLASH cell holds each state: 16 frames of 69,888 cycles at 3.5 MHz.
const FLASH_PERIOD: Duration = Duration::from_nanos(319_488_000);

/// A `CRNG` or `DRNG` rate of this is 60 steps a second.
const SIXTY_STEPS: u128 = 16_384;

const NANOS: u128 = 1_000_000_000;

/// A range slower than this is off.
const SLOWEST_STEP: u128 = 5 * NANOS;

/// What makes a picture move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MotionKind {
    /// Cells of a Spectrum screen swap INK and PAPER.
    Flash,
    /// Ranges of an Amiga picture's palette rotate.
    Cycle,
}

/// A picture that moves, and where it has got to.
#[derive(Debug, Clone)]
pub struct Motion {
    state: State,
    elapsed: Duration,
    rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
enum State {
    Flash {
        /// Whichever of the two pictures is not on show.
        other: Vec<u8>,
        swapped: bool,
    },
    Cycle {
        picture: Canvas,
        ranges: Vec<Range>,
        /// How far each range has rotated, so nothing is redrawn in between.
        steps: Vec<usize>,
    },
}

/// One entry in a cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Register(u8),
    Colour([u8; 3]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Range {
    cells: Vec<Cell>,
    reverse: bool,
    /// Steps per nanosecond, as a fraction.
    steps: u128,
    nanos: u128,
}

/// A picture as registers, to draw again whenever the palette changes.
#[derive(Debug, Clone)]
struct Canvas {
    pixels: Vec<u8>,
    width: usize,
    n_planes: u8,
    palette: Vec<[u8; 3]>,
    /// The Amiga's display mode, or 0 for an ST picture.
    camg: u32,
    format: Format,
}

impl Motion {
    /// The motion in a picture identified as `format`, at its first moment,
    /// which looks as [`crate::decode::image`] draws it. `None` if it is still.
    ///
    /// An ILBM of more than [`MAX_PIXELS`] pixels is treated as still, because
    /// each step draws all of it again.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `bytes` are a picture of a kind that can move,
    /// but do not decode.
    pub fn open(bytes: &[u8], format: Format) -> Result<Option<Self>, Error> {
        match format {
            Format::Scr => flash(bytes),
            Format::Ilbm => cycle_ilbm(bytes),
            Format::Degas | Format::Neochrome => cycle_atari_st(bytes, format),
            _ => Ok(None),
        }
    }

    /// What makes it move.
    #[must_use]
    pub fn kind(&self) -> MotionKind {
        match self.state {
            State::Flash { .. } => MotionKind::Flash,
            State::Cycle { .. } => MotionKind::Cycle,
        }
    }

    /// How many ranges of colours cycle. Zero for FLASH.
    #[must_use]
    pub fn ranges(&self) -> usize {
        match &self.state {
            State::Flash { .. } => 0,
            State::Cycle { ranges, .. } => ranges.len(),
        }
    }

    /// The picture now, laid out as [`crate::decode::Image::rgba`] is.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Lets time pass, and returns whether the picture changed.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] if the picture cannot be drawn, which
    /// [`open`](Self::open) has already ruled out for its first moment.
    pub fn tick(&mut self, elapsed: Duration) -> Result<bool, Error> {
        self.go_to(self.elapsed.saturating_add(elapsed))
    }

    /// Goes back to the first moment, and returns whether the picture changed.
    ///
    /// # Errors
    ///
    /// As [`tick`](Self::tick).
    pub fn restart(&mut self) -> Result<bool, Error> {
        self.go_to(Duration::ZERO)
    }

    fn go_to(&mut self, elapsed: Duration) -> Result<bool, Error> {
        self.elapsed = elapsed;
        match &mut self.state {
            State::Flash { other, swapped } => {
                let now = (elapsed.as_nanos() / FLASH_PERIOD.as_nanos()) % 2 == 1;
                let changed = now != *swapped;
                if changed {
                    std::mem::swap(other, &mut self.rgba);
                    *swapped = now;
                }
                Ok(changed)
            }
            State::Cycle {
                picture,
                ranges,
                steps,
            } => {
                let now: Vec<_> = ranges.iter().map(|range| range.step(elapsed)).collect();
                if now == *steps {
                    return Ok(false);
                }
                let mut palette = picture.palette.clone();
                for (range, step) in ranges.iter().zip(&now) {
                    range.rotate(*step, &mut palette);
                }
                amiga_rgba(
                    &picture.pixels,
                    picture.width,
                    picture.n_planes,
                    &palette,
                    picture.camg,
                    picture.format,
                    &mut self.rgba,
                )?;
                *steps = now;
                Ok(true)
            }
        }
    }
}

fn flash(bytes: &[u8]) -> Result<Option<Motion>, Error> {
    let still = spectrum_screen_at(bytes, false)?;
    let other = spectrum_screen_at(bytes, true)?;
    // A cell can ask to flash between two colours that are the same.
    Ok((still.rgba != other.rgba).then_some(Motion {
        state: State::Flash {
            other: other.rgba,
            swapped: false,
        },
        elapsed: Duration::ZERO,
        rgba: still.rgba,
    }))
}

fn cycle_ilbm(bytes: &[u8]) -> Result<Option<Motion>, Error> {
    let still = crate::decode::image(bytes, Format::Ilbm)?;
    let picture = format198x_commodore_amiga_ilbm::decode(bytes).map_err(|err| Error::Decode {
        format: Format::Ilbm,
        what: err.to_string(),
    })?;
    if still.width.saturating_mul(still.height) > MAX_PIXELS {
        return Ok(None);
    }
    let picture = Canvas {
        width: usize::from(picture.width),
        pixels: picture.pixels,
        n_planes: picture.n_planes,
        palette: picture.palette,
        camg: picture.camg,
        format: Format::Ilbm,
    };
    Ok(cycle(picture, still.rgba, ranges(bytes)))
}

fn cycle_atari_st(bytes: &[u8], format: Format) -> Result<Option<Motion>, Error> {
    let still = crate::decode::image(bytes, format)?;
    let picture = crate::atari_st::picture(bytes, format)?;
    let ranges = picture.cycles.iter().map(|cycle| Range {
        cells: (cycle.first..=cycle.last).map(Cell::Register).collect(),
        reverse: cycle.left,
        steps: 60,
        nanos: u128::from(cycle.sixtieths) * NANOS,
    });
    let ranges = ranges.collect();
    let picture = Canvas {
        width: usize::from(picture.width),
        pixels: picture.pixels,
        n_planes: picture.planes,
        palette: picture.palette,
        camg: 0,
        format,
    };
    Ok(cycle(picture, still.rgba, ranges))
}

/// Cycle `picture`, if any of `ranges` would change it.
fn cycle(picture: Canvas, rgba: Vec<u8>, mut ranges: Vec<Range>) -> Option<Motion> {
    let used = registers_used(&picture);
    ranges.retain(|range| range.steps * SLOWEST_STEP >= range.nanos);
    ranges.retain(|range| range.shows(&picture.palette, &used));
    (!ranges.is_empty()).then(|| Motion {
        state: State::Cycle {
            steps: vec![0; ranges.len()],
            picture,
            ranges,
        },
        elapsed: Duration::ZERO,
        rgba,
    })
}

/// Which colour registers the picture's pixels take a colour from.
fn registers_used(picture: &Canvas) -> [bool; 256] {
    let mut used = [false; 256];
    let ham = picture.camg & CAMG_HAM != 0;
    let half_brite = picture.camg & CAMG_EXTRA_HALFBRITE != 0;
    // A hold-and-modify line starts from register 0.
    used[0] = ham;
    for &pixel in &picture.pixels {
        let register = match pixel {
            _ if ham && pixel & 0x30 != 0 => continue,
            _ if ham => pixel & 0x0F,
            _ if half_brite => pixel & 0x1F,
            _ => pixel,
        };
        used[usize::from(register)] = true;
    }
    used
}

impl Range {
    /// Whether stepping this range would change a picture with this palette
    /// and these registers in use.
    fn shows(&self, palette: &[[u8; 3]], used: &[bool; 256]) -> bool {
        let Some(colours) = self.colours(palette) else {
            return false;
        };
        colours.windows(2).any(|pair| pair[0] != pair[1])
            && self.cells.iter().any(
                |cell| matches!(cell, Cell::Register(register) if used[usize::from(*register)]),
            )
    }

    /// The colours in the cycle, in order, or `None` if a register is missing.
    fn colours(&self, palette: &[[u8; 3]]) -> Option<Vec<[u8; 3]>> {
        self.cells
            .iter()
            .map(|cell| match cell {
                Cell::Register(register) => palette.get(usize::from(*register)).copied(),
                Cell::Colour(colour) => Some(*colour),
            })
            .collect()
    }

    /// How many places the colours have moved up after `elapsed`.
    fn step(&self, elapsed: Duration) -> usize {
        let steps = elapsed.as_nanos().saturating_mul(self.steps) / self.nanos;
        let length = self.cells.len();
        // Less than `length`, which is at most 512.
        let step = usize::try_from(steps % length as u128).unwrap_or(0);
        if self.reverse {
            (length - step) % length
        } else {
            step
        }
    }

    fn rotate(&self, step: usize, palette: &mut [[u8; 3]]) {
        let Some(mut colours) = self.colours(palette) else {
            return;
        };
        colours.rotate_right(step);
        for (cell, colour) in self.cells.iter().zip(colours) {
            if let Cell::Register(register) = cell
                && let Some(entry) = palette.get_mut(usize::from(*register))
            {
                *entry = colour;
            }
        }
    }
}

/// The ranges that are switched on, from the chunks before the `BODY`. The
/// decoder has already accepted the file, so a chunk that makes no sense here
/// is skipped rather than refused.
fn ranges(bytes: &[u8]) -> Vec<Range> {
    let mut found = Vec::new();
    let mut rest = bytes.get(12..).unwrap_or_default();
    while let Some((id, after)) = rest.split_first_chunk::<4>() {
        let Some((length, after)) = after.split_first_chunk::<4>() else {
            break;
        };
        let length = u32::from_be_bytes(*length) as usize;
        let Some(chunk) = after.get(..length) else {
            break;
        };
        found.extend(match id {
            b"CRNG" => crng(chunk),
            b"CCRT" => ccrt(chunk),
            b"DRNG" => drng(chunk),
            b"BODY" => break,
            _ => None,
        });
        rest = after.get(length + length % 2..).unwrap_or_default();
    }
    found
}

const ACTIVE: u8 = 1;
const REVERSE: u8 = 2;

fn crng(chunk: &[u8]) -> Option<Range> {
    let &[_, _, rate_high, rate_low, _, flags, low, high] = chunk.first_chunk::<8>()?;
    at_rate(
        i16::from_be_bytes([rate_high, rate_low]),
        flags,
        run(low, high),
    )
}

fn drng(chunk: &[u8]) -> Option<Range> {
    let (header, rest) = chunk.split_first_chunk::<8>()?;
    let &[_, _, rate_high, rate_low, _, flags, colours, registers] = header;
    let (colours, rest) = rest.split_at_checked(usize::from(colours) * 4)?;
    let registers = rest.get(..usize::from(registers) * 2)?;

    let mut cells: Vec<_> = (colours.as_chunks::<4>().0.iter())
        .map(|&[cell, r, g, b]| (cell, Cell::Colour([r, g, b])))
        .chain(
            (registers.as_chunks::<2>().0.iter())
                .map(|&[cell, register]| (cell, Cell::Register(register))),
        )
        .collect();
    cells.sort_by_key(|&(place, _)| place);
    let cells = cells.into_iter().map(|(_, cell)| cell).collect();
    at_rate(i16::from_be_bytes([rate_high, rate_low]), flags, cells)
}

fn at_rate(rate: i16, flags: u8, cells: Vec<Cell>) -> Option<Range> {
    let rate = u128::try_from(rate).ok().filter(|&rate| rate > 0)?;
    (flags & ACTIVE != 0 && cells.len() > 1).then_some(Range {
        cells,
        reverse: flags & REVERSE != 0,
        steps: rate * 60,
        nanos: SIXTY_STEPS * NANOS,
    })
}

fn ccrt(chunk: &[u8]) -> Option<Range> {
    let (direction, rest) = chunk.split_first_chunk::<2>()?;
    let (&[low, high], rest) = rest.split_first_chunk::<2>()?;
    let (seconds, rest) = rest.split_first_chunk::<4>()?;
    let micros = rest.first_chunk::<4>()?;
    let direction = i16::from_be_bytes(*direction);
    let nanos = u128::from(u32::from_be_bytes(*seconds)) * NANOS
        + u128::from(u32::from_be_bytes(*micros)) * 1_000;
    let cells = run(low, high);
    (direction != 0 && nanos > 0 && cells.len() > 1).then_some(Range {
        cells,
        reverse: direction < 0,
        steps: 1,
        nanos,
    })
}

fn run(low: u8, high: u8) -> Vec<Cell> {
    (low..=high).map(Cell::Register).collect()
}
