#![cfg(feature = "spc")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use play198x_core::metadata::spc_meta;
use play198x_core::player::Player;
use play198x_core::player::pump::{FramePump, FrameSource};
use play198x_core::player::spc::{
    SpcPlayer,
    format::{SpcError, parse},
};

const RATE: u32 = 48_000;
const RAM: usize = 0x100;
const DSP: usize = 0x1_0100;
/// BRA to itself.
const WAIT: [u8; 2] = [0x2f, 0xfe];

/// A snapshot about to run `code` at $0200, with a square wave ready for every
/// voice. The first voice has its volume and a pitch of 500 Hz.
fn spc(code: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x1_0200];
    bytes[..33].copy_from_slice(b"SNES-SPC700 Sound File Data v0.30");
    bytes[0x21..0x25].copy_from_slice(&[26, 26, 26, 30]);
    bytes[0x26] = 0x02;
    bytes[0x2b] = 0xef;
    bytes[RAM + 0x200..][..code.len()].copy_from_slice(code);
    // One entry in the sample directory, then a block that repeats.
    bytes[RAM + 0x1000..][..4].copy_from_slice(&[0x00, 0x11, 0x00, 0x11]);
    bytes[RAM + 0x1100..][..9]
        .copy_from_slice(&[0xb3, 0x77, 0x77, 0x77, 0x77, 0x99, 0x99, 0x99, 0x99]);
    for (register, value) in [
        (0x00, 0x40),
        (0x01, 0x40),
        (0x03, 0x04),
        (0x07, 0x7f),
        (0x0c, 0x7f),
        (0x1c, 0x7f),
        (0x5d, 0x10),
        (0x6c, 0x20),
    ] {
        bytes[DSP + register] = value;
    }
    bytes
}

/// The same, with the first voice's note starting.
fn note(code: &[u8]) -> Vec<u8> {
    let mut bytes = spc(code);
    bytes[DSP + 0x4c] = 1;
    bytes
}

/// The left side of the mix, and each voice.
fn play(player: &mut SpcPlayer, frames: usize) -> (Vec<f32>, Vec<Vec<f32>>) {
    let (mut mix, mut voices) = (Vec::new(), vec![Vec::new(); 8]);
    for _ in 0..frames {
        player.frame().unwrap();
        let mut out = vec![0.0; player.samples_per_frame() * 2];
        player.render_frame(&mut out);
        mix.extend(out.iter().step_by(2));
        for (voice, samples) in voices.iter_mut().enumerate() {
            samples.extend_from_slice(player.voice_samples(voice));
        }
    }
    (mix, voices)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, it| peak.max(it.abs()))
}

#[test]
fn a_note_plays_at_its_pitch_at_any_rate() {
    for rate in [8_000, 32_000, 44_100, 48_000, 96_000] {
        let mut player = SpcPlayer::new(&note(&WAIT), rate).unwrap();
        let (mix, voices) = play(&mut player, 50);
        assert!(mix.len().abs_diff(rate as usize) <= 1, "{}", mix.len());
        let rises = mix.windows(2).filter(|it| it[0] < 0.0 && it[1] >= 0.0);
        assert!(rises.count().abs_diff(500) <= 1, "at {rate}");
        assert!(peak(&voices[0]) > 0.1);
        assert_eq!(peak(&voices[1]), 0.0);
    }
}

#[test]
fn a_muted_voice_leaves_the_mix_and_keeps_moving() {
    let mut player = SpcPlayer::new(&note(&WAIT), RATE).unwrap();
    player.set_voice_muted(0, true);
    play(&mut player, 1);
    let (mix, voices) = play(&mut player, 10);
    assert_eq!(peak(&mix), 0.0);
    assert!(peak(&voices[0]) > 0.1);
    player.set_voice_muted(0, false);
    assert!(peak(&play(&mut player, 10).0) > 0.1);
}

/// MOV $F2,#register; MOV A,$F3; CMP A,#value; BEQ over; STOP.
fn expect(register: u8, value: u8) -> [u8; 10] {
    [
        0x8f, register, 0xf2, 0xe4, 0xf3, 0x68, value, 0xf0, 0x01, 0xff,
    ]
}

#[test]
fn a_tune_cannot_tell_that_it_is_muted() {
    // Wait a while, then check the volume over and over.
    let mut code = vec![0x8d, 0x00, 0xfe, 0xfe];
    code.extend(expect(0x00, 0x40));
    code.extend([0x2f, 0xf0]);
    let mut player = SpcPlayer::new(&note(&code), RATE).unwrap();
    player.set_voice_muted(0, true);
    for _ in 0..20 {
        player.frame().unwrap();
    }
}

#[test]
fn loading_leaves_the_tunes_own_memory_alone() {
    // The echo is on, a long way from the start of memory. Stop if the first
    // byte isn't what the snapshot has.
    let code = [0xe4, 0x00, 0x68, 0x5a, 0xf0, 0x01, 0xff, 0x2f, 0xf7];
    let mut bytes = note(&code);
    bytes[RAM] = 0x5a;
    bytes[DSP + 0x6c] = 0;
    bytes[DSP + 0x6d] = 0x80;
    bytes[DSP + 0x7d] = 1;
    let mut player = SpcPlayer::new(&bytes, RATE).unwrap();
    play(&mut player, 5);
}

#[test]
fn noise_left_in_the_echo_is_not_heard() {
    let mut bytes = spc(&WAIT);
    bytes[RAM + 0x8000..][..0x800].fill(0x55);
    for (register, value) in [
        (0x6c, 0),
        (0x6d, 0x80),
        (0x7d, 1),
        (0x2c, 0x7f),
        (0x7f, 0x7f),
    ] {
        bytes[DSP + register] = value;
    }
    let mut player = SpcPlayer::new(&bytes, RATE).unwrap();
    assert_eq!(peak(&play(&mut player, 10).0), 0.0);
}

#[test]
fn a_note_starts_even_if_the_order_is_taken_back_at_once() {
    // MOV $F2,#$4C; MOV $F3,#0.
    let mut code = vec![0x8f, 0x4c, 0xf2, 0x8f, 0x00, 0xf3];
    code.extend(WAIT);
    let mut player = SpcPlayer::new(&note(&code), RATE).unwrap();
    assert!(peak(&play(&mut player, 10).0) > 0.1);
}

#[test]
fn the_timers_keep_time() {
    // Timer 0 at 8000 / 80 Hz and timer 2 at 64000 / 160: wait for ten counts
    // of the first, or 40 of the second, then start the note.
    for (timer, target, counts) in [(0, 80, 10), (1, 80, 10), (2, 160, 40)] {
        let mut code = vec![0x8f, target, 0xfa + timer, 0x8f, 1 << timer, 0xf1];
        // MOV X,#counts; loop: MOV A,count; BEQ loop; DEC X; BNE loop.
        code.extend([
            0xcd,
            counts,
            0xe4,
            0xfd + timer,
            0xf0,
            0xfc,
            0x1d,
            0xd0,
            0xf9,
        ]);
        code.extend([0x8f, 0x4c, 0xf2, 0x8f, 0x01, 0xf3]);
        code.extend(WAIT);
        let mut player = SpcPlayer::new(&spc(&code), RATE).unwrap();
        let (mix, _) = play(&mut player, 10);
        let start = mix.iter().position(|it| it.abs() > 0.05).unwrap();
        let ms = start * 1_000 / RATE as usize;
        assert!((99..=102).contains(&ms), "timer {timer}: {ms} ms");
    }
}

#[test]
fn the_top_of_memory_is_what_the_snapshot_says() {
    // MOV A,!$FFC0; CMP A,#value; BEQ over; STOP; then the same with the
    // start-up ROM switched out.
    let check = |value| [0xe5, 0xc0, 0xff, 0x68, value, 0xf0, 0x01, 0xff];
    let mut code = check(0x11).to_vec();
    code.extend([0x8f, 0x00, 0xf1]);
    code.extend(check(0x22));
    code.extend(WAIT);
    let mut bytes = note(&code);
    bytes[RAM + 0xf1] = 0x80;
    bytes[RAM + 0xffc0] = 0x11;
    bytes[0x1_01c0] = 0x22;
    let mut player = SpcPlayer::new(&bytes, RATE).unwrap();
    play(&mut player, 2);
}

#[test]
fn a_tune_that_stops_the_processor_says_so() {
    let mut player = SpcPlayer::new(&note(&[0xff]), RATE).unwrap();
    assert_eq!(player.frame(), Err(SpcError::Stopped));
    assert_eq!(player.last_error(), Some(&SpcError::Stopped));
    let mut pump = FramePump::new(player);
    let mut out = [1.0; 256];
    pump.render(&mut out);
    assert_eq!(peak(&out), 0.0);
}

#[test]
fn files_that_are_not_whole_are_refused() {
    let bytes = spc(&WAIT);
    assert_eq!(parse(&bytes[1..]).unwrap_err(), SpcError::NotSpc);
    assert_eq!(parse(&bytes[..0x1_017f]).unwrap_err(), SpcError::Truncated);
    assert!(parse(&bytes[..0x1_0180]).is_ok());
}

fn put(bytes: &mut [u8], at: usize, text: &[u8]) {
    bytes[at..at + text.len()].copy_from_slice(text);
}

#[test]
fn both_kinds_of_tag_are_read() {
    let mut written = spc(&WAIT);
    put(&mut written, 0x2e, b"Overworld");
    put(&mut written, 0x4e, b"A Game");
    put(&mut written, 0x7e, b"A note");
    put(&mut written, 0xa9, b"12010000");
    let mut binary = written.clone();
    put(&mut written, 0xb1, b"Someone");
    put(&mut binary, 0xa9, &[120, 0, 0, 0x10, 0x27, 0, 0]);
    put(&mut binary, 0xb0, b"Someone");
    for bytes in [written, binary] {
        let meta = spc_meta(&parse(&bytes).unwrap());
        assert_eq!(
            [&*meta.title, &*meta.game, &*meta.artist, &*meta.comment],
            ["Overworld", "A Game", "Someone", "A note"]
        );
        assert_eq!(meta.length, Some(Duration::from_secs(120)));
        assert_eq!(meta.fade, Duration::from_secs(10));
    }

    let none = spc_meta(&parse(&spc(&WAIT)).unwrap());
    assert_eq!((none.title.as_str(), none.length), ("", None));
    let mut junk = spc(&WAIT);
    put(&mut junk, 0xa9, b"\x004/\x004/0");
    assert_eq!(parse(&junk).unwrap().length, None, "months long");
}

/// The longer tag, from entries of an id, a type and its data.
fn extended(entries: &[(u8, u8, &[u8])]) -> Vec<u8> {
    let mut chunk = Vec::new();
    for &(id, kind, data) in entries {
        chunk.extend([id, kind]);
        if kind == 0 {
            chunk.extend_from_slice(data);
        } else {
            chunk.extend((data.len() as u16).to_le_bytes());
            chunk.extend_from_slice(data);
            chunk.resize(chunk.len().next_multiple_of(4), 0);
        }
    }
    let mut bytes = spc(&WAIT);
    put(&mut bytes, 0x2e, b"The Short Name of a Very Long Tu");
    bytes.extend_from_slice(b"xid6");
    bytes.extend((chunk.len() as u32).to_le_bytes());
    bytes.extend(chunk);
    bytes
}

#[test]
fn the_longer_tag_adds_to_the_first() {
    let seconds = |it: i32| (it * 64_000).to_le_bytes();
    let bytes = extended(&[
        (0x01, 1, b"The Short Name of a Very Long Tune\0"),
        (0x13, 1, b"A Publisher\0"),
        (0x14, 0, &1995_u16.to_le_bytes()),
        (0x30, 4, &seconds(5)),
        (0x31, 4, &seconds(30)),
        (0x32, 4, &seconds(-2)),
        (0x33, 4, &seconds(8)),
        (0x35, 0, &[2, 0]),
    ]);
    let meta = spc_meta(&parse(&bytes).unwrap());
    assert_eq!(meta.title, "The Short Name of a Very Long Tune");
    assert_eq!(meta.copyright, "1995 A Publisher");
    assert_eq!(meta.length, Some(Duration::from_secs(5 + 30 * 2 - 2)));
    assert_eq!(meta.fade, Duration::from_secs(8));
    // Cut short anywhere, it gives what it can.
    for end in 0x1_0200..bytes.len() {
        assert!(parse(&bytes[..end]).is_ok(), "{end:x}");
    }
}

#[test]
fn a_song_fades_where_the_file_says() {
    let mut bytes = note(&WAIT);
    put(&mut bytes, 0xa9, b"1\0\x00500");
    let player = SpcPlayer::new(&bytes, RATE).unwrap();
    assert_eq!(player.ends_after(), Some((48_000, 24_000)));
    let (length, fade) = player.ends_after().unwrap();
    let mut pump = FramePump::new(player);
    pump.end_after(length, fade);
    let mut second = vec![0.0; RATE as usize * 2];
    pump.render(&mut second);
    assert!(!pump.is_finished());
    pump.render(&mut second);
    assert!(pump.is_finished());
    assert_eq!(peak(&second[48_000..]), 0.0);
}
