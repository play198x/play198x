//! Atari ST pictures: DEGAS, DEGAS Elite and NEOchrome.
//!
//! The formats differ only in how a file is laid out, so both become one
//! [`Picture`]. From there `decode` draws it and `motion` cycles it.
//!
//! # Colours
//!
//! A palette word holds three bits each of red, green and blue. The STE added
//! a fourth, worth less than the other three, in bits an ST ignores. Some files
//! hold real STE colours. Others hold whatever an ST's hardware gave when a
//! program read the palette back, junk in every unused bit, and reading that as
//! STE colours turns black backgrounds grey. The top four bits of each word
//! tell them apart, because nothing uses those: the extra bits count only if
//! all 16 words have zeros there.
//!
//! High resolution has no colours. Bit 0 of the first word says whether the
//! paper is white, as on every new desktop, or black.
//!
//! # Cycling
//!
//! Both formats give a run of registers, a direction and a time between steps.
//! DEGAS Elite counts sixtieths of a second. NEOchrome counts screen refreshes,
//! which are taken here as sixtieths too: that is an American ST with a colour
//! monitor, and a European one is a sixth slower.

use crate::{Error, probe::Format};
use format198x_atari_st_degas as degas;
use format198x_atari_st_neochrome as neochrome;

/// A run of registers whose colours move round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cycle {
    pub first: u8,
    pub last: u8,
    /// Towards the first register, not the last.
    pub left: bool,
    /// The time between steps. Never 0.
    pub sixtieths: u8,
}

/// Either format's picture.
pub(crate) struct Picture {
    pub width: u16,
    pub height: u16,
    pub planes: u8,
    /// Width : height of a pixel, against a low-resolution one.
    pub pixel_aspect: (u32, u32),
    /// The register each pixel uses, a line at a time.
    pub pixels: Vec<u8>,
    /// Every register's colour. Medium resolution can use only the first four,
    /// but a cycle can bring in the rest.
    pub palette: Vec<[u8; 3]>,
    /// The cycles that are switched on, and could do something.
    pub cycles: Vec<Cycle>,
}

pub(crate) fn picture(bytes: &[u8], format: Format) -> Result<Picture, Error> {
    let failed = |what: String| Error::Decode { format, what };
    if format == Format::Neochrome {
        let file = neochrome::decode(bytes).map_err(|err| failed(err.to_string()))?;
        let cycle = file.cycle.filter(|cycle| cycle.speed != 0);
        return Ok(build(
            file.resolution.planes(),
            file.pixels(),
            &file.palette,
            cycle.map(|cycle| Cycle {
                first: cycle.first,
                last: cycle.last,
                left: cycle.speed < 0,
                sixtieths: cycle.speed.unsigned_abs(),
            }),
        ));
    }
    let file = degas::decode(bytes).map_err(|err| failed(err.to_string()))?;
    let cycles = file.cycles.into_iter().flatten();
    Ok(build(
        file.resolution.planes(),
        file.pixels(),
        &file.palette,
        cycles
            .filter(|cycle| cycle.direction != degas::Direction::Off)
            .map(|cycle| Cycle {
                first: cycle.first,
                last: cycle.last,
                left: cycle.direction == degas::Direction::Left,
                // The fastest setting gives 0, and nothing beats the display.
                sixtieths: cycle.sixtieths().max(1),
            }),
    ))
}

fn build(
    planes: usize,
    pixels: Vec<u8>,
    words: &[u16; 16],
    cycles: impl IntoIterator<Item = Cycle>,
) -> Picture {
    let (width, height, planes, pixel_aspect) = match planes {
        1 => (640, 400, 1, (1, 1)),
        2 => (640, 200, 2, (1, 2)),
        _ => (320, 200, 4, (1, 1)),
    };
    let mono = planes == 1;
    Picture {
        width,
        height,
        planes,
        pixel_aspect,
        pixels,
        palette: if mono {
            let paper = if words[0] & 1 == 1 { 0xFF } else { 0 };
            vec![[paper; 3], [!paper; 3]]
        } else {
            colours(words)
        },
        cycles: if mono { Vec::new() } else { useful(cycles) },
    }
}

/// The cycles that move something. DEGAS Elite saves four with every picture,
/// and its defaults are four switched-on swaps of the same two registers, which
/// undo each other.
fn useful(cycles: impl IntoIterator<Item = Cycle>) -> Vec<Cycle> {
    let mut kept: Vec<Cycle> = Vec::new();
    for cycle in cycles {
        if cycle.first >= cycle.last {
            continue;
        }
        let swap = cycle.last - cycle.first == 1;
        let undoes = |other: &Cycle| {
            (other.first, other.last, other.sixtieths) == (cycle.first, cycle.last, cycle.sixtieths)
                && (swap || other.left != cycle.left)
        };
        if kept.last().is_some_and(undoes) {
            kept.pop();
        } else {
            kept.push(cycle);
        }
    }
    kept
}

/// The colours in 16 palette words, as red, green and blue.
fn colours(words: &[u16; 16]) -> Vec<[u8; 3]> {
    let clean = words.iter().all(|word| word >> 12 == 0);
    let ste = clean && words.iter().any(|word| word & 0x888 != 0);
    let gun = |word: u16, shift: u16| {
        let nibble = word >> shift & 0xF;
        let level = if ste {
            // The STE's bit is the lowest, though it is stored the highest.
            ((nibble & 7) << 1 | nibble >> 3) * 17
        } else {
            ((nibble & 7) * 255 + 3) / 7
        };
        u8::try_from(level).unwrap_or(u8::MAX)
    };
    words
        .iter()
        .map(|&word| [gun(word, 8), gun(word, 4), gun(word, 0)])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_st_palette_has_eight_levels() {
        let mut words = [0; 16];
        words[1] = 0x777;
        words[2] = 0x120;
        let palette = colours(&words);
        assert_eq!(palette[1], [255; 3]);
        assert_eq!(palette[2], [36, 73, 0]);
    }

    #[test]
    fn an_ste_palette_has_sixteen() {
        let mut words = [0; 16];
        words[1] = 0xFFF;
        // The least that is not black, and the least an ST can show.
        words[2] = 0x810;
        assert_eq!(colours(&words)[1..3], [[255; 3], [17, 34, 0]]);
    }

    #[test]
    fn cycles_that_undo_each_other_are_dropped() {
        let cycle = |first, last, left| Cycle {
            first,
            last,
            left,
            sixtieths: 128,
        };
        assert_eq!(useful([cycle(0, 1, true); 4]), []);
        assert_eq!(useful([cycle(1, 9, true), cycle(1, 9, false)]), []);
        assert_eq!(useful([cycle(1, 9, true); 2]).len(), 2);
        assert_eq!(useful([cycle(0, 0, true), cycle(9, 1, true)]), []);
    }

    #[test]
    fn junk_in_the_unused_bits_is_not_ste_colour() {
        let mut words = [0xF888; 16];
        words[1] = 0x0777;
        assert_eq!(colours(&words)[..2], [[0; 3], [255; 3]]);
    }
}
