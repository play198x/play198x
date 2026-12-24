//! FLASH and colour cycling, against pictures built here byte by byte.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use play198x_core::decode;
use play198x_core::motion::{Motion, MotionKind};
use play198x_core::probe::Format;

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
    out.extend(body);
    out.resize(out.len() + body.len() % 2, 0);
    out
}

/// Eight pixels, using colour registers 0 to 7 in turn. Register `n` is grey
/// level `n * 16`, so a pixel's red says which register it came from.
fn ilbm(extra: &[Vec<u8>]) -> Vec<u8> {
    let cmap: Vec<u8> = (0..8).flat_map(|n| [n * 16; 3]).collect();
    let mut body = b"ILBM".to_vec();
    body.extend(chunk(
        b"BMHD",
        &[
            0, 8, 0, 1, 0, 0, 0, 0, 3, 0, 0, 0, 0, 0, 10, 11, 1, 64, 0, 200,
        ],
    ));
    body.extend(chunk(b"CMAP", &cmap));
    extra.iter().for_each(|chunk| body.extend(chunk));
    body.extend(chunk(
        b"BODY",
        &[0b0101_0101, 0, 0b0011_0011, 0, 0b0000_1111, 0],
    ));
    chunk(b"FORM", &body)
}

fn crng(rate: i16, flags: u8, low: u8, high: u8) -> Vec<u8> {
    let [a, b] = rate.to_be_bytes();
    chunk(b"CRNG", &[0, 0, a, b, 0, flags, low, high])
}

fn cycling(extra: &[Vec<u8>]) -> Option<Motion> {
    Motion::open(&ilbm(extra), Format::Ilbm).unwrap()
}

/// Which register each pixel's colour first belonged to.
fn shown(motion: &Motion) -> Vec<u8> {
    motion.rgba().chunks(4).map(|pixel| pixel[0] / 16).collect()
}

/// Just over `n` sixtieths of a second, since one is not a whole nanosecond.
fn jiffies(n: u64) -> Duration {
    Duration::from_nanos(n * 1_000_000_000 / 60 + 1)
}

#[test]
fn a_flashing_cell_swaps_ink_and_paper_every_sixteen_frames() {
    // White ink on blue; the first cell flashes.
    let mut screen = vec![0xF0; 6_144];
    screen.extend([0b0000_1111; 768]);
    let still = Motion::open(&screen, Format::Scr).unwrap();
    assert!(still.is_none());

    screen[6_144] |= 0x80;
    let mut motion = Motion::open(&screen, Format::Scr).unwrap().unwrap();
    assert_eq!((motion.kind(), motion.ranges()), (MotionKind::Flash, 0));
    let first = decode::image(&screen, Format::Scr).unwrap().rgba;
    assert_eq!(motion.rgba(), first);

    assert!(!motion.tick(Duration::from_nanos(319_487_999)).unwrap());
    assert!(motion.tick(Duration::from_nanos(1)).unwrap());
    let swapped = motion.rgba().to_vec();
    assert_eq!(swapped[..16], first[16..32]);
    assert_eq!(swapped[16..32], first[..16]);
    // Only the first eight pixels of the first eight lines may differ.
    for (at, (a, b)) in first.chunks(4).zip(swapped.chunks(4)).enumerate() {
        assert_eq!(a != b, at % 256 < 8 && at / 256 < 8, "pixel {at}");
    }
    assert!(motion.tick(Duration::from_nanos(319_488_000)).unwrap());
    assert_eq!(motion.rgba(), first);

    // Two swaps at once is no change.
    assert!(!motion.tick(Duration::from_nanos(638_976_000)).unwrap());
}

#[test]
fn a_flash_between_two_equal_colours_is_still() {
    let mut screen = vec![0xF0; 6_144];
    screen.extend([0b1000_1001; 768]);
    assert!(Motion::open(&screen, Format::Scr).unwrap().is_none());
}

#[test]
fn colours_move_up_one_register_at_each_step() {
    let mut motion = cycling(&[crng(16_384, 1, 2, 5)]).unwrap();
    assert_eq!((motion.kind(), motion.ranges()), (MotionKind::Cycle, 1));
    assert_eq!(shown(&motion), [0, 1, 2, 3, 4, 5, 6, 7]);
    assert!(!motion.tick(Duration::from_millis(16)).unwrap());
    assert!(motion.tick(Duration::from_millis(1)).unwrap());
    // The colour in the high register has gone round to the low one.
    assert_eq!(shown(&motion), [0, 1, 5, 2, 3, 4, 6, 7]);

    assert!(motion.restart().unwrap());
    assert_eq!(shown(&motion), [0, 1, 2, 3, 4, 5, 6, 7]);
    assert!(!motion.tick(jiffies(4)).unwrap(), "all the way round");
}

#[test]
fn a_range_can_go_backwards_and_at_its_own_speed() {
    let ranges = [crng(8_192, 3, 0, 2), crng(16_384, 1, 4, 7)];
    let mut motion = cycling(&ranges).unwrap();
    assert_eq!(motion.ranges(), 2);
    motion.tick(jiffies(2)).unwrap();
    assert_eq!(shown(&motion), [1, 2, 0, 3, 6, 7, 4, 5]);
}

#[test]
fn graphicraft_gives_the_time_between_steps() {
    let ccrt = |direction: i16, micros: u32| {
        let mut body = direction.to_be_bytes().to_vec();
        body.extend([1, 3, 0, 0, 0, 1]);
        body.extend(micros.to_be_bytes());
        body.extend([0, 0]);
        chunk(b"CCRT", &body)
    };
    let mut motion = cycling(&[ccrt(1, 500_000)]).unwrap();
    assert!(!motion.tick(Duration::from_millis(1_499)).unwrap());
    assert!(motion.tick(Duration::from_millis(1)).unwrap());
    assert_eq!(shown(&motion), [0, 3, 1, 2, 4, 5, 6, 7]);

    let mut back = cycling(&[ccrt(-1, 0)]).unwrap();
    back.tick(Duration::from_secs(1)).unwrap();
    assert_eq!(shown(&back), [0, 2, 3, 1, 4, 5, 6, 7]);
    assert!(cycling(&[ccrt(0, 0)]).is_none());
}

#[test]
fn deluxe_paint_iv_mixes_registers_in_any_order_with_colours() {
    // The manual's example: [1] [3] [8] [2], with 7 for its 8.
    let registers = [0, 1, 1, 3, 2, 7, 3, 2];
    let mut body = vec![0, 3, 0x40, 0, 0, 1, 0, 4];
    body.extend(registers);
    let mut motion = cycling(&[chunk(b"DRNG", &body)]).unwrap();
    motion.tick(jiffies(1)).unwrap();
    assert_eq!(shown(&motion), [0, 2, 7, 1, 4, 5, 6, 3]);

    // And its other: [1] [orange] [blue] [purple], here greys 10, 11 and 12.
    let mut body = vec![0, 3, 0x40, 0, 0, 1, 3, 1];
    for (cell, grey) in [(1, 160), (2, 176), (3, 192)] {
        body.extend([cell, grey, grey, grey]);
    }
    body.extend([0, 1]);
    let mut motion = cycling(&[chunk(b"DRNG", &body)]).unwrap();
    let seen: Vec<_> = (0..5)
        .map(|_| {
            let now = shown(&motion)[1];
            motion.tick(jiffies(1)).unwrap();
            now
        })
        .collect();
    assert_eq!(seen, [1, 12, 11, 10, 1]);
}

#[test]
fn ranges_that_would_change_nothing_are_not_motion() {
    for (why, range) in [
        ("off", crng(16_384, 0, 2, 5)),
        ("no speed", crng(0, 1, 2, 5)),
        ("a negative speed", crng(-1, 1, 2, 5)),
        ("the rate that means off", crng(36, 1, 2, 5)),
        ("slower than anyone would see", crng(54, 1, 2, 5)),
        ("one register", crng(16_384, 1, 2, 2)),
        ("upside down", crng(16_384, 1, 5, 2)),
        ("past the palette", crng(16_384, 1, 6, 9)),
        ("cut short", chunk(b"CRNG", &[0, 0, 0x40, 0])),
        (
            "missing cells",
            chunk(b"DRNG", &[0, 3, 0x40, 0, 0, 1, 9, 9]),
        ),
    ] {
        assert!(cycling(&[range]).is_none(), "{why}");
    }
    assert!(cycling(&[crng(55, 1, 2, 5)]).is_some());
    let mut late = ilbm(&[]);
    late.extend(crng(16_384, 1, 2, 5));
    assert!(Motion::open(&late, Format::Ilbm).unwrap().is_none());

    // Registers 8 to 11 exist here, but no pixel uses them.
    let mut cmap: Vec<u8> = (0..12).flat_map(|n| [n * 16; 3]).collect();
    let picture = |cmap: &[u8], range| ilbm(&[chunk(b"CMAP", cmap), range]);
    let unused = picture(&cmap, crng(16_384, 1, 8, 11));
    assert!(Motion::open(&unused, Format::Ilbm).unwrap().is_none());
    // And here 2 to 5 are used, but are all one colour.
    cmap[6..18].fill(9);
    let same = picture(&cmap, crng(16_384, 1, 2, 5));
    assert!(Motion::open(&same, Format::Ilbm).unwrap().is_none());
}

#[test]
fn only_pictures_that_decode_can_move() {
    assert!(Motion::open(b"nothing", Format::Scr).is_err());
    assert!(Motion::open(b"nothing", Format::Ilbm).is_err());
    assert!(Motion::open(b"nothing", Format::Koala).unwrap().is_none());
}
