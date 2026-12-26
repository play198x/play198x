//! NSF files, built from the header layout in Kevin Horton's *NES Music Format
//! Spec* 1.61, with a few hand-assembled 6502 instructions that sound every
//! channel and return.

use crate::Seeds;

const LOAD: u16 = 0x8000;
/// Where the play routine starts, past the longest init routine here.
const PLAY: usize = 0x80;

fn item(name: &str, bytes: Vec<u8>) -> (String, Vec<u8>) {
    (name.into(), bytes)
}

/// LDA #value; STA address, for each pair, then RTS.
fn writes(pairs: &[(u16, u8)]) -> Vec<u8> {
    let mut code = Vec::new();
    for &(address, value) in pairs {
        let [low, high] = address.to_le_bytes();
        code.extend([0xa9, value, 0x8d, low, high]);
    }
    code.push(0x60);
    code
}

fn build(init: &[u8], play: &[u8], len: usize) -> Vec<u8> {
    let mut bytes = b"NESM\x1a\x01\x03\x02".to_vec();
    for address in [LOAD, LOAD, LOAD + PLAY as u16] {
        bytes.extend(address.to_le_bytes());
    }
    for text in ["Seed", "<?>", "2026 Nobody"] {
        let mut field = text.as_bytes().to_vec();
        field.resize(32, 0);
        bytes.extend(field);
    }
    bytes.extend(16_666u16.to_le_bytes());
    bytes.extend([0; 8]);
    bytes.extend(19_997u16.to_le_bytes());
    bytes.extend([0; 6]);
    let mut body = init.to_vec();
    body.resize(PLAY, 0);
    body.extend(play);
    body.resize(len.max(body.len()), 0xa5);
    bytes.extend(body);
    bytes
}

fn with(mut bytes: Vec<u8>, changes: &[(usize, u8)]) -> Vec<u8> {
    for &(at, value) in changes {
        bytes[at] = value;
    }
    bytes
}

/// Writes the `nsf-parse` and `nsf-play` seeds and returns every file.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let init = writes(&[
        (0x4000, 0xbf),
        (0x4002, 0xfd),
        (0x4003, 0x00),
        (0x4004, 0x7f),
        (0x4005, 0x8a),
        (0x4006, 0x7e),
        (0x4007, 0x00),
        (0x4008, 0xff),
        (0x400a, 0xfd),
        (0x400b, 0x00),
        (0x400c, 0x3f),
        (0x400e, 0x05),
        (0x400f, 0x00),
    ]);
    let play = writes(&[(0x4010, 0x4f), (0x4012, 0), (0x4013, 1), (0x4015, 0x1f)]);
    let plain = build(&init, &play, 0x4100);
    let banked = build(&init, &writes(&[(0x5fff, 2), (0x5ff9, 3)]), 0x4000);

    let playable = vec![
        item("nsf-ntsc", plain.clone()),
        item("nsf-pal", with(plain.clone(), &[(0x7a, 1)])),
        item("nsf-either", with(plain.clone(), &[(0x7a, 2)])),
        item(
            "nsf-no-period",
            with(plain.clone(), &[(0x6e, 0), (0x6f, 0)]),
        ),
        item("nsf-fastest", with(plain.clone(), &[(0x6e, 1), (0x6f, 0)])),
        item(
            "nsf-slowest",
            with(plain.clone(), &[(0x6e, 255), (0x6f, 255)]),
        ),
        item(
            "nsf-nsf2-length",
            with(plain.clone(), &[(5, 2), (0x7e, 0x40)]),
        ),
        item(
            "nsf-banked",
            with(banked, &[(0x71, 1), (0x72, 2), (0x77, 3)]),
        ),
        // JMP to itself, from both routines.
        item(
            "nsf-never-returns",
            build(&[0x4c, 0x00, 0x80], &[0x4c, 0x80, 0x80], 0),
        ),
        // An instruction that stops the processor, once playing.
        item("nsf-stops", build(&[0x60], &[0x02], 0)),
    ];
    let mut files = playable.clone();
    files.push(item("nsf-extra-chips", with(plain, &[(0x7b, 0x3f)])));
    seeds.target(
        "nsf-parse",
        |bytes| play198x_core::player::nsf::format::parse(bytes).is_ok(),
        &files,
    );

    // `nsf-play` reads a song and a sample-rate choice ahead of the file.
    let mut play = Vec::new();
    for (index, (name, bytes)) in playable.iter().enumerate() {
        let mut input = vec![(index % 3) as u8, (index % 4) as u8];
        input.extend_from_slice(bytes);
        play.push(item(name, input));
    }
    for rate in 4..10u8 {
        let mut input = vec![0, rate];
        input.extend_from_slice(&playable[0].1);
        play.push(item(&format!("nsf-rate-choice-{rate}"), input));
    }
    seeds.target(
        "nsf-play",
        |input| {
            play198x_core::player::nsf::NsfPlayer::new(&input[2..], usize::from(input[0]), 8_000)
                .is_ok()
        },
        &play,
    );
    files
}
