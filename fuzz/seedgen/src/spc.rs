//! SPC files, built from *SPC and RSN File Format* (SPC File Format v0.31), with
//! a few hand-assembled SPC700 instructions that keep every voice going.

use crate::Seeds;

/// `code` at $0200, one repeating sample that all eight voices play, and the
/// echo on.
fn build(code: &[u8], tag: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x1_0200];
    bytes[..33].copy_from_slice(b"SNES-SPC700 Sound File Data v0.30");
    bytes[0x21..0x25].copy_from_slice(&[26, 26, 26, 30]);
    bytes[0x26] = 0x02;
    bytes[0x2b] = 0xef;
    bytes[0x2e..0x32].copy_from_slice(b"Seed");
    bytes[0xa9..][..tag.len()].copy_from_slice(tag);
    bytes[0x300..][..code.len()].copy_from_slice(code);
    bytes[0x1100..0x1104].copy_from_slice(&[0x00, 0x11, 0x00, 0x11]);
    bytes[0x1200..0x1209].copy_from_slice(&[0xb3, 0x77, 0x77, 0x77, 0x77, 0x99, 0x99, 0x99, 0x99]);
    let dsp = &mut bytes[0x1_0100..];
    for voice in 0..8 {
        dsp[voice * 16..][..8].copy_from_slice(&[64, 192, 0, 4, 0, 0x8f, 0xe0, 0x7f]);
        dsp[voice * 16 + 15] = 0x10;
    }
    for (register, value) in [
        (0x0c, 0x7f),
        (0x1c, 0x7f),
        (0x2c, 0x40),
        (0x3c, 0x40),
        (0x0d, 0x40),
        (0x2d, 0x02),
        (0x3d, 0x80),
        (0x4d, 0xff),
        (0x4c, 0xff),
        (0x5d, 0x10),
        (0x6d, 0x80),
        (0x7d, 0x01),
    ] {
        dsp[register] = value;
    }
    bytes
}

fn item(name: &str, bytes: Vec<u8>) -> (String, Vec<u8>) {
    (name.into(), bytes)
}

/// Writes the `spc-parse` and `spc-play` seeds and returns every file.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let wait = [0x2f, 0xfe];
    // Timer 0 at 1 kHz; each count, move voice 0's pitch on: MOV $FA,#8;
    // MOV $F1,#1; MOV $F2,#2; loop: MOV A,$FD; BEQ loop; INC $F3; BRA loop.
    let timed = [
        0x8f, 8, 0xfa, 0x8f, 1, 0xf1, 0x8f, 2, 0xf2, 0xe4, 0xfd, 0xf0, 0xfc, 0xab, 0xf3, 0x2f, 0xf8,
    ];
    let mut extended = build(&wait, b"");
    extended.extend_from_slice(b"xid6");
    extended.extend(32_u32.to_le_bytes());
    extended.extend_from_slice(b"\x01\x01\x05\0Tune\0\0\0\0\x14\0\xcb\x07");
    extended.extend_from_slice(b"\x30\x04\x04\0\0\x10\0\0\x33\x04\x04\0\0\x10\0\0");
    let mut rom = build(&wait, b"");
    rom[0x1f1] = 0x80;
    let playable = vec![
        item("spc-timed", build(&timed, b"12010000Nobody")),
        item(
            "spc-binary-tag",
            build(&wait, &[9, 0, 0, 0x10, 0x27, 0, 0, b'N']),
        ),
        item("spc-extended-tag", extended),
        item("spc-rom-on", rom),
        item("spc-stops", build(&[0xff], b"")),
        item("spc-no-extra-ram", build(&wait, b"")[..0x1_0180].to_vec()),
    ];
    seeds.target(
        "spc-parse",
        |bytes| play198x_core::player::spc::format::parse(bytes).is_ok(),
        &playable,
    );

    // `spc-play` reads a sample-rate choice ahead of the file.
    let mut play = Vec::new();
    for rate in 0..10_u8 {
        let (name, bytes) = &playable[usize::from(rate) % playable.len()];
        let mut input = vec![rate];
        input.extend_from_slice(bytes);
        play.push(item(&format!("{name}-rate-{rate}"), input));
    }
    seeds.target(
        "spc-play",
        |input| play198x_core::player::spc::SpcPlayer::new(&input[1..], 8_000).is_ok(),
        &play,
    );
    playable
}
