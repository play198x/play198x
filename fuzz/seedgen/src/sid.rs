//! PSID and RSID files, built from the header layout in the HVSC `SID_file_format.txt`
//! (versions 1 to 4), around a hand-assembled 6502 init and play routine that
//! set up and gate a SID voice and read the chip and a CIA timer back.

use crate::{Seeds, item};

const V1_HEADER: usize = 0x76;
const V2_HEADER: usize = 0x7C;

/// The init and play routines, assembled for `base`: init at `base`, play at
/// `base + 0x20`, and three bytes of state at `base + 0x100`.
fn code(base: u16) -> Vec<u8> {
    let [state_lo, state_hi] = (base + 0x100).to_le_bytes();
    let [song_lo, song_hi] = (base + 0x102).to_le_bytes();
    let init = [
        0x8D, song_lo, song_hi, // STA song     the subtune, passed in A
        0xA9, 0x0F, // LDA #$0F
        0x8D, 0x18, 0xD4, // STA $D418    full volume
        0xA9, 0x09, // LDA #$09
        0x8D, 0x05, 0xD4, // STA $D405    attack and decay
        0xA9, 0xF0, // LDA #$F0
        0x8D, 0x06, 0xD4, // STA $D406    sustain and release
        0x60, // RTS
    ];
    let play = [
        0xEE, state_lo, state_hi, // INC state
        0xAD, state_lo, state_hi, // LDA state
        0x8D, 0x01, 0xD4, // STA $D401    voice 1 pitch
        0xA9, 0x11, // LDA #$11
        0x8D, 0x04, 0xD4, // STA $D404    triangle, gate on
        0xAD, 0x1B, 0xD4, // LDA $D41B    voice 3 oscillator
        0xAD, 0x04, 0xDC, // LDA $DC04    CIA 1 timer A
        0x60, // RTS
    ];
    let mut block = vec![0u8; 0x103];
    block[..init.len()].copy_from_slice(&init);
    block[0x20..0x20 + play.len()].copy_from_slice(&play);
    block
}

#[derive(Clone)]
struct Header {
    magic: &'static [u8; 4],
    version: u16,
    /// The load address in the header; zero puts it in the data's first two
    /// bytes instead.
    stored_load: u16,
    load: u16,
    init: u16,
    play: u16,
    songs: u16,
    start: u16,
    speed: u32,
    flags: u16,
    second_sid: u8,
    third_sid: u8,
}

fn psid(version: u16, load: u16) -> Header {
    Header {
        magic: b"PSID",
        version,
        stored_load: load,
        load,
        init: load,
        play: load + 0x20,
        songs: 1,
        start: 1,
        speed: 0,
        flags: 0,
        second_sid: 0,
        third_sid: 0,
    }
}

fn build(header: &Header) -> Vec<u8> {
    let length = if header.version == 1 {
        V1_HEADER
    } else {
        V2_HEADER
    };
    let mut b = vec![0u8; length];
    b[0..4].copy_from_slice(header.magic);
    b[4..6].copy_from_slice(&header.version.to_be_bytes());
    b[6..8].copy_from_slice(&(length as u16).to_be_bytes());
    b[8..10].copy_from_slice(&header.stored_load.to_be_bytes());
    b[0x0A..0x0C].copy_from_slice(&header.init.to_be_bytes());
    b[0x0C..0x0E].copy_from_slice(&header.play.to_be_bytes());
    b[0x0E..0x10].copy_from_slice(&header.songs.to_be_bytes());
    b[0x10..0x12].copy_from_slice(&header.start.to_be_bytes());
    b[0x12..0x16].copy_from_slice(&header.speed.to_be_bytes());
    for (at, text) in [
        (0x16, &b"Seed Tune"[..]),
        (0x36, b"Seedgen \x80\x99"), // Windows-1252 above 0x7F
        (0x56, b"2026 synthetic   "),
    ] {
        b[at..at + text.len()].copy_from_slice(text);
    }
    if header.version >= 2 {
        b[0x76..0x78].copy_from_slice(&header.flags.to_be_bytes());
        b[0x7A] = header.second_sid;
        b[0x7B] = header.third_sid;
    }
    if header.stored_load == 0 {
        b.extend_from_slice(&header.load.to_le_bytes());
    }
    b.extend(code(header.load));
    b
}

/// Writes the `sid-parse` and `sid-play` seeds and returns every file.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let clock = |bits: u16| bits << 2;
    let model = |bits: u16| bits << 4;
    let mut playable = vec![
        item("psid-v1", build(&psid(1, 0x1000))),
        item("psid-v2-pal-6581", {
            let mut h = psid(2, 0x1000);
            h.flags = clock(1) | model(1);
            build(&h)
        }),
        item("psid-v2-ntsc", {
            let mut h = psid(2, 0x1000);
            h.flags = clock(2);
            build(&h)
        }),
        item("psid-v2-either-8580", {
            let mut h = psid(2, 0x1000);
            h.flags = clock(3) | model(2);
            build(&h)
        }),
        item("psid-v2-load-in-data", {
            let mut h = psid(2, 0x1000);
            h.stored_load = 0;
            build(&h)
        }),
        item("psid-v2-zero-init", {
            let mut h = psid(2, 0x1000);
            h.init = 0;
            build(&h)
        }),
        item("psid-v3", {
            let mut h = psid(3, 0x2000);
            h.flags = clock(1) | model(3);
            build(&h)
        }),
        item("psid-v4", build(&psid(4, 0x3000))),
        // Three songs, starting at the second, the middle one CIA-timed.
        item("psid-three-songs", {
            let mut h = psid(2, 0x1000);
            h.songs = 3;
            h.start = 2;
            h.speed = 0b010;
            build(&h)
        }),
        item("psid-cia-ntsc", {
            let mut h = psid(2, 0x1000);
            h.speed = u32::MAX;
            h.flags = clock(2);
            build(&h)
        }),
        // Code under the BASIC ROM, under the I/O area's neighbour, under the
        // KERNAL, and running to the very top of memory.
        item("psid-load-a000", build(&psid(2, 0xA000))),
        item("psid-load-c000", build(&psid(2, 0xC000))),
        item("psid-load-e000", build(&psid(2, 0xE000))),
        item("psid-load-fefd", build(&psid(2, 0xFEFD))),
        // A play routine that banks the character ROM in and reads it, which
        // the ROM-free host refuses mid-playback by naming the ROM.
        item("psid-reads-chargen", {
            let mut bytes = build(&psid(2, 0x1000));
            let play = V2_HEADER + 0x20;
            let routine = [
                0xA9, 0x33, // LDA #$33
                0x85, 0x01, // STA $01      character ROM in at $D000
                0xAD, 0x00, 0xD0, // LDA $D000
                0x60, // RTS
            ];
            bytes[play..play + routine.len()].copy_from_slice(&routine);
            bytes
        }),
    ];
    // Accepted by the parser but declined by the callable player.
    let mut declined = vec![
        item("psid-zero-play", {
            let mut h = psid(2, 0x1000);
            h.play = 0;
            build(&h)
        }),
        item("psid-mus", {
            let mut h = psid(2, 0x1000);
            h.flags = 1;
            build(&h)
        }),
        item("psid-v3-second-sid", {
            let mut h = psid(3, 0x1000);
            h.second_sid = 0x42;
            build(&h)
        }),
        item("psid-v4-third-sid", {
            let mut h = psid(4, 0x1000);
            h.second_sid = 0x42;
            h.third_sid = 0x50;
            build(&h)
        }),
        item("psid-256-songs", {
            let mut h = psid(2, 0x1000);
            h.songs = 256;
            h.start = 256;
            build(&h)
        }),
    ];
    for version in 2..=4 {
        let mut h = psid(version, 0x0810);
        h.magic = b"RSID";
        h.stored_load = 0;
        h.play = 0;
        declined.push(item(&format!("rsid-v{version}"), build(&h)));
    }
    let mut basic = psid(2, 0x0810);
    basic.magic = b"RSID";
    basic.stored_load = 0;
    basic.play = 0;
    basic.init = 0;
    basic.flags = 2 | clock(1);
    declined.push(item("rsid-basic", build(&basic)));

    let mut files = playable.clone();
    files.append(&mut declined);
    seeds.target(
        "sid-parse",
        |bytes| play198x_core::player::sid::format::parse(bytes).is_ok(),
        &files,
    );

    // `sid-play` reads a song and a sample-rate choice ahead of the file.
    let mut play = Vec::new();
    for (name, bytes) in playable.drain(..) {
        let songs = play198x_core::player::sid::format::parse(&bytes)
            .expect("parsed above")
            .songs;
        for song in 0..songs {
            let mut input = vec![song as u8, (song % 4) as u8];
            input.extend_from_slice(&bytes);
            play.push(item(&format!("{name}-song-{song}"), input));
        }
    }
    for rate in 6..10u8 {
        let mut input = vec![0, rate];
        input.extend_from_slice(&files[0].1);
        play.push(item(&format!("psid-v1-rate-choice-{rate}"), input));
    }
    seeds.target(
        "sid-play",
        |input| {
            play198x_core::player::sid::SidPlayer::new(&input[2..], usize::from(input[0]), 8_000)
                .is_ok()
        },
        &play,
    );
    files
}
