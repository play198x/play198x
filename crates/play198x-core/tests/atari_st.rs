//! Atari ST pictures, built here byte by byte.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use play198x_core::decode::{self, Image};
use play198x_core::motion::{Motion, MotionKind};
use play198x_core::probe::{Confidence, Format, identify};

fn words(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

/// Register `n` is red level `n`, for the first eight.
fn palette() -> Vec<u16> {
    (0..16).map(|n| (n & 7) << 8).collect()
}

/// A screen whose first 16 pixels are registers 0 to 15 in low resolution, or
/// the first four over and over in medium.
fn screen() -> Vec<u8> {
    let mut screen = words(&[0x5555, 0x3333, 0x0F0F, 0x00FF]);
    screen.resize(32_000, 0);
    screen
}

fn degas(mode: u16, palette: &[u16], cycles: &[u16]) -> Vec<u8> {
    [words(&[mode]), words(palette), screen(), words(cycles)].concat()
}

/// Left ends, right ends, directions and delays, for one cycle and three off.
fn one_cycle(first: u16, last: u16, direction: u16, delay: u16) -> Vec<u16> {
    let four = |value, rest| [value, rest, rest, rest];
    [
        four(first, 0),
        four(last, 0),
        four(direction, 1),
        four(delay, 0),
    ]
    .concat()
}

fn neochrome(mode: u16, range: u16, speed: u16) -> Vec<u8> {
    let mut file = [words(&[0, mode]), words(&palette())].concat();
    file.resize(48, b' ');
    file.extend(words(&[range, speed]));
    file.resize(128, 0);
    file.extend(screen());
    file
}

fn open(bytes: &[u8], format: Format) -> Image {
    decode::image(bytes, format).unwrap()
}

/// The first 16 pixels' reds, as the level that made them.
fn reds(rgba: &[u8]) -> Vec<u8> {
    let level = |red: u8| ((u16::from(red) * 7 + 127) / 255) as u8;
    rgba.chunks(4)
        .take(16)
        .map(|pixel| level(pixel[0]))
        .collect()
}

fn sixtieths(n: u64) -> Duration {
    // A hair late, so that a rounded-down sixtieth still counts.
    Duration::from_nanos(n * 1_000_000_000 / 60 + 1)
}

#[test]
fn both_formats_draw_the_same_picture() {
    for (mode, size, aspect, colours) in [
        (0, (320, 200), (1, 1), 16),
        (1, (640, 200), (1, 2), 4),
        (2, (640, 400), (1, 1), 2),
    ] {
        let one = open(&degas(mode, &palette(), &[]), Format::Degas);
        let other = open(&neochrome(mode, 0, 0), Format::Neochrome);
        assert_eq!((one.width, one.height), size);
        assert_eq!(one.pixel_aspect, aspect);
        assert_eq!(one.palette.len(), colours);
        assert_eq!(one.rgba, other.rgba);
        assert_eq!(one.rgba.len(), size.0 as usize * size.1 as usize * 4);
    }
}

#[test]
fn each_pixel_takes_its_registers_colour() {
    let low = open(&degas(0, &palette(), &[]), Format::Degas);
    let expected: Vec<u8> = (0..8).chain(0..8).collect();
    assert_eq!(reds(&low.rgba), expected);
    let medium = open(&degas(1, &palette(), &[]), Format::Degas);
    assert_eq!(reds(&medium.rgba), [0, 1, 2, 3].repeat(4));
}

#[test]
fn high_resolution_paper_is_white_unless_the_palette_says_black() {
    for (first, paper, ink) in [(0x777, 7, 0), (0, 0, 7)] {
        let mut palette = palette();
        palette[0] = first;
        let picture = open(&degas(2, &palette, &[]), Format::Degas);
        assert_eq!(reds(&picture.rgba), [paper, ink].repeat(8));
    }
}

#[test]
fn neochrome_colours_move_right_at_a_positive_speed() {
    let bytes = neochrome(0, 0x8014, 0x8006);
    let mut motion = Motion::open(&bytes, Format::Neochrome).unwrap().unwrap();
    assert_eq!((motion.kind(), motion.ranges()), (MotionKind::Cycle, 1));
    assert!(!motion.tick(sixtieths(5)).unwrap());
    assert!(motion.tick(sixtieths(1)).unwrap());
    assert_eq!(reds(motion.rgba())[..6], [0, 4, 1, 2, 3, 5]);

    let bytes = neochrome(0, 0x8014, 0x80FA);
    let mut motion = Motion::open(&bytes, Format::Neochrome).unwrap().unwrap();
    assert!(motion.tick(sixtieths(6)).unwrap());
    assert_eq!(reds(motion.rgba())[..6], [0, 2, 3, 4, 1, 5]);
}

#[test]
fn degas_elite_colours_move_at_their_delay() {
    // 128 - 98 is 30 sixtieths.
    let bytes = degas(0, &palette(), &one_cycle(1, 4, 2, 98));
    let mut motion = Motion::open(&bytes, Format::Degas).unwrap().unwrap();
    assert!(!motion.tick(sixtieths(29)).unwrap());
    assert!(motion.tick(sixtieths(1)).unwrap());
    assert_eq!(reds(motion.rgba())[..6], [0, 4, 1, 2, 3, 5]);

    let bytes = degas(0, &palette(), &one_cycle(1, 4, 0, 128));
    let mut motion = Motion::open(&bytes, Format::Degas).unwrap().unwrap();
    assert!(motion.tick(sixtieths(1)).unwrap());
    assert_eq!(reds(motion.rgba())[..6], [0, 2, 3, 4, 1, 5]);
}

#[test]
fn a_picture_with_nothing_to_move_is_still() {
    let still = |bytes: &[u8], format| Motion::open(bytes, format).unwrap().is_none();
    assert!(still(&degas(0, &palette(), &[]), Format::Degas));
    assert!(still(
        &degas(0, &palette(), &one_cycle(1, 4, 1, 98)),
        Format::Degas
    ));
    // What DEGAS Elite saves with a picture nobody set cycling on.
    let defaults = [[0; 4], [1; 4], [0; 4], [0; 4]].concat();
    assert!(still(&degas(0, &palette(), &defaults), Format::Degas));
    // High resolution has no colours to move.
    assert!(still(
        &degas(2, &palette(), &one_cycle(0, 1, 2, 98)),
        Format::Degas
    ));
    // Not marked valid, and valid but standing still.
    assert!(still(&neochrome(0, 0x0014, 0x8006), Format::Neochrome));
    assert!(still(&neochrome(0, 0x8014, 0x8000), Format::Neochrome));
}

#[test]
fn plain_pictures_are_only_probable() {
    let probable = |format| Some((format, Confidence::Probable));
    for mode in 0..3 {
        assert_eq!(
            identify(&neochrome(mode, 0, 0)),
            probable(Format::Neochrome)
        );
        let plain = degas(mode, &palette(), &[]);
        assert_eq!(identify(&plain), probable(Format::Degas));
        assert_eq!(
            identify(&degas(mode, &palette(), &[0; 16])),
            probable(Format::Degas)
        );
    }
    // Padded to a whole number of modem blocks.
    let mut padded = degas(2, &palette(), &[]);
    padded.resize(32_128, 0x1A);
    assert_eq!(identify(&padded), probable(Format::Degas));
    assert_eq!(identify(&degas(3, &palette(), &[])), None);
    assert_eq!(identify(&degas(0, &palette(), &[0; 15])), None);
}

#[test]
fn a_compressed_picture_is_certain_only_if_it_unpacks() {
    let rows = |rows| {
        [
            words(&[0x8000]),
            words(&palette()),
            [217, 0x5A].repeat(rows),
        ]
        .concat()
    };
    let whole = rows(800);
    assert_eq!(identify(&whole), Some((Format::Degas, Confidence::Certain)));
    assert_eq!(open(&whole, Format::Degas).width, 320);
    assert_eq!(identify(&rows(799)), None);
    // Zeros unpack too, a byte at a time, but no picture is that long.
    let mut zeros = rows(0);
    zeros.resize(70_000, 0);
    assert_eq!(identify(&zeros), None);
}

#[test]
fn a_damaged_picture_is_an_error_that_names_its_format() {
    for format in [Format::Degas, Format::Neochrome] {
        let error = decode::image(&[0; 200], format).unwrap_err().to_string();
        assert!(error.contains("cut short"), "{error}");
        assert!(Motion::open(&[0; 200], format).is_err());
    }
}
