//! SAP files, built from Piotr Fusik's *SAP (Slight Atari Player) file format
//! specification*, with a few hand-assembled 6502 instructions that sound
//! every channel and return.

use crate::Seeds;

fn item(name: &str, bytes: Vec<u8>) -> (String, Vec<u8>) {
    (name.into(), bytes)
}

/// The header's lines, separated by slashes, then code loaded at $2000 with a
/// player at $2040.
fn build(header: &str, init: &[u8], play: &[u8]) -> Vec<u8> {
    let mut bytes = b"SAP\r\nAUTHOR \"Nobody\"\r\nNAME \"Seed\"\r\nDATE \"2026\"\r\n".to_vec();
    for line in header.split('/') {
        bytes.extend_from_slice(line.as_bytes());
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend([0xff, 0xff]);
    for (address, code) in [(0x2000_u16, init), (0x2040, play)] {
        bytes.extend(address.to_le_bytes());
        bytes.extend((address + code.len() as u16 - 1).to_le_bytes());
        bytes.extend_from_slice(code);
    }
    bytes
}

/// LDA #value; STA $D2xx for each pair, then RTS.
fn writes(pairs: &[(u8, u8)]) -> Vec<u8> {
    let mut code = Vec::new();
    for &(register, value) in pairs {
        code.extend([0xa9, value, 0x8d, register, 0xd2]);
    }
    code.push(0x60);
    code
}

/// Writes the `sap-parse` and `sap-play` seeds and returns every file.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let init = writes(&[
        (0x00, 71),
        (0x01, 0xa8),
        (0x02, 40),
        (0x03, 0x88),
        (0x04, 33),
        (0x05, 0xc8),
        (0x16, 9),
        (0x17, 0x28),
    ]);
    let play = writes(&[(0x08, 0x51), (0x01, 0xa4)]);
    // LDX #0; LDY #0; JMP to itself, which never returns.
    let running = [0xa2, 0x00, 0xa0, 0x00, 0x4c, 0x04, 0x20];
    // The composer's player is three jumps: here, all to $2040.
    let composer = [0x4c, 0x40, 0x20, 0x4c, 0x40, 0x20, 0x4c, 0x40, 0x20];
    // STA $D40A; LDA $D40B; LDA $D20A; RTS.
    let waits = [0x8d, 0x0a, 0xd4, 0xad, 0x0b, 0xd4, 0xad, 0x0a, 0xd2, 0x60];
    let called =
        |lines: &str| format!("{lines}SONGS 3/TYPE B/INIT 2000/PLAYER 2040/TIME 00:05.5 LOOP");
    let playable = vec![
        item("sap-called", build(&called(""), &init, &play)),
        item("sap-stereo", build(&called("STEREO/NTSC/"), &init, &play)),
        item("sap-fast", build(&called("FASTPLAY 1/"), &init, &play)),
        item(
            "sap-ends",
            build("TYPE B/INIT 2000/PLAYER 2040/TIME 00:00.05", &init, &play),
        ),
        item(
            "sap-composer",
            build("TYPE C/PLAYER 2000/MUSIC 3000", &composer, &play),
        ),
        item(
            "sap-digital",
            build("TYPE D/INIT 2000/PLAYER 2040", &running, &play),
        ),
        item("sap-softsynth", build("TYPE S/INIT 2000", &running, &play)),
        item("sap-waits", build(&called(""), &waits, &waits)),
        // An opcode that stops the processor, once playing.
        item("sap-stops", build(&called(""), &init, &[0x02])),
        // Neither routine ever returns.
        item("sap-never-returns", build(&called(""), &running, &running)),
    ];
    seeds.target(
        "sap-parse",
        |bytes| play198x_core::player::sap::format::parse(bytes).is_ok(),
        &playable,
    );

    // `sap-play` reads a song and a sample-rate choice ahead of the file.
    let mut play = Vec::new();
    for (index, (name, bytes)) in playable.iter().enumerate() {
        let mut input = vec![0, (index % 4) as u8];
        input.extend_from_slice(bytes);
        play.push(item(name, input));
    }
    for rate in 4..10u8 {
        let mut input = vec![2, rate];
        input.extend_from_slice(&playable[0].1);
        play.push(item(&format!("sap-rate-choice-{rate}"), input));
    }
    seeds.target(
        "sap-play",
        |input| {
            play198x_core::player::sap::SapPlayer::new(&input[2..], usize::from(input[0]), 8_000)
                .is_ok()
        },
        &play,
    );
    playable
}
