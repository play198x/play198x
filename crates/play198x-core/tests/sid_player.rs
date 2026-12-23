#![cfg(feature = "sid")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use play198x_core::player::Player;
use play198x_core::player::pump::{FramePump, FrameSource};
use play198x_core::player::sid::{SidPlayer, format::SidError};

fn psid(init: u16, play: u16, load: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x7c];
    bytes[0..4].copy_from_slice(b"PSID");
    bytes[4..6].copy_from_slice(&2u16.to_be_bytes());
    bytes[6..8].copy_from_slice(&0x7cu16.to_be_bytes());
    bytes[8..10].copy_from_slice(&load.to_be_bytes());
    bytes[10..12].copy_from_slice(&init.to_be_bytes());
    bytes[12..14].copy_from_slice(&play.to_be_bytes());
    bytes[14..16].copy_from_slice(&1u16.to_be_bytes());
    bytes[16..18].copy_from_slice(&1u16.to_be_bytes());
    bytes.extend_from_slice(body);
    bytes
}

#[test]
fn callable_psid_initialises_and_renders_a_frame() {
    // init: RTS. play: write max volume at $D418, then RTS.
    let bytes = psid(
        0x1000,
        0x1001,
        0x1000,
        &[0x60, 0xa9, 0x0f, 0x8d, 0x18, 0xd4, 0x60],
    );
    let mut player = SidPlayer::new(&bytes, 0, 48_000).unwrap();
    player.frame().unwrap();
}

/// Samples in each of three frames of a tune timed by the CIA.
fn cia_frames(init: u16, play: u16, body: &[u8]) -> [usize; 3] {
    let mut bytes = psid(init, play, 0x1000, body);
    bytes[0x15] = 1; // song 1 follows the CIA
    let mut player = SidPlayer::new(&bytes, 0, 48_000).unwrap();
    std::array::from_fn(|_| {
        player.frame().unwrap();
        player.samples_per_frame()
    })
}

#[test]
fn a_cia_tune_sets_how_often_it_is_called() {
    // Left alone: 60 calls a second.
    assert_eq!(cia_frames(0x1000, 0x1000, &[0x60]), [800; 3]);

    // LDA #$31; STA $DC04; LDA #$13; STA $DC05; RTS: four calls a screen.
    let four = &[
        0xa9, 0x31, 0x8d, 0x04, 0xdc, 0xa9, 0x13, 0x8d, 0x05, 0xdc, 0x60,
    ];
    for samples in cia_frames(0x1000, 0x100a, four) {
        assert!((239..=240).contains(&samples), "{samples}");
    }
    // The same from the play routine, which the next wait already obeys.
    assert!(cia_frames(0x100a, 0x1000, four)[0] <= 240);

    // LDA #0; STA $DC04; STA $DC05; RTS: as fast as the routine can run, but
    // never without a sample.
    let none = &[0xa9, 0, 0x8d, 0x04, 0xdc, 0x8d, 0x05, 0xdc, 0x60];
    assert!(cia_frames(0x1000, 0x1008, none).iter().all(|&n| n > 0));
}

#[test]
fn mapped_rom_read_is_a_typed_refusal_but_banked_ram_is_not() {
    // LDA $E000; RTS with the default call bank maps KERNAL.
    let bytes = psid(0x1000, 0x1001, 0x1000, &[0x60, 0xad, 0x00, 0xe0, 0x60]);
    let mut player = SidPlayer::new(&bytes, 0, 48_000).unwrap();
    assert!(matches!(player.frame(), Err(SidError::NeedsRom(_))));

    // LDA #$34; STA $01; LDA $E000; RTS banks RAM under every ROM first.
    let bytes = psid(
        0x1000,
        0x1001,
        0x1000,
        &[0x60, 0xa9, 0x34, 0x85, 0x01, 0xad, 0x00, 0xe0, 0x60],
    );
    let mut player = SidPlayer::new(&bytes, 0, 48_000).unwrap();
    player.frame().unwrap();
}

#[test]
fn a_tune_that_fails_falls_silent() {
    // init: full volume. play: one DC step a frame, then a KERNAL read.
    let bytes = psid(
        0x1000,
        0x1006,
        0x1000,
        &[
            0xa9, 0x0f, 0x8d, 0x18, 0xd4, 0x60, // LDA #15; STA $D418; RTS
            0xee, 0x00, 0x20, // INC $2000
            0xad, 0x00, 0x20, // LDA $2000
            0x8d, 0x18, 0xd4, // STA $D418
            0xc9, 0x03, // CMP #3
            0xd0, 0x03, // BNE to RTS
            0xad, 0x00, 0xe0, // LDA $E000
            0x60,
        ],
    );
    let mut pump = FramePump::new(SidPlayer::new(&bytes, 0, 48_000).unwrap());
    let mut out = vec![0.0; 960 * 2];
    pump.render(&mut out);
    assert!(out.iter().any(|&sample| sample != 0.0));
    pump.render(&mut out);
    for _ in 0..2 {
        pump.render(&mut out);
    }
    assert!(pump.source().last_error().is_some());
    assert!(out.iter().all(|&sample| sample == 0.0));
}

#[test]
fn rsid_self_driven_and_missing_subtune_are_named() {
    let mut rsid = psid(0x1000, 0, 0, &[0x00, 0x10, 0x60]);
    rsid[0..4].copy_from_slice(b"RSID");
    assert!(matches!(
        SidPlayer::new(&rsid, 0, 48_000),
        Err(SidError::RsidNotSupported)
    ));
    assert!(matches!(
        SidPlayer::new(&psid(0x1000, 0, 0x1000, &[0x60]), 0, 48_000),
        Err(SidError::SelfDrivenNotSupported)
    ));
    assert!(matches!(
        SidPlayer::new(&psid(0x1000, 0x1000, 0x1000, &[0x60]), 1, 48_000),
        Err(SidError::NoSuchSong)
    ));
}

#[test]
fn each_voice_can_be_heard_named_and_muted_apart() {
    // Voice 1: a sawtooth at $1D45, near 440 Hz. Voice 2: noise.
    let mut code = vec![];
    for (register, value) in [
        (0x00, 0x45),
        (0x01, 0x1d),
        (0x05, 0x00),
        (0x06, 0xf0),
        (0x04, 0x21),
        (0x08, 0x40),
        (0x0d, 0xf0),
        (0x0b, 0x81),
        (0x18, 0x0f),
    ] {
        code.extend([0xa9, value, 0x8d, register, 0xd4]);
    }
    code.extend([0x60, 0x60]);
    let play = u16::try_from(0x1000 + code.len() - 1).unwrap();
    let bytes = psid(0x1000, play, 0x1000, &code);
    let render = |muted: &[usize]| {
        let mut pump = FramePump::new(SidPlayer::new(&bytes, 0, 48_000).unwrap());
        for &voice in muted {
            pump.set_voice_muted(voice, true);
        }
        let mut peaks = [0.0f32; 4];
        // Settle first: the chip's own filters pass a click when it starts.
        pump.render(&mut vec![0.0; 24_000 * 2]);
        let mut out = vec![0.0; 9_600 * 2];
        pump.render_with(&mut out, |voices| {
            for (peak, voice) in peaks.iter_mut().zip(voices) {
                *peak = peak.max(voice.abs());
            }
        });
        let loudest = out.iter().fold(0.0f32, |loudest, it| loudest.max(it.abs()));
        (pump, peaks, loudest)
    };
    let (pump, peaks, all) = render(&[]);
    assert!(peaks[0] > 0.3 && peaks[1] > 0.3, "{peaks:?}");
    // A silent 6581 voice still sits a little off zero.
    assert!(peaks[2] < 0.01 && peaks[3] == 0.0, "{peaks:?}");
    let pitch = |voice| pump.source().voice_pitch(voice);
    assert!((pitch(0).unwrap() - 440.0).abs() < 0.5, "{:?}", pitch(0));
    assert_eq!((pitch(1), pitch(2), pitch(3)), (None, None, None));

    let (_, _, none) = render(&[0, 1]);
    assert!(none < all / 20.0, "{none} of {all}");
}
