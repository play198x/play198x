//! ZXAYEMUL `.ay` files, built from the format's published layout (Sergey
//! Bulba's specification), around a few hand-assembled Z80 routines that
//! program the AY, read it back, click the beeper and page memory, so the
//! player's CPU, chip and host all run.
//!
//! Every pointer in the format is big-endian, signed and relative to its own
//! position.

use crate::{Seeds, item};

/// Init: keep the subtune the format left in A, then enable the AY's three
/// tone channels through the 128K's register-select and data ports.
const INIT: &[u8] = &[
    0x32, 0x01, 0x90, // LD (0x9001),A
    0x01, 0xFD, 0xFF, // LD BC,0xFFFD
    0x3E, 0x07, // LD A,7
    0xED, 0x79, // OUT (C),A    select the mixer
    0x06, 0xBF, // LD B,0xBF
    0x3E, 0x38, // LD A,0x38
    0xED, 0x79, // OUT (C),A    tone on, noise off
    0xC9, // RET
];

/// Interrupt: step channel A's pitch, read a register back, set its volume
/// and toggle the beeper.
const PLAY: &[u8] = &[
    0x01, 0xFD, 0xFF, // LD BC,0xFFFD
    0xAF, // XOR A
    0xED, 0x79, // OUT (C),A    select register 0
    0x3A, 0x00, 0x90, // LD A,(0x9000)
    0x3C, // INC A
    0x32, 0x00, 0x90, // LD (0x9000),A
    0x06, 0xBF, // LD B,0xBF
    0xED, 0x79, // OUT (C),A    channel A fine pitch
    0x06, 0xFF, // LD B,0xFF
    0x3E, 0x08, // LD A,8
    0xED, 0x79, // OUT (C),A    select register 8
    0xED, 0x78, // IN A,(C)     read it back
    0x06, 0xBF, // LD B,0xBF
    0x3E, 0x0F, // LD A,0x0F
    0xED, 0x79, // OUT (C),A    full volume
    0x3A, 0x00, 0x90, // LD A,(0x9000)
    0xE6, 0x10, // AND 0x10
    0xD3, 0xFE, // OUT (0xFE),A beeper
    0xCD, 0x38, 0x00, // CALL 0x0038  into the stubbed ROM
    0xC9, // RET
];

/// Interrupt: page a different bank in at 0xC000 every frame and read it.
const PAGE: &[u8] = &[
    0x01, 0xFD, 0x7F, // LD BC,0x7FFD
    0x3A, 0x00, 0x90, // LD A,(0x9000)
    0x3C, // INC A
    0x32, 0x00, 0x90, // LD (0x9000),A
    0xE6, 0x07, // AND 7
    0xED, 0x79, // OUT (C),A
    0x3A, 0x00, 0xC0, // LD A,(0xC000)
    0xC9, // RET
];

/// Init: page bank 1 in and lock paging.
const LOCK: &[u8] = &[
    0x01, 0xFD, 0x7F, // LD BC,0x7FFD
    0x3E, 0x21, // LD A,0x21
    0xED, 0x79, // OUT (C),A
    0xC9, // RET
];

/// Interrupt: wait for an interrupt that never comes inside the call.
const HALT: &[u8] = &[0xFB, 0x76, 0xC9]; // EI; HALT; RET

const CODE: u16 = 0x8000;
const PLAY_AT: u16 = 0x8020;
const PAGE_AT: u16 = 0x8060;
const LOCK_AT: u16 = 0x8080;
const HALT_AT: u16 = 0x8090;

/// All routines in one block at [`CODE`].
fn code() -> Vec<u8> {
    let mut block = vec![0u8; 0xA0];
    for (at, routine) in [
        (CODE, INIT),
        (PLAY_AT, PLAY),
        (PAGE_AT, PAGE),
        (LOCK_AT, LOCK),
        (HALT_AT, HALT),
    ] {
        let offset = usize::from(at - CODE);
        block[offset..offset + routine.len()].copy_from_slice(routine);
    }
    block
}

struct Block {
    address: u16,
    data: Vec<u8>,
    /// The length the record declares, when it is not the data's own.
    declared: Option<u16>,
}

struct Song {
    name: &'static str,
    hi_reg: u8,
    lo_reg: u8,
    length: u16,
    fade: u16,
    stack: u16,
    init: u16,
    interrupt: u16,
    blocks: Vec<Block>,
}

fn song(hi_reg: u8, init: u16, interrupt: u16) -> Song {
    Song {
        name: "seed tune",
        hi_reg,
        lo_reg: 0x11,
        length: 500,
        fade: 50,
        stack: 0xC000,
        init,
        interrupt,
        blocks: vec![
            Block {
                address: CODE,
                data: code(),
                declared: None,
            },
            Block {
                address: 0x9000,
                data: vec![0x40, 0x00],
                declared: None,
            },
        ],
    }
}

/// Lays out an `.ay` file: header, song table, strings, each song's data,
/// points and address list, then `pad` filler bytes, then the block data.
fn build(songs: &[Song], pad: usize) -> Vec<u8> {
    let mut b = b"ZXAYEMUL".to_vec();
    b.push(0); // file version
    b.push(3); // player version
    b.extend_from_slice(&[0, 0]); // special player (10)
    let author_ptr = b.len();
    b.extend_from_slice(&[0, 0]); // author (12)
    let misc_ptr = b.len();
    b.extend_from_slice(&[0, 0]); // misc (14)
    b.push((songs.len() - 1) as u8); // songs - 1 (16)
    b.push(0); // first song (17)
    let table_ptr = b.len();
    b.extend_from_slice(&[0, 0]); // song table (18)

    let table = b.len();
    b.resize(table + songs.len() * 4, 0);

    let author = b.len();
    b.extend_from_slice(b"seedgen\0");
    let misc = b.len();
    b.extend_from_slice(b"synthetic \xA9 fixture\0");

    let mut patches = vec![(author_ptr, author), (misc_ptr, misc), (table_ptr, table)];
    let mut block_ptrs = Vec::new();
    for (index, song) in songs.iter().enumerate() {
        // The first song's name sits ahead of the table entries that point at
        // later songs' names, so some name pointers run backwards.
        let name = if index % 2 == 1 {
            author
        } else {
            let at = b.len();
            b.extend_from_slice(song.name.as_bytes());
            b.push(0);
            at
        };
        patches.push((table + index * 4, name));

        let data = b.len();
        patches.push((table + index * 4 + 2, data));
        b.extend_from_slice(&[0, 1, 2, 3]); // channel map and noise
        b.extend_from_slice(&song.length.to_be_bytes());
        b.extend_from_slice(&song.fade.to_be_bytes());
        b.push(song.hi_reg);
        b.push(song.lo_reg);
        let points_ptr = b.len();
        let addresses_ptr = b.len() + 2;
        b.extend_from_slice(&[0, 0, 0, 0]);

        patches.push((points_ptr, b.len()));
        b.extend_from_slice(&song.stack.to_be_bytes());
        b.extend_from_slice(&song.init.to_be_bytes());
        b.extend_from_slice(&song.interrupt.to_be_bytes());

        patches.push((addresses_ptr, b.len()));
        for block in &song.blocks {
            b.extend_from_slice(&block.address.to_be_bytes());
            let len = block.declared.unwrap_or(block.data.len() as u16);
            b.extend_from_slice(&len.to_be_bytes());
            block_ptrs.push((b.len(), &block.data));
            b.extend_from_slice(&[0, 0]);
        }
        b.extend_from_slice(&[0, 0]); // end of the address list
    }

    b.resize(b.len() + pad, 0xEE);
    for (pointer, data) in block_ptrs {
        let at = b.len();
        b.extend_from_slice(data);
        patches.push((pointer, at));
    }

    for (pointer, target) in patches {
        // Stored as the format's 16 bits: a distance of 0x8000 or more reads
        // as negative when signed, and the parser falls back to unsigned.
        let delta = (target as i64 - pointer as i64) as u16;
        b[pointer..pointer + 2].copy_from_slice(&delta.to_be_bytes());
    }
    b
}

/// Writes the `ay-parse` and `ay-play` seeds and returns the files.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let mut files = vec![
        item("one-song", build(&[song(0, CODE, PLAY_AT)], 0)),
        item(
            "three-songs",
            build(
                &[
                    song(0, CODE, PLAY_AT),
                    song(1, CODE, PAGE_AT),
                    song(2, CODE, PLAY_AT),
                ],
                0,
            ),
        ),
        item("paging-locked", build(&[song(0, LOCK_AT, PAGE_AT)], 0)),
        item("halt-in-interrupt", build(&[song(0, CODE, HALT_AT)], 0)),
        // A zero init address starts at the first block; a zero stack takes
        // the player's default.
        item("defaults", {
            let mut tune = song(0, 0, PLAY_AT);
            tune.stack = 0;
            build(&[tune], 0)
        }),
        // The last block claims more bytes than the file has; the parser keeps
        // what is there.
        item("overlong-block", {
            let mut tune = song(0, CODE, PLAY_AT);
            tune.blocks.swap(0, 1);
            tune.blocks[1].declared = Some(0x4000);
            build(&[tune], 0)
        }),
        // Blocks more than 32 KiB past their pointers: the signed reading
        // leaves the file and the parser reads the distance unsigned.
        item("unsigned-offsets", build(&[song(0, CODE, PLAY_AT)], 0x8100)),
    ];
    // A different name, length and fade per song, to tell them apart.
    let mut varied: Vec<_> = (0..4)
        .map(|index| {
            let mut tune = song(index, CODE, PLAY_AT);
            tune.name = ["first", "second", "third", "fourth"][usize::from(index)];
            tune.length = 100 * u16::from(index);
            tune.fade = u16::from(index);
            tune.lo_reg = index;
            tune
        })
        .collect();
    varied[3].blocks.pop();
    files.push(item("four-songs-varied", build(&varied, 0)));

    seeds.target(
        "ay-parse",
        |bytes| play198x_core::player::ay::format::parse(bytes).is_ok(),
        &files,
    );

    // `ay-play` reads a song and a sample-rate choice ahead of the file.
    let mut play = Vec::new();
    for (name, bytes) in &files {
        let songs = play198x_core::player::ay::format::parse(bytes)
            .expect("parsed above")
            .songs
            .len();
        for song in 0..songs {
            let rate = (song % 4) as u8; // 48, 44.1, 22.05 and 8 kHz
            let mut input = vec![song as u8, rate];
            input.extend_from_slice(bytes);
            play.push(item(&format!("{name}-song-{song}"), input));
        }
    }
    // The floors: rates too low for a whole sample in a frame.
    for rate in 6..10u8 {
        let mut input = vec![0, rate];
        input.extend_from_slice(&files[0].1);
        play.push(item(&format!("one-song-rate-choice-{rate}"), input));
    }
    seeds.target(
        "ay-play",
        |input| {
            play198x_core::player::ay::AyPlayer::new(&input[2..], usize::from(input[0]), 8_000)
                .is_ok()
        },
        &play,
    );
    files
}
