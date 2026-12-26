//! YM tunes: every version, with each effect and shape of drum.

use crate::{Seeds, item};

/// A YM5 or YM6 file of four frames, a register at a time.
fn tune(name: &[u8; 4], attributes: u8, rate: u16, drums: &[&[u8]]) -> Vec<u8> {
    let mut file = [&name[..], b"LeOnArD!", &[0, 0, 0, 4, 0, 0, 0, attributes]].concat();
    file.extend([0, drums.len() as u8]);
    file.extend(2_000_000_u32.to_be_bytes());
    file.extend(rate.to_be_bytes());
    file.extend([0, 0, 0, 1, 0, 0]);
    for drum in drums {
        file.extend((drum.len() as u32).to_be_bytes());
        file.extend(*drum);
    }
    file.extend(b"Title\0Author\0Comment\0");
    for register in 0..16 {
        // The codes in registers 1 and 3 give every kind of YM6 effect.
        file.extend(match register {
            1 => [0x10, 0x50, 0x90, 0xD0],
            3 => [0x20, 0x60, 0xA0, 0xE0],
            6 | 8 => [0x20, 0x40, 0x80, 0xE0],
            7 => [0x38; 4],
            9 | 10 => [0, 15, 16, 0],
            13 => [0xFF, 10, 0xFF, 14],
            14 | 15 => [1, 28, 77, 255],
            _ => [register as u8 * 9; 4],
        });
    }
    file
}

/// Writes the `ym-play` seeds and returns every file.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let dump = |name: &[u8; 4], end: &[u8]| {
        let registers = (0..56_u8).map(|at| at.wrapping_mul(37));
        name.iter()
            .copied()
            .chain(registers)
            .chain(end.iter().copied())
            .collect::<Vec<_>>()
    };
    let drums: [&[u8]; 2] = [&[0, 128, 255, 128], &[]];
    let playable = vec![
        item("ym2", dump(b"YM2!", &[])),
        item("ym3", dump(b"YM3!", &[])),
        item("ym3b", dump(b"YM3b", &[1, 0, 0, 0])),
        item("ym5", tune(b"YM5!", 1, 50, &drums)),
        item("ym6", tune(b"YM6!", 1, 50, &drums)),
        item("ym6-signed-drums", tune(b"YM6!", 3, 300, &drums)),
        item("ym6-level-drums", tune(b"YM6!", 5, 70, &drums)),
    ];
    let mut play = Vec::new();
    for (index, (name, bytes)) in playable.iter().enumerate() {
        let mut input = vec![(index * 7) as u8, index as u8];
        input.extend_from_slice(bytes);
        play.push(item(name, input));
    }
    seeds.target(
        "ym-play",
        |input| play198x_core::player::ym::YmPlayer::new(&input[2..], 8_000).is_ok(),
        &play,
    );
    let mut files = playable;
    files.push(item("ym-samples-only", b"MIX1LeOnArD!".to_vec()));
    files
}
