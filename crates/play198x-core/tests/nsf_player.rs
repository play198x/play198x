#![cfg(feature = "nsf")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use play198x_core::metadata::nsf_meta;
use play198x_core::player::Player;
use play198x_core::player::nsf::{
    NsfPlayer,
    format::{NsfError, Region, parse},
};
use play198x_core::player::pump::{FramePump, FrameSource, VOICES};

const RATE: u32 = 48_000;

/// A tune loaded at $8000 whose init routine is its first byte.
fn nsf(play: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 0x80];
    bytes[..5].copy_from_slice(b"NESM\x1a");
    bytes[5] = 1;
    bytes[6] = 3;
    bytes[7] = 2;
    bytes[8..10].copy_from_slice(&0x8000u16.to_le_bytes());
    bytes[10..12].copy_from_slice(&0x8000u16.to_le_bytes());
    bytes[12..14].copy_from_slice(&play.to_le_bytes());
    bytes[0x0e..0x12].copy_from_slice(b"Tune");
    bytes[0x2e..0x31].copy_from_slice(b"<?>");
    bytes[0x4e..0x52].copy_from_slice(b"1985");
    bytes[0x6e..0x70].copy_from_slice(&16_666u16.to_le_bytes());
    bytes[0x78..0x7a].copy_from_slice(&20_000u16.to_le_bytes());
    bytes.extend_from_slice(body);
    bytes
}

/// LDA #value; STA address, for each pair.
fn writes(pairs: &[(u16, u8)]) -> Vec<u8> {
    pairs
        .iter()
        .flat_map(|&(address, value)| {
            let [low, high] = address.to_le_bytes();
            [0xa9, value, 0x8d, low, high]
        })
        .collect()
}

/// Both pulses and the triangle held on one note, then RTS; play is that RTS.
fn chord() -> Vec<u8> {
    let mut body = writes(&[
        (0x4000, 0xbf),
        (0x4002, 0xfd),
        (0x4003, 0x00),
        (0x4004, 0xbf),
        (0x4006, 0x7e),
        (0x4007, 0x00),
        (0x4008, 0xff),
        (0x400a, 0xfd),
        (0x400b, 0x00),
    ]);
    let play = 0x8000 + body.len() as u16;
    body.push(0x60);
    nsf(play, &body)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, it| peak.max(it.abs()))
}

#[test]
fn the_header_says_what_the_tune_is() {
    let file = parse(&nsf(0x8000, &[0x60])).unwrap();
    assert_eq!((file.songs, file.start_song), (3, 2));
    assert_eq!(file.region, Region::Ntsc);
    assert!(!file.is_banked());
    let meta = nsf_meta(&file);
    assert_eq!(meta.title, "Tune");
    assert_eq!(meta.author, "", "<?> means unknown");
    assert_eq!(meta.copyright, "1985");
    assert_eq!(meta.start_song, 1);
}

#[test]
fn headers_that_cannot_be_played_are_refused_by_name() {
    let refuse = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = nsf(0x8000, &[0x60]);
        change(&mut bytes);
        NsfPlayer::new(&bytes, 0, RATE).err().unwrap()
    };
    assert_eq!(refuse(&|it| it[0] = b'X'), NsfError::NotNsf);
    assert_eq!(refuse(&|it| it.truncate(0x80)), NsfError::Truncated);
    assert_eq!(refuse(&|it| it.truncate(0x20)), NsfError::Truncated);
    assert_eq!(refuse(&|it| it[5] = 3), NsfError::UnsupportedVersion(3));
    assert!(matches!(
        refuse(&|it| it[6] = 0),
        NsfError::InvalidHeader(_)
    ));
    assert!(matches!(
        refuse(&|it| it[9] = 0x10),
        NsfError::InvalidHeader(_)
    ));
    let nsf2 = refuse(&|it| {
        it[5] = 2;
        it[0x7c] = 0x10;
    });
    assert!(matches!(nsf2, NsfError::UnsupportedFeature(_)));

    let chips = refuse(&|it| it[0x7b] = 0b1001);
    assert_eq!(
        chips,
        NsfError::NeedsChips(vec!["Konami VRC6", "Nintendo MMC5"])
    );
    assert!(chips.to_string().contains("Konami VRC6 and Nintendo MMC5"));

    let bytes = nsf(0x8000, &[0x60]);
    let error = NsfPlayer::new(&bytes, 3, RATE).err();
    assert_eq!(error, Some(NsfError::NoSuchSong));
}

#[test]
fn a_tune_is_called_as_often_as_it_asks() {
    // init: RTS. play: INC $00; RTS.
    let samples = |region: u8| {
        let mut bytes = nsf(0x8001, &[0x60, 0xe6, 0x00, 0x60]);
        bytes[0x7a] = region;
        let mut player = NsfPlayer::new(&bytes, 0, RATE).unwrap();
        (0..100)
            .map(|_| {
                player.frame().unwrap();
                player.samples_per_frame()
            })
            .sum::<usize>()
    };
    // 100 calls at 16,666 us, and at the PAL header's 20,000.
    assert!(samples(0).abs_diff(79_997) <= 2, "{}", samples(0));
    assert!(samples(1).abs_diff(96_000) <= 2, "{}", samples(1));
    assert_eq!(samples(2), samples(0), "a tune for both plays as NTSC");
}

#[test]
fn the_song_and_the_machine_reach_the_init_routine() {
    // init: STA $4011 with the song number * 32, then RTS.
    let level = |song: usize| {
        let body = [0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x8d, 0x11, 0x40, 0x60];
        let mut player = NsfPlayer::new(&nsf(0x8008, &body), song, RATE).unwrap();
        player.frame().unwrap();
        peak(player.voice_samples(4))
    };
    assert_eq!(level(0), 0.0);
    assert!(level(2) > level(1) && level(1) > 0.1, "{}", level(1));
}

#[test]
fn banks_can_be_set_by_the_header_and_switched_by_the_tune() {
    // Four banks, each starting with its own number * 32. The first holds the
    // program, a little way in. init: read the bank shown at $9000 and play
    // it as a level; play: show bank 3 there, and do the same.
    let mut body = vec![0; 0x4000];
    for bank in 0..4 {
        body[bank * 0x1000] = bank as u8 * 32;
    }
    let mut code = vec![0xad, 0x00, 0x90, 0x8d, 0x11, 0x40, 0x60];
    code.extend(writes(&[(0x5ff9, 3)]));
    code.extend([0xad, 0x00, 0x90, 0x8d, 0x11, 0x40, 0x60]);
    body[0x10..0x10 + code.len()].copy_from_slice(&code);
    let mut bytes = nsf(0x8017, &body);
    bytes[10] = 0x10;
    bytes[0x70..0x74].copy_from_slice(&[0, 1, 2, 3]);

    let step = |player: &mut NsfPlayer| {
        player.frame().unwrap();
        peak(player.voice_samples(4))
    };
    let mut player = NsfPlayer::new(&bytes, 0, RATE).unwrap();
    // The level goes from 32 to 96, a step of half the range.
    let switched = step(&mut player);
    assert!(switched > 0.4, "{switched}");
    // And holds there: the same bank, the same level.
    for _ in 0..10 {
        step(&mut player);
    }
    let held = step(&mut player);
    assert!(held < 0.1, "{held}");
}

#[test]
fn a_sample_is_fetched_from_the_tune() {
    // $FF bytes at $C000 climb the sample channel's level to the top.
    let mut body = writes(&[(0x4010, 0x0f), (0x4012, 0), (0x4013, 0x01), (0x4015, 0x10)]);
    let play = 0x8000 + body.len() as u16;
    body.push(0x60);
    body.resize(0x4000, 0);
    body.resize(0x4100, 0xff);
    let mut player = NsfPlayer::new(&nsf(play, &body), 0, RATE).unwrap();
    player.frame().unwrap();
    let level = peak(player.voice_samples(4));
    assert!(level > 0.2, "{level}");
}

#[test]
fn a_routine_that_never_returns_is_left_running() {
    // init waits for ever, as some games do; play: JMP to itself.
    let mut body = writes(&[(0x4000, 0xbf), (0x4002, 0xfd), (0x4003, 0)]);
    let here = 0x8000 + body.len() as u16;
    let [low, high] = here.to_le_bytes();
    body.extend([0x4c, low, high]);
    let mut player = NsfPlayer::new(&nsf(here, &body), 0, RATE).unwrap();
    for _ in 0..10 {
        player.frame().unwrap();
        assert!(peak(player.voice_samples(0)) > 0.1);
    }
}

#[test]
fn a_tune_that_stops_the_processor_falls_silent() {
    // $02 stops a 6502 for good.
    let stopped = NsfPlayer::new(&nsf(0x8000, &[0x02]), 0, RATE).err();
    assert_eq!(stopped, Some(NsfError::Stopped));

    let mut bytes = chord();
    bytes.push(0x02);
    let play = 0x8000 + (bytes.len() - 0x81) as u16;
    bytes[12..14].copy_from_slice(&play.to_le_bytes());
    let mut pump = FramePump::new(NsfPlayer::new(&bytes, 0, RATE).unwrap());
    let mut out = vec![0.0; 9_600];
    pump.render(&mut out);
    assert_eq!(pump.source().last_error(), Some(&NsfError::Stopped));
    pump.render(&mut out);
    assert_eq!(peak(&out), 0.0);
}

#[test]
fn each_voice_can_be_heard_named_and_muted_apart() {
    let mut player = NsfPlayer::new(&chord(), 0, RATE).unwrap();
    for _ in 0..4 {
        player.frame().unwrap();
    }
    let loud: Vec<bool> = (0..VOICES)
        .map(|voice| peak(player.voice_samples(voice)) > 0.05)
        .collect();
    assert_eq!(loud, [true, true, true, false, false]);

    // 1,789,773 Hz / 16 / 254, / 16 / 127 and / 32 / 254.
    for (voice, hz) in [440.4, 880.8, 220.2].into_iter().enumerate() {
        let pitch = player.voice_pitch(voice).unwrap();
        assert!((pitch - hz).abs() < 0.1, "voice {voice}: {pitch}");
    }
    assert_eq!(player.voice_pitch(3), None);
    assert_eq!(player.voice_pitch(4), None);

    for voice in 0..VOICES {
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
