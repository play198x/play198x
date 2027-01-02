#![cfg(feature = "gbs")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use play198x_core::metadata::gbs_meta;
use play198x_core::player::Player;
use play198x_core::player::gbs::{
    GbsPlayer,
    format::{GbsError, parse},
};
use play198x_core::player::pump::{FramePump, FrameSource};

const RATE: u32 = 48_000;
const LOAD: u16 = 0x3f00;

/// A tune loaded at $3F00, whose init routine is its first byte.
fn gbs(play: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x70];
    bytes[..6].copy_from_slice(b"GBS\x01\x03\x02");
    for (at, word) in [(6, LOAD), (8, LOAD), (10, play), (12, 0xdfff)] {
        bytes[at..at + 2].copy_from_slice(&u16::to_le_bytes(word));
    }
    bytes[0x10..0x14].copy_from_slice(b"Tune");
    bytes[0x30] = b'?';
    bytes[0x50..0x54].copy_from_slice(b"1989");
    bytes.extend_from_slice(body);
    bytes
}

/// LD A,value; LDH (register),A for each pair.
fn writes(pairs: &[(u8, u8)]) -> Vec<u8> {
    let each = pairs.iter();
    each.flat_map(|&(register, value)| [0x3e, value, 0xe0, register])
        .collect()
}

/// A note on every channel, then RET; play is that RET.
fn chord() -> Vec<u8> {
    // The wave is a square one: half of it high, half low.
    let wave: Vec<_> = (0x30..0x40)
        .map(|at| (at, if at < 0x38 { 0xff } else { 0 }))
        .collect();
    let mut body = writes(&wave);
    body.extend(writes(&[
        (0x25, 0xff),
        (0x11, 0x80),
        (0x12, 0xf0),
        (0x13, 0xd6), // 2048 - 298: 439.8 Hz
        (0x14, 0x86),
        (0x16, 0x80),
        (0x17, 0xf0),
        (0x18, 0x6b), // 2048 - 149: 879.7 Hz
        (0x19, 0x87),
        (0x1a, 0x80),
        (0x1c, 0x20),
        (0x1d, 0xd6), // The same as the first, an octave down.
        (0x1e, 0x86),
        (0x21, 0xf0),
        (0x22, 0x44),
        (0x23, 0x80),
    ]));
    let play = LOAD + body.len() as u16;
    body.push(0xc9);
    gbs(play, &body)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, it| peak.max(it.abs()))
}

/// How often `play` runs in a second. It restarts the first pulse on silence
/// or full volume by turns, and each change is a step in the sound.
fn calls_per_second(change: impl Fn(&mut Vec<u8>)) -> usize {
    // init: a high note, then RET. play: LD HL,$C000; LD A,(HL); XOR $F0;
    // LD (HL),A; LDH ($12),A; LD A,$87; LDH ($14),A; RET.
    let body = [
        0x3e, 0xc0, 0xe0, 0x13, 0xc9, 0x21, 0x00, 0xc0, 0x7e, 0xee, 0xf0, 0x77, 0xe0, 0x12, 0x3e,
        0x87, 0xe0, 0x14, 0xc9,
    ];
    let mut bytes = gbs(LOAD + 5, &body);
    change(&mut bytes);
    let mut player = GbsPlayer::new(&bytes, 0, RATE).unwrap();
    let mut samples = Vec::new();
    while samples.len() < RATE as usize {
        player.frame().unwrap();
        samples.extend_from_slice(player.voice_samples(0));
    }
    // A half millisecond is loud or it isn't.
    let loud: Vec<bool> = samples[..RATE as usize]
        .chunks(24)
        .map(|it| peak(it) > 0.3)
        .collect();
    loud.windows(2).filter(|it| it[0] != it[1]).count()
}

#[test]
fn the_header_says_what_the_tune_is() {
    let file = parse(&gbs(LOAD, &[0xc9])).unwrap();
    assert_eq!((file.songs, file.start_song), (3, 2));
    assert_eq!(file.stack_pointer, 0xdfff);
    assert!(!file.uses_timer() && !file.is_double_speed() && !file.has_handlers());
    let meta = gbs_meta(&file);
    assert_eq!(meta.title, "Tune");
    assert_eq!(meta.author, "", "? means unknown");
    assert_eq!(meta.copyright, "1989");
    assert_eq!(meta.start_song, 1);
}

#[test]
fn headers_that_cannot_be_played_are_refused_by_name() {
    let refuse = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = gbs(LOAD, &[0xc9]);
        change(&mut bytes);
        GbsPlayer::new(&bytes, 0, RATE).err().unwrap()
    };
    assert_eq!(refuse(&|it| it[0] = b'X'), GbsError::NotGbs);
    assert_eq!(refuse(&|it| it.truncate(0x70)), GbsError::Truncated);
    assert_eq!(refuse(&|it| it.truncate(0x20)), GbsError::Truncated);
    assert_eq!(refuse(&|it| it[3] = 2), GbsError::UnsupportedVersion(2));
    let invalid = |error| matches!(error, GbsError::InvalidHeader(_));
    assert!(invalid(refuse(&|it| it[4] = 0)));
    assert!(invalid(refuse(&|it| it[7] = 0x80)));

    let error = GbsPlayer::new(&gbs(LOAD, &[0xc9]), 3, RATE).err();
    assert_eq!(error, Some(GbsError::NoSuchSong));
}

#[test]
fn a_tune_is_called_by_the_screen_or_the_timer() {
    let near = |calls: usize, wanted: usize| {
        assert!(calls.abs_diff(wanted) <= 2, "{calls} calls, not {wanted}");
    };
    near(calls_per_second(|_| {}), 60);
    // 4,096 counts a second, 32 to a call; and twice that at double speed.
    near(
        calls_per_second(|it| it[0x0e..0x10].copy_from_slice(&[0xe0, 0x04])),
        128,
    );
    near(
        calls_per_second(|it| it[0x0e..0x10].copy_from_slice(&[0xe0, 0x84])),
        256,
    );
}

#[test]
fn a_timer_value_read_back_from_a_machine_is_not_double_speed() {
    // The register's missing bits read as ones, so $FC is an ordinary $04.
    let calls = calls_per_second(|it| it[0x0e..0x10].copy_from_slice(&[0xe0, 0xfc]));
    assert!(calls.abs_diff(128) <= 2, "{calls} calls");
}

#[test]
fn a_tune_can_ask_for_double_speed_in_its_code() {
    // init: LD A,$84; LDH ($07),A; and then the init routine as it was.
    let calls = calls_per_second(|it| {
        let init = LOAD + (it.len() - 0x70) as u16;
        it.extend([0x3e, 0x84, 0xe0, 0x07, 0xc3, 0x00, 0x3f]);
        it[8..10].copy_from_slice(&init.to_le_bytes());
        it[0x0e..0x10].copy_from_slice(&[0xe0, 0x04]);
    });
    assert!(calls.abs_diff(256) <= 2, "{calls} calls");
}

#[test]
fn the_first_pulse_starts_as_the_machine_leaves_it() {
    // init: LDH A,($11); LDH ($12),A; LD A,$87; LDH ($14),A; RET. The shape
    // reads back as $BF: half high, half low, and ones for what can't be read.
    let body = [0xf0, 0x11, 0xe0, 0x12, 0x3e, 0x87, 0xe0, 0x14, 0xc9];
    let player = GbsPlayer::new(&gbs(LOAD + 8, &body), 0, RATE);
    let mut player = player.unwrap();
    player.frame().unwrap();
    let samples = player.voice_samples(0);
    let high = samples.iter().filter(|&&it| it > 0.0).count();
    assert!(peak(samples) > 0.1);
    assert!(
        high.abs_diff(samples.len() / 2) * 10 < samples.len(),
        "{high}"
    );
}

#[test]
fn a_rest_too_high_to_hear_is_silent() {
    // init: loudest volume, and the highest frequency, 131 kHz. Anything left
    // of it would be a whine.
    let body = [
        0x3e, 0xf0, 0xe0, 0x12, 0x3e, 0xff, 0xe0, 0x13, 0x3e, 0x87, 0xe0, 0x14, 0xc9,
    ];
    let mut player = GbsPlayer::new(&gbs(LOAD + 12, &body), 0, RATE).unwrap();
    // The first frames hold the step up to the tone's middle level.
    for _ in 0..30 {
        player.frame().unwrap();
    }
    let loudest = peak(player.voice_samples(0));
    assert!(loudest < 0.001, "{loudest}");
}

#[test]
fn a_tune_can_have_its_own_handlers() {
    // The play routine only returns. The handlers, $40 and $48 in, set the
    // volume of the first two pulses.
    let mut body = vec![0xc9; 0x60];
    let picture = writes(&[(0x12, 0xf0), (0x14, 0x87)]);
    body[0x50..0x58].copy_from_slice(&picture);
    body[0x40..0x43].copy_from_slice(&[0xc3, 0x50, 0x3f]);
    body[0x48..0x4b].copy_from_slice(&[0xc3, 0x70, 0x3f]);
    body.resize(0x70, 0xc9);
    body.extend(writes(&[(0x17, 0xf0), (0x19, 0x87)]));
    body.push(0xc9);
    let mut bytes = gbs(LOAD, &body);
    bytes[0x0f] = 0x44;
    let mut player = GbsPlayer::new(&bytes, 0, RATE).unwrap();
    for _ in 0..8 {
        player.frame().unwrap();
    }
    assert!(peak(player.voice_samples(0)) > 0.1);
    assert!(peak(player.voice_samples(1)) > 0.1);
}

#[test]
fn the_song_reaches_the_init_routine() {
    // init: ADD A,A four times; LDH ($12),A; LD A,$87; LDH ($14),A; RET.
    let level = |song: usize| {
        let body = [
            0x87, 0x87, 0x87, 0x87, 0xe0, 0x12, 0x3e, 0x87, 0xe0, 0x14, 0xc9,
        ];
        let play = LOAD + body.len() as u16 - 1;
        let mut player = GbsPlayer::new(&gbs(play, &body), song, RATE).unwrap();
        player.frame().unwrap();
        peak(player.voice_samples(0))
    };
    assert_eq!(level(0), 0.0);
    assert!(level(2) > level(1) && level(1) > 0.01, "{}", level(1));
}

#[test]
fn banks_and_short_calls_reach_the_right_code() {
    // The file is laid out from $3F00, so bank 1 starts $100 in, and bank 2
    // $4100 in. Each holds a volume. init: LD A,2; LD ($2000),A;
    // LD A,($4000); RST 8. The routine at LOAD + 8 starts the note.
    let level = |bank: u8| {
        let mut body = vec![0; 0x4101];
        body[..8].copy_from_slice(&[0xc3, 0x20, 0x3f, 0, 0, 0, 0, 0]);
        body[8..15].copy_from_slice(&[0xe0, 0x12, 0x3e, 0x87, 0xe0, 0x14, 0xc9]);
        body[0x20..0x2a]
            .copy_from_slice(&[0x3e, bank, 0xea, 0x00, 0x20, 0xfa, 0x00, 0x40, 0xcf, 0xc9]);
        body[0x100] = 0x40;
        body[0x4100] = 0xf0;
        let mut player = GbsPlayer::new(&gbs(LOAD + 14, &body), 0, RATE).unwrap();
        player.frame().unwrap();
        peak(player.voice_samples(0))
    };
    assert!(level(2) > 3.0 * level(1), "{} {}", level(2), level(1));
    assert_eq!(level(0), level(1), "bank 0 can't be shown there");
}

#[test]
fn a_routine_that_never_returns_is_left_running() {
    let mut body = writes(&[(0x12, 0xf0), (0x14, 0x87)]);
    let here = LOAD + body.len() as u16;
    body.extend([0x18, 0xfe]);
    let mut player = GbsPlayer::new(&gbs(here, &body), 0, RATE).unwrap();
    for _ in 0..10 {
        player.frame().unwrap();
        assert!(peak(player.voice_samples(0)) > 0.1);
    }
}

#[test]
fn a_routine_that_waits_for_the_next_picture_wakes() {
    // init: RET. play: HALT; NOP; start a note; RET.
    let mut body = vec![0xc9, 0x76, 0x00];
    body.extend(writes(&[(0x12, 0xf0), (0x14, 0x87)]));
    body.push(0xc9);
    let mut player = GbsPlayer::new(&gbs(LOAD + 1, &body), 0, RATE).unwrap();
    for _ in 0..4 {
        player.frame().unwrap();
    }
    assert!(peak(player.voice_samples(0)) > 0.1);
}

#[test]
fn a_tune_that_stops_the_processor_falls_silent() {
    // $D3 is no instruction, and locks the processor up.
    let stopped = GbsPlayer::new(&gbs(LOAD, &[0xd3]), 0, RATE).err();
    assert_eq!(stopped, Some(GbsError::Stopped));

    let mut bytes = chord();
    *bytes.last_mut().unwrap() = 0xc9;
    let play = LOAD + (bytes.len() - 0x70) as u16;
    bytes.push(0xd3);
    bytes[10..12].copy_from_slice(&play.to_le_bytes());
    let mut pump = FramePump::new(GbsPlayer::new(&bytes, 0, RATE).unwrap());
    let mut out = vec![0.0; 9_600];
    pump.render(&mut out);
    assert_eq!(pump.source().last_error(), Some(&GbsError::Stopped));
    pump.render(&mut out);
    assert_eq!(peak(&out), 0.0);
}

#[test]
fn each_voice_can_be_heard_named_and_muted_apart() {
    let mut player = GbsPlayer::new(&chord(), 0, RATE).unwrap();
    for _ in 0..4 {
        player.frame().unwrap();
    }
    let loud: Vec<bool> = (0..5)
        .map(|voice| peak(player.voice_samples(voice)) > 0.05)
        .collect();
    assert_eq!(loud, [true, true, true, true, false]);

    for (voice, hz) in [439.8, 879.7, 219.9].into_iter().enumerate() {
        let pitch = player.voice_pitch(voice).unwrap();
        assert!((pitch - hz).abs() < 0.1, "voice {voice}: {pitch}");
    }
    // And that is what comes out: count the times each voice rises.
    let mut heard = [const { Vec::new() }; 3];
    while heard[0].len() < RATE as usize {
        player.frame().unwrap();
        for (voice, samples) in heard.iter_mut().enumerate() {
            samples.extend_from_slice(player.voice_samples(voice));
        }
    }
    for (samples, hz) in heard.iter().zip([440, 880, 220]) {
        let second = &samples[..RATE as usize];
        let rises = second.windows(2).filter(|it| it[0] < 0.0 && it[1] >= 0.0);
        assert!(rises.count().abs_diff(hz) <= 2, "{hz} Hz");
    }
    assert_eq!(player.voice_pitch(3), None);
    assert_eq!(player.voice_pitch(4), None);

    for voice in 0..4 {
        player.set_voice_muted(voice, true);
    }
    let mut pump = FramePump::new(player);
    let mut out = vec![0.0; RATE as usize];
    pump.render(&mut out);
    pump.render(&mut out);
    assert!(peak(&out) < 0.01, "{}", peak(&out));
    pump.set_voice_muted(0, false);
    pump.render(&mut out);
    assert!(peak(&out) > 0.05, "{}", peak(&out));
}

#[test]
fn a_channel_is_heard_on_the_sides_it_is_sent_to() {
    // The first pulse on the left only.
    let mut body = writes(&[(0x25, 0x10), (0x12, 0xf0), (0x14, 0x87)]);
    body.push(0xc9);
    let play = LOAD + body.len() as u16 - 1;
    let mut pump = FramePump::new(GbsPlayer::new(&gbs(play, &body), 0, RATE).unwrap());
    let mut out = vec![0.0; RATE as usize];
    pump.render(&mut out);
    pump.render(&mut out);
    let side = |side: usize| {
        out.iter()
            .skip(side)
            .step_by(2)
            .copied()
            .collect::<Vec<_>>()
    };
    assert!(peak(&side(0)) > 0.05);
    assert_eq!(peak(&side(1)), 0.0);
}
