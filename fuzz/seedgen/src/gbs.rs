//! GBS files, built from the header layout in Scott Worley's *GBS File
//! Specification* 1.02, with a few hand-assembled Game Boy instructions that
//! sound every channel and return.

use crate::Seeds;

const LOAD: u16 = 0x3f00;
/// Where the play routine starts, past the longest init routine here.
const PLAY: usize = 0x80;

fn item(name: &str, bytes: Vec<u8>) -> (String, Vec<u8>) {
    (name.into(), bytes)
}

/// LD A,value; LDH (register),A for each pair, then RET.
fn writes(pairs: &[(u8, u8)]) -> Vec<u8> {
    let mut code = Vec::new();
    for &(register, value) in pairs {
        code.extend([0x3e, value, 0xe0, register]);
    }
    code.push(0xc9);
    code
}

fn build(init: &[u8], play: &[u8], len: usize) -> Vec<u8> {
    let mut bytes = b"GBS\x01\x03\x02".to_vec();
    for address in [LOAD, LOAD, LOAD + PLAY as u16, 0xfffe] {
        bytes.extend(address.to_le_bytes());
    }
    bytes.extend([0, 0]);
    for text in ["Seed", "?", "2026 Nobody"] {
        let mut field = text.as_bytes().to_vec();
        field.resize(32, 0);
        bytes.extend(field);
    }
    let mut body = init.to_vec();
    body.resize(PLAY, 0);
    body.extend(play);
    body.resize(len.max(body.len()), 0xc9);
    bytes.extend(body);
    bytes
}

/// The same tune, with its timer set.
fn timed(mut bytes: Vec<u8>, modulo: u8, control: u8) -> Vec<u8> {
    bytes[0x0e] = modulo;
    bytes[0x0f] = control;
    bytes
}

/// Writes the `gbs-parse` and `gbs-play` seeds and returns every file.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let init = writes(&[
        (0x25, 0xff),
        (0x10, 0x16),
        (0x12, 0xf3),
        (0x13, 0xd6),
        (0x14, 0x86),
        (0x17, 0xf0),
        (0x19, 0x87),
        (0x1a, 0x80),
        (0x1c, 0x20),
        (0x1e, 0x86),
        (0x21, 0xf1),
        (0x22, 0x44),
        (0x23, 0x80),
    ]);
    let play = writes(&[(0x11, 0x40), (0x14, 0x86), (0x07, 0x05)]);
    let plain = build(&init, &play, 0x200);
    // LD A,2; LD ($2000),A; LD A,($4000); LDH ($12),A; RST 8; RET.
    let banking = [
        0x3e, 2, 0xea, 0x00, 0x20, 0xfa, 0x00, 0x40, 0xe0, 0x12, 0xcf, 0xc9,
    ];
    let playable = vec![
        item("gbs-screen", plain.clone()),
        item("gbs-timer", timed(plain.clone(), 0xc0, 0x04)),
        item("gbs-double-speed", timed(plain.clone(), 0xc0, 0x86)),
        item("gbs-own-handlers", timed(plain.clone(), 0, 0x44)),
        item("gbs-fastest", timed(plain, 0xff, 0x85)),
        item("gbs-banked", build(&init, &banking, 0x8100)),
        // JR to itself, from both routines.
        item("gbs-never-returns", build(&[0x18, 0xfe], &[0x18, 0xfe], 0)),
        item("gbs-waits", build(&[0x76], &[0x76, 0x00, 0xc9], 0)),
        // An opcode that locks the processor up, once playing.
        item("gbs-stops", build(&[0xc9], &[0xd3], 0)),
    ];
    seeds.target(
        "gbs-parse",
        |bytes| play198x_core::player::gbs::format::parse(bytes).is_ok(),
        &playable,
    );

    // `gbs-play` reads a song and a sample-rate choice ahead of the file.
    let mut play = Vec::new();
    for (index, (name, bytes)) in playable.iter().enumerate() {
        let mut input = vec![(index % 3) as u8, (index % 4) as u8];
        input.extend_from_slice(bytes);
        play.push(item(name, input));
    }
    for rate in 4..10u8 {
        let mut input = vec![0, rate];
        input.extend_from_slice(&playable[0].1);
        play.push(item(&format!("gbs-rate-choice-{rate}"), input));
    }
    seeds.target(
        "gbs-play",
        |input| {
            play198x_core::player::gbs::GbsPlayer::new(&input[2..], usize::from(input[0]), 8_000)
                .is_ok()
        },
        &play,
    );
    playable
}
