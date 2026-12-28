#![cfg(feature = "sap")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use play198x_core::metadata::sap_meta;
use play198x_core::player::Player;
use play198x_core::player::pump::{FramePump, FrameSource};
use play198x_core::player::sap::{
    SapPlayer,
    format::{Kind, SapError, parse},
};

const RATE: u32 = 48_000;

/// A tune whose code is loaded at $2000. `header` has the lines after the
/// text ones.
fn sap(header: &str, code: &[u8]) -> Vec<u8> {
    let mut bytes = b"SAP\r\nAUTHOR \"Someone\"\r\nNAME \"<?>\"\r\nDATE \"1986\"\r\n".to_vec();
    for line in header.split('/') {
        bytes.extend_from_slice(line.as_bytes());
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend([0xff, 0xff, 0x00, 0x20]);
    bytes.extend(u16::to_le_bytes(0x2000 + code.len() as u16 - 1));
    bytes.extend_from_slice(code);
    bytes
}

/// LDA #value; STA $D2xx for each pair.
fn writes(pairs: &[(u8, u8)]) -> Vec<u8> {
    let each = pairs.iter();
    each.flat_map(|&(register, value)| [0xa9, value, 0x8d, register, 0xd2])
        .collect()
}

/// An init routine that makes these writes, then a play routine that does
/// nothing.
fn held(header: &str, pairs: &[(u8, u8)]) -> Vec<u8> {
    let mut code = writes(pairs);
    code.push(0x60);
    let play = 0x2000 + code.len() - 1;
    sap(
        &format!("{header}TYPE B/INIT 2000/PLAYER {play:04X}"),
        &code,
    )
}

fn play(bytes: &[u8], song: usize, seconds: f32) -> (SapPlayer, Vec<Vec<f32>>) {
    let mut player = SapPlayer::new(bytes, song, RATE).unwrap();
    let mut voices = vec![Vec::new(); player.voice_count()];
    while voices[0].len() < (seconds * RATE as f32) as usize {
        player.frame().unwrap();
        for (voice, samples) in voices.iter_mut().enumerate() {
            samples.extend_from_slice(player.voice_samples(voice));
        }
    }
    (player, voices)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, it| peak.max(it.abs()))
}

/// Cycles in a second of a wave, past the filter's settling.
fn measured(samples: &[f32]) -> f32 {
    let samples = &samples[RATE as usize / 4..RATE as usize * 5 / 4];
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    let rises = samples
        .windows(2)
        .filter(|it| it[0] < mean && it[1] >= mean);
    rises.count() as f32
}

#[test]
fn the_header_says_what_the_tune_is() {
    let bytes = sap(
        "SONGS 3/DEFSONG 1/TYPE B/FASTPLAY 156/INIT 2000/PLAYER 2000/TIME 06:37.62/TIME 02:34.5 LOOP",
        &[0x60],
    );
    let file = parse(&bytes).unwrap();
    assert_eq!(
        file.kind,
        Kind::Called {
            init: 0x2000,
            play: 0x2000
        }
    );
    assert_eq!(file.lines_per_call, 156);
    let meta = sap_meta(&file);
    assert_eq!((meta.title.as_str(), meta.author.as_str()), ("", "Someone"));
    assert_eq!(
        (meta.date.as_str(), meta.start_song, meta.stereo),
        ("1986", 1, false)
    );
    let songs: Vec<_> = meta
        .songs
        .iter()
        .map(|it| (it.duration, it.loops))
        .collect();
    let expected = [
        (Some(Duration::from_millis(397_620)), false),
        (Some(Duration::from_millis(154_500)), true),
        (None, false),
    ];
    assert_eq!(songs, expected);
}

#[test]
fn a_file_may_have_several_blocks_and_a_last_one_cut_short() {
    let mut bytes = sap("TYPE B/INIT 2000/PLAYER 3000", &[0x60]);
    bytes.extend([0x00, 0x30, 0x00, 0x30, 0x60]);
    bytes.extend([0xff, 0xff, 0x00, 0x40, 0xff, 0x40, 1, 2]);
    let blocks = parse(&bytes).unwrap().blocks;
    let shapes: Vec<_> = blocks
        .iter()
        .map(|it| (it.address, it.data.len()))
        .collect();
    assert_eq!(shapes, [(0x2000, 1), (0x3000, 1), (0x4000, 2)]);
}

#[test]
fn files_that_cannot_be_played_are_refused_by_name() {
    let refuse = |header: &str| {
        SapPlayer::new(&sap(header, &[0x60]), 0, RATE)
            .err()
            .unwrap()
    };
    let invalid = |header| matches!(refuse(header), SapError::InvalidHeader(_));
    assert!(invalid("INIT 2000/PLAYER 2000"), "no type");
    assert!(invalid("TYPE B/PLAYER 2000"), "no init address");
    assert!(invalid("TYPE B/INIT 2000"), "no player address");
    assert!(invalid("TYPE C/PLAYER 2000"), "no music address");
    assert!(invalid("TYPE B/INIT x/PLAYER 2000"));
    assert!(invalid("SONGS 0/TYPE B/INIT 2000/PLAYER 2000"));
    assert!(invalid("FASTPLAY 0/TYPE B/INIT 2000/PLAYER 2000"));
    let covox = refuse("COVOX D600/TYPE B/INIT 2000/PLAYER 2000");
    assert!(matches!(covox, SapError::UnsupportedFeature(_)));
    assert_eq!(refuse("TYPE R"), SapError::Recording);
    let good = sap("TYPE B/INIT 2000/PLAYER 2000", &[0x60]);
    let song = SapPlayer::new(&good, 1, RATE).err();
    assert_eq!(song, Some(SapError::NoSuchSong));
    assert_eq!(parse(&good[1..]), Err(SapError::NotSap));
    assert_eq!(parse(&good[..good.len() - 1]), Err(SapError::Truncated));
    assert_eq!(parse(&good[..20]), Err(SapError::Truncated));
}

#[test]
fn a_program_that_stops_the_processor_says_so_and_falls_silent() {
    let at_once = SapPlayer::new(&sap("TYPE B/INIT 2000/PLAYER 2000", &[0x02]), 0, RATE);
    assert_eq!(at_once.err(), Some(SapError::Stopped));
    let later = sap("TYPE B/INIT 2000/PLAYER 2001", &[0x60, 0x02]);
    let mut pump = FramePump::new(SapPlayer::new(&later, 0, RATE).unwrap());
    let mut out = [1.0; 4096];
    pump.render(&mut out);
    assert_eq!(pump.source().last_error(), Some(&SapError::Stopped));
    assert_eq!(out, [0.0; 4096]);
}

/// Register writes, the voice that sounds, and its pitch.
type Case<'a> = (&'a [(u8, u8)], usize, f32);

/// Every channel's pitch, as named and as it comes out.
#[test]
fn each_channel_sounds_at_the_pitch_it_names() {
    let pure = 0xa8;
    let cases: [Case; 7] = [
        // 1,773,447 / 28 / 2 / (AUDF + 1).
        (&[(0, 71), (1, pure)], 0, 439.8),
        (&[(6, 35), (7, pure)], 3, 879.7),
        // The slow clock: 114 cycles instead of 28.
        (&[(8, 0x01), (4, 34), (5, pure)], 2, 222.2),
        // The first channel straight from the processor's clock.
        (&[(8, 0x40), (0, 250), (1, pure)], 0, 3491.0),
        // Two joined, fast: 2015 + 7 cycles for each half.
        (&[(8, 0x50), (0, 0xdf), (2, 0x07), (3, pure)], 1, 438.5),
        // Two joined, on the ordinary clock.
        (&[(8, 0x08), (4, 0x1f), (6, 0x01), (7, pure)], 3, 110.0),
        // The short noise pattern: 15 steps, and only 5 when the timer
        // divides by three.
        (&[(2, 32), (3, 0xc8)], 1, 383.9),
    ];
    for (pairs, voice, hertz) in cases {
        let (player, voices) = play(&held("", pairs), 0, 1.5);
        let named = player.voice_pitch(voice);
        let named = named.unwrap_or_else(|| panic!("no pitch for {pairs:02x?}"));
        assert!(
            (named - hertz).abs() < hertz / 500.0,
            "{named}, not {hertz}"
        );
        let heard = measured(&voices[voice]);
        // The pattern goes up and down more than once each time round.
        let times = heard / hertz;
        assert!(
            (times - times.round()).abs() < 0.02 && times > 0.9,
            "{heard} for {hertz}"
        );
        for (other, samples) in voices.iter().enumerate() {
            assert_eq!(peak(samples) > 0.05, other == voice, "voice {other}");
        }
    }
}

#[test]
fn noise_and_silence_have_no_pitch() {
    let (player, voices) = play(&held("", &[(0, 40), (1, 0x88), (2, 40), (3, 0xa0)]), 0, 0.5);
    assert!(peak(&voices[0]) > 0.1);
    assert_eq!(player.voice_pitch(0), None, "noise");
    assert_eq!(player.voice_pitch(1), None, "no volume");
}

/// How often a level goes from full to nothing or back. The filter lets each
/// one decay towards zero from the other side.
fn turns(samples: &[f32]) -> usize {
    let samples = &samples[RATE as usize / 20..][..RATE as usize];
    let sides = samples.windows(2).map(|it| (it[0] > 0.0, it[1] > 0.0));
    sides.filter(|(before, after)| before != after).count()
}

/// How often the play routine runs in a second. It turns a channel's level
/// from full to nothing and back.
fn calls_per_second(header: &str) -> usize {
    // init: RTS. play: LDA $80; EOR #$1F; STA $80; STA $D201; RTS.
    let code = [
        0x60, 0xa5, 0x80, 0x49, 0x1f, 0x85, 0x80, 0x8d, 0x01, 0xd2, 0x60,
    ];
    let bytes = sap(&format!("{header}TYPE B/INIT 2000/PLAYER 2001"), &code);
    let (_, voices) = play(&bytes, 0, 1.1);
    turns(&voices[0])
}

#[test]
fn the_play_routine_is_called_at_the_rate_the_file_asks_for() {
    let near = |calls: usize, expected: usize| calls.abs_diff(expected) <= 1;
    assert!(near(calls_per_second(""), 50));
    assert!(near(calls_per_second("NTSC/"), 60));
    assert!(near(calls_per_second("FASTPLAY 156/"), 100));
    assert!(near(calls_per_second("FASTPLAY 78/"), 199));
    assert!(near(calls_per_second("FASTPLAY 3120/"), 5));
}

#[test]
fn the_composers_player_is_given_its_music_and_song() {
    // $2003 is called twice to get ready, and $2006 each time. The first
    // call keeps X and Y, which are the music's address.
    let mut code = vec![0; 0x40];
    code[3..9].copy_from_slice(&[0x4c, 0x10, 0x20, 0x4c, 0x30, 0x20]);
    // CMP #$70; BNE +5; STX $80; STY $81; RTS; STX $82; RTS.
    code[0x10..0x1c].copy_from_slice(&[
        0xc9, 0x70, 0xd0, 0x05, 0x86, 0x80, 0x84, 0x81, 0x60, 0x86, 0x82, 0x60,
    ]);
    // A channel for each: LDA $80; CMP #$34; BNE out; LDA $81; CMP #$12; BNE
    // out; LDA $82; STA $D200; LDA #$A8; STA $D201; out: RTS.
    code[0x30..0x40].copy_from_slice(&[
        0xa5, 0x80, 0x4c, 0x40, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]);
    code.extend([
        0xc9, 0x34, 0xd0, 0x10, 0xa5, 0x81, 0xc9, 0x12, 0xd0, 0x0a, 0xa5, 0x82, 0x8d, 0x00, 0xd2,
        0xa9, 0xa8, 0x8d, 0x01, 0xd2, 0x60,
    ]);
    let bytes = sap("SONGS 60/TYPE C/PLAYER 2000/MUSIC 1234", &code);
    let (player, _) = play(&bytes, 35, 0.2);
    let named = player.voice_pitch(0).unwrap();
    assert!(
        (named - 879.7).abs() < 1.0,
        "song 35 sets a timer of 35: {named}"
    );
}

#[test]
fn a_digital_tune_runs_on_and_is_broken_in_on() {
    // init: LDX #0; loop: INX; STX $80; CPX $80; BEQ loop; KIL. It stops if
    // its register is ever changed under it. play: LDX #$A8; STX $D201;
    // LDX #71; STX $D200; RTS.
    let code = [
        0xa2, 0x00, 0xe8, 0x86, 0x80, 0xe4, 0x80, 0xf0, 0xf9, 0x02, 0xa2, 0xa8, 0x8e, 0x01, 0xd2,
        0xa2, 0x47, 0x8e, 0x00, 0xd2, 0x60,
    ];
    let bytes = sap("TYPE D/INIT 2000/PLAYER 200A", &code);
    let (player, voices) = play(&bytes, 0, 1.5);
    assert!((player.voice_pitch(0).unwrap() - 439.8).abs() < 0.5);
    assert!((measured(&voices[0]) - 439.8).abs() < 2.0);
}

#[test]
fn a_timer_interrupt_plays_between_calls() {
    // init: aim the interrupt at $2030, start timer 1, and return.
    let mut code = vec![0xa9, 0x30, 0x8d, 0xfe, 0xff, 0xa9, 0x20, 0x8d, 0xff, 0xff];
    code.extend(writes(&[(0, 71), (9, 0), (14, 1)]));
    code.push(0x60);
    code.resize(0x30, 0xea);
    // Turn channel 2's level round, then let the timer interrupt again:
    // PHA; LDA $80; EOR #$1F; STA $80; STA $D203; LDA #0; STA $D20E; LDA #1;
    // STA $D20E; PLA; RTI.
    code.extend([
        0x48, 0xa5, 0x80, 0x49, 0x1f, 0x85, 0x80, 0x8d, 0x03, 0xd2, 0xa9, 0x00, 0x8d, 0x0e, 0xd2,
        0xa9, 0x01, 0x8d, 0x0e, 0xd2, 0x68, 0x40,
    ]);
    let bytes = sap("TYPE B/INIT 2000/PLAYER 2019", &code);
    let (_, voices) = play(&bytes, 0, 1.5);
    // Each interrupt is half a wave.
    let heard = measured(&voices[1]);
    assert!((heard - 439.8).abs() < 2.0, "{heard}");
}

#[test]
fn waiting_for_the_line_and_its_number_keeps_time() {
    // init never returns: it changes the level once a picture, when the line
    // counter comes round to 100. wait: STA $D40A; LDA $D40B; CMP #50; BNE
    // wait; LDA $80; EOR #$1F; STA $80; STA $D201; then wait for the next
    // pair of lines, and go round.
    let code = [
        0x8d, 0x0a, 0xd4, 0xad, 0x0b, 0xd4, 0xc9, 0x32, 0xd0, 0xf6, 0xa5, 0x80, 0x49, 0x1f, 0x85,
        0x80, 0x8d, 0x01, 0xd2, 0x8d, 0x0a, 0xd4, 0x8d, 0x0a, 0xd4, 0x4c, 0x00, 0x20,
    ];
    let (_, voices) = play(&sap("TYPE D/INIT 2000", &code), 0, 1.1);
    assert!(turns(&voices[0]).abs_diff(50) <= 1);
}

#[test]
fn softsynth_counts_its_time_in_memory() {
    // init: LDA #1; STA $45; LDA $B07B; wait: CMP $B07B; BEQ wait; LDA #$1F;
    // STA $D201; JMP *.
    let code = [
        0xa9, 0x01, 0x85, 0x45, 0xad, 0x7b, 0xb0, 0xcd, 0x7b, 0xb0, 0xf0, 0xfb, 0xa9, 0x1f, 0x8d,
        0x01, 0xd2, 0x4c, 0x11, 0x20,
    ];
    let (_, voices) = play(&sap("TYPE S/INIT 2000", &code), 0, 0.1);
    assert!(peak(&voices[0]) > 0.5);
}

#[test]
fn two_chips_play_one_to_each_speaker() {
    let bytes = held(
        "STEREO/",
        &[(0x00, 71), (0x01, 0xa8), (0x14, 35), (0x15, 0xa8)],
    );
    let (player, voices) = play(&bytes, 0, 0.5);
    assert_eq!(player.voice_count(), 8);
    assert!((player.voice_pitch(6).unwrap() - 879.7).abs() < 1.0);
    let loud: Vec<_> = voices.iter().map(|it| peak(it) > 0.1).collect();
    assert_eq!(loud, [true, false, false, false, false, false, true, false]);

    let mut pump = FramePump::new(SapPlayer::new(&bytes, 0, RATE).unwrap());
    pump.set_voice_muted(6, true);
    let mut out = vec![0.0; RATE as usize];
    pump.render(&mut out);
    let side = |at: usize| peak(&out.iter().skip(at).step_by(2).copied().collect::<Vec<_>>());
    assert!(side(0) > 0.1);
    assert_eq!(side(1), 0.0, "only the right chip's channel was muted");
}

#[test]
fn one_chip_plays_to_both_and_mutes_a_channel_at_a_time() {
    let bytes = held("", &[(0, 71), (1, 0xa8), (2, 35), (3, 0xa8)]);
    let mut player = SapPlayer::new(&bytes, 0, RATE).unwrap();
    assert_eq!(player.voice_count(), 4);
    let mut loudness = |muted: &[usize]| {
        for voice in 0..4 {
            player.set_voice_muted(voice, muted.contains(&voice));
        }
        let mut out = vec![0.0; player.longest_frame() * 2];
        // One frame for the filter to settle.
        for _ in 0..10 {
            FrameSource::frame(&mut player);
            player.render_frame(&mut out);
        }
        assert!(out.as_chunks::<2>().0.iter().all(|it| it[0] == it[1]));
        assert!(
            peak(player.voice_samples(0)) > 0.1,
            "a muted channel still shows"
        );
        peak(&out)
    };
    let both = loudness(&[]);
    let one = loudness(&[0]);
    assert!(one > 0.05 && one < both);
    assert!(loudness(&[0, 1]) < 0.001);
}

#[test]
fn a_song_ends_when_the_file_says() {
    let ends = |header| {
        let bytes = held(header, &[(0, 71), (1, 0xa8)]);
        SapPlayer::new(&bytes, 0, RATE).unwrap().ends_after()
    };
    assert_eq!(ends(""), None);
    assert_eq!(ends("TIME 01:02.5/"), Some(62 * 48_000 + 24_000));
    assert_eq!(ends("TIME 01:02.5 LOOP/"), None, "it goes round again");
}

#[test]
fn the_computers_own_speaker_has_a_channel_when_a_tune_uses_it() {
    // init never returns: LDX #0; loop: TXA; AND #8; STA $D01F; INX; INX;
    // LDY #60; wait: DEY; BNE wait; JMP loop.
    let code = [
        0xa2, 0x00, 0x8a, 0x29, 0x08, 0x8d, 0x1f, 0xd0, 0xe8, 0xe8, 0xa0, 0x3c, 0x88, 0xd0, 0xfd,
        0x4c, 0x02, 0x20,
    ];
    let bytes = sap("TYPE D/INIT 2000", &code);
    let (player, voices) = play(&bytes, 0, 0.5);
    assert_eq!(player.voice_count(), 5);
    let loud: Vec<_> = voices.iter().map(|it| peak(it) > 0.3).collect();
    assert_eq!(loud, [false, false, false, false, true]);
    assert_eq!(player.voice_pitch(4), None);

    let mut out = vec![0.0; RATE as usize];
    let mut pump = FramePump::new(player);
    pump.render(&mut out);
    assert!(peak(&out) > 0.05);
    pump.set_voice_muted(4, true);
    pump.render(&mut out);
    pump.render(&mut out);
    assert!(peak(&out) < 0.001);
}

#[test]
fn nobody_is_pressing_the_console_keys() {
    // init: LDA #8; STA $D01F; LDA $D01F; CMP #7; BEQ +1; KIL; RTS.
    let code = [
        0xa9, 0x08, 0x8d, 0x1f, 0xd0, 0xad, 0x1f, 0xd0, 0xc9, 0x07, 0xf0, 0x01, 0x02, 0x60,
    ];
    let bytes = sap("TYPE B/INIT 2000/PLAYER 200D", &code);
    assert!(SapPlayer::new(&bytes, 0, RATE).is_ok());
}
