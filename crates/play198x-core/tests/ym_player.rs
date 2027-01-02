#![cfg(feature = "ym")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use play198x_core::metadata::ym_meta;
use play198x_core::player::Player;
use play198x_core::player::pump::{FramePump, FrameSource};
use play198x_core::player::ym::{self, YmError, YmPlayer};
use std::time::Duration;

const RATE: u32 = 48_000;

struct Tune {
    name: &'static [u8; 4],
    clock: u32,
    rate: u16,
    loop_frame: u32,
    /// Drums as 4-bit volumes.
    drums: Vec<Vec<u8>>,
    frames: Vec<[u8; 16]>,
}

impl Tune {
    fn new(frames: Vec<[u8; 16]>) -> Self {
        Self {
            name: b"YM6!",
            clock: 2_000_000,
            rate: 50,
            loop_frame: 0,
            drums: Vec::new(),
            frames,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = [&self.name[..], b"LeOnArD!"].concat();
        bytes.extend((self.frames.len() as u32).to_be_bytes());
        bytes.extend(4_u32.to_be_bytes());
        bytes.extend((self.drums.len() as u16).to_be_bytes());
        bytes.extend(self.clock.to_be_bytes());
        bytes.extend(self.rate.to_be_bytes());
        bytes.extend(self.loop_frame.to_be_bytes());
        bytes.extend([0, 0]);
        for drum in &self.drums {
            bytes.extend((drum.len() as u32).to_be_bytes());
            bytes.extend(drum);
        }
        bytes.extend(b"Title\0Author\0Comment\0");
        bytes.extend(self.frames.iter().flatten());
        bytes
    }

    fn play(&self) -> FramePump<YmPlayer> {
        FramePump::new(YmPlayer::new(&self.bytes(), RATE).unwrap())
    }
}

/// Everything off, and the envelope left alone.
fn quiet() -> [u8; 16] {
    let mut frame = [0; 16];
    (frame[7], frame[13]) = (0x3F, 0xFF);
    frame
}

/// Voice 0 plays a square wave with this period: 284 is A-4 on an ST.
fn note(period: u16) -> [u8; 16] {
    let mut frame = quiet();
    [frame[0], frame[1]] = period.to_le_bytes();
    (frame[7], frame[8]) = (0x3E, 15);
    frame
}

/// The left channel of the next `frames` output frames.
fn listen(pump: &mut FramePump<YmPlayer>, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    assert_eq!(pump.render(&mut out), frames);
    assert!(
        out.as_chunks::<2>()
            .0
            .iter()
            .all(|[left, right]| left == right)
    );
    out.into_iter().step_by(2).collect()
}

/// Where a wave rises past its middle, having been a little way below it.
fn rises(wave: &[f32]) -> Vec<usize> {
    let (low, high) = wave.iter().fold((f32::MAX, f32::MIN), |(low, high), &it| {
        (low.min(it), high.max(it))
    });
    assert!(high - low > 0.05, "silent: {low} to {high}");
    let middle = f32::midpoint(low, high);
    let mut ready = false;
    let rises = wave.iter().enumerate().filter(|&(_, &it)| {
        let rises = ready && it > middle;
        ready = !rises && (ready || it < middle - (high - low) / 10.0);
        rises
    });
    rises.map(|(at, _)| at).collect()
}

/// How often a wave rises, in hertz.
fn pitch(wave: &[f32]) -> f32 {
    rises(wave).len() as f32 * RATE as f32 / wave.len() as f32
}

fn loudest(wave: &[f32]) -> f32 {
    wave.iter().fold(0.0, |most, it| it.abs().max(most))
}

#[track_caller]
fn assert_near(value: f32, expected: f32) {
    assert!(
        (value / expected - 1.0).abs() < 0.02,
        "{value}, not {expected}"
    );
}

#[test]
fn plays_a_note_at_the_pitch_its_clock_gives() {
    for (clock, expected) in [(2_000_000, 440.1), (1_000_000, 220.1)] {
        let mut tune = Tune::new(vec![note(284); 50]);
        tune.clock = clock;
        let mut pump = tune.play();
        assert_near(pitch(&listen(&mut pump, RATE as usize)), expected);
        let player = pump.source();
        assert_near(player.voice_pitch(0).unwrap(), expected);
        assert_eq!([1, 2, 3].map(|voice| player.voice_pitch(voice)), [None; 3]);
        assert!(loudest(player.voice_samples(0)) > 0.3);
        assert_eq!(loudest(player.voice_samples(1)), 0.0);
        assert!(player.voice_samples(3).is_empty());
    }
}

#[test]
fn keeps_time_at_any_frame_rate_and_loops() {
    // 48,000 does not divide by 70, so frames take turns at being longer.
    let mut tune = Tune::new(vec![note(284); 70]);
    tune.rate = 70;
    tune.loop_frame = 35;
    tune.frames[34..].fill(note(142));
    tune.frames[69] = quiet();
    let mut pump = tune.play();
    let wave = listen(&mut pump, RATE as usize * 2);
    // One silent frame just before each second, then half a second.
    let silent = |at: usize| loudest(&wave[at - 200..at - 10]) < 0.1;
    assert!(silent(48_000) && silent(72_000) && silent(96_000));
    assert!(!silent(47_000) && !silent(60_000));
    assert_near(pitch(&wave[..23_000]), 440.1);
    assert_near(pitch(&wave[49_000..71_000]), 880.3);

    let timing = ym::timing(pump.source().ym());
    assert_eq!(timing.duration, Duration::from_secs(1));
    assert_eq!(timing.loop_start, Some(Duration::from_millis(500)));
    assert_eq!(
        timing.within(Duration::from_millis(1_250)),
        Duration::from_millis(750)
    );
}

/// Voice 0 follows the envelope, with its tone off.
fn envelope(period: u16, shape: u8) -> [u8; 16] {
    let mut frame = quiet();
    frame[8] = 0x10;
    [frame[11], frame[12]] = period.to_le_bytes();
    frame[13] = shape;
    frame
}

#[test]
fn an_envelope_runs_on_until_its_shape_is_written_again() {
    // A single fall that takes 0.512 seconds.
    let fall = envelope(4_000, 0);
    let mut on = fall;
    on[13] = 0xFF;
    let level = |rest| {
        let mut frames = vec![rest; 20];
        frames[0] = fall;
        let mut pump = Tune::new(frames).play();
        listen(&mut pump, 48_000 * 19 / 50);
        // The filter hides a held level, so look at the note instead.
        let mut tone = Tune::new(vec![]);
        tone.frames = vec![rest; 20];
        tone.frames[0] = fall;
        for frame in &mut tone.frames {
            [frame[0], frame[1]] = 284_u16.to_le_bytes();
            frame[7] = 0x3E;
        }
        let wave = listen(&mut tone.play(), 48_000 * 19 / 50);
        loudest(&wave[wave.len() - 480..])
    };
    assert!(level(on) < 0.05, "{}", level(on));
    assert!(level(fall) > 0.1, "{}", level(fall));
}

#[test]
fn a_fast_envelope_is_a_note() {
    // 2 MHz / 256 / 71 is a sawtooth at 110 Hz. The triangle is half that.
    for (shape, expected) in [(8, 110.0), (10, 55.0)] {
        let mut frames = vec![envelope(71, 0xFF); 50];
        frames[0][13] = shape;
        let mut pump = Tune::new(frames).play();
        assert_near(pitch(&listen(&mut pump, 48_000)), expected);
        assert_near(pump.source().voice_pitch(0).unwrap(), expected);
    }
}

/// Add an effect to a frame: its code, its timer's divider code and count.
fn effect(mut frame: [u8; 16], code: u8, divider: u8, count: u8) -> [u8; 16] {
    frame[1] |= code;
    frame[6] |= divider << 5;
    frame[14] = count;
    frame
}

#[test]
fn a_sid_voice_switches_its_volume_on_a_timer() {
    // Tone off, so only the timer makes a sound. 2,457,600 / 64 / 48 is 800
    // switches a second, which is 400 waves.
    let mut held = quiet();
    held[8] = 15;
    let mut pump = Tune::new(vec![effect(held, 0x10, 5, 48); 50]).play();
    let wave = listen(&mut pump, 48_000);
    assert_near(pitch(&wave), 400.0);
    // It is one steady wave, whatever the frame rate.
    assert!(
        rises(&wave)
            .windows(2)
            .all(|it| (118..=122).contains(&(it[1] - it[0])))
    );

    // It stops when frames stop asking for it.
    let mut frames = vec![held; 20];
    frames[0] = effect(held, 0x10, 5, 48);
    let wave = listen(&mut Tune::new(frames).play(), 9_600);
    assert!(loudest(&wave[4_800..]) < 0.05);
}

#[test]
fn a_sync_buzzer_restarts_the_envelope_on_a_timer() {
    // Slow by itself: a fall of a tenth of a second. Restarted 300 times a
    // second, which is 2,457,600 / 64 / 128.
    let mut frame = envelope(100, 0xFF);
    frame[8] = 0x10;
    let mut buzz = effect(frame, 0xD0, 5, 128);
    buzz[11..13].copy_from_slice(&[26, 0]);
    let mut pump = Tune::new(vec![buzz; 50]).play();
    assert_near(pitch(&listen(&mut pump, 48_000)), 300.0);
}

#[test]
fn a_drum_plays_once_without_the_tone() {
    // Eight steps from quiet to loud, 2,457,600 / 64 / 48 to the second: 100 waves
    // a second for a tenth of a second.
    let drum = [0, 0, 0, 0, 15, 15, 15, 15].repeat(10);
    let mut hit = effect(note(20), 0x50, 5, 48);
    hit[8] = 0;
    let mut after = note(284);
    after[8] = 15;
    let mut frames = vec![after; 25];
    frames[0] = hit;
    let mut tune = Tune::new(frames);
    tune.drums = vec![drum];
    let mut pump = tune.play();
    let wave = listen(&mut pump, 24_000);
    assert_near(pitch(&wave[..4_800]), 100.0);
    // None of the tone comes through: the wave is flat between its steps.
    let steps = wave[..4_700]
        .windows(2)
        .filter(|it| (it[1] - it[0]).abs() > 0.05);
    assert!(steps.count() <= 40, "two samples a step at most");
    assert_near(pitch(&wave[5_000..]), 440.1);
    assert_near(pump.source().voice_pitch(0).unwrap(), 440.1);
}

#[test]
fn a_tone_too_high_to_hear_is_silent() {
    // Period 0 is 125 kHz. Anything left of it would be a whine.
    for rate in [44_100, 48_000] {
        let bytes = Tune::new(vec![note(0); 50]).bytes();
        let mut pump = FramePump::new(YmPlayer::new(&bytes, rate).unwrap());
        let wave = listen(&mut pump, rate as usize);
        // The start holds the step up to the tone's middle level.
        let left = loudest(&wave[rate as usize / 2..]);
        assert!(left < 0.001, "{left} at {rate}");
    }
}

#[test]
fn a_drum_the_file_lacks_is_silent() {
    // YM2 gives a drum's number in place of voice 2's volume. This is drum 15,
    // with a tone that must not be heard for the two frames it starts in.
    let mut frames = [[0_u8; 14]; 10];
    for (index, frame) in frames.iter_mut().enumerate() {
        [frame[4], frame[5]] = 284_u16.to_le_bytes();
        (frame[7], frame[13]) = (0x3B, 0xFF);
        frame[10] = if (4..6).contains(&index) { 0x8F } else { 15 };
    }
    let mut bytes = b"YM2!".to_vec();
    bytes.extend((0..14).flat_map(|register| frames.iter().map(move |it| it[register])));
    let mut pump = FramePump::new(YmPlayer::new(&bytes, RATE).unwrap());
    let mut heard = Vec::new();
    let mut named = Vec::new();
    for _ in 0..10 {
        // A frame is 960 samples. Steps show a tone, and the filter none.
        let wave = listen(&mut pump, 960);
        let steps = wave.windows(2).filter(|it| (it[1] - it[0]).abs() > 0.05);
        heard.push(steps.count() > 4);
        named.push(pump.source().voice_pitch(2).is_some());
    }
    let expected = [true, true, true, true, false, false, true, true, true, true];
    assert_eq!(heard, expected);
    assert_eq!(named, expected);
}

#[test]
fn seeks_to_a_frame() {
    let mut frames = vec![note(284); 100];
    frames[50..].fill(note(142));
    let mut pump = Tune::new(frames).play();
    listen(&mut pump, 1_000);
    assert_eq!(pump.seek(72_500), 72_000);
    assert_eq!(pump.elapsed_frames(), 72_000);
    assert_near(pitch(&listen(&mut pump, 9_600)), 880.3);
    assert_eq!(pump.elapsed_frames(), 81_600);
    assert_eq!(pump.seek(0), 0);
    assert_near(pitch(&listen(&mut pump, 9_600)), 440.1);
    // Past the end is the last frame, then round again.
    assert_eq!(pump.seek(u64::MAX), 99 * 960);
    assert_near(pitch(&listen(&mut pump, 960 + 24_000)[1_500..]), 440.1);
}

#[test]
fn a_seek_finds_the_envelope_that_was_running() {
    let mut frames = vec![envelope(71, 0xFF); 50];
    frames[0][13] = 8;
    let mut pump = Tune::new(frames).play();
    pump.seek(24_000);
    assert_near(pitch(&listen(&mut pump, 24_000)), 110.0);
}

#[test]
fn a_muted_voice_plays_on_unheard() {
    let mut pump = Tune::new(vec![note(284); 50]).play();
    pump.set_voice_muted(0, true);
    assert_eq!(loudest(&listen(&mut pump, 4_800)), 0.0);
    assert!(loudest(pump.source().voice_samples(0)) > 0.3);
    pump.set_voice_muted(0, false);
    assert!(loudest(&listen(&mut pump, 4_800)) > 0.1);
}

#[test]
fn describes_a_tune() {
    let tune = Tune::new(vec![quiet(); 100]);
    let meta = ym_meta(&ym::parse(&tune.bytes()).unwrap());
    assert_eq!(
        [meta.version, &meta.title, &meta.author, &meta.comment],
        ["YM6", "Title", "Author", "Comment"]
    );
    assert_eq!(meta.timing.duration, Duration::from_secs(2));
    assert!(!meta.lacks_drums);

    // Two YM2 frames, whose volumes for voice 2 ask for a drum.
    let mut bytes = b"YM2!".to_vec();
    bytes.extend((0..28).map(|at| if at / 2 == 10 { 0x81 } else { 0 }));
    let meta = ym_meta(&ym::parse(&bytes).unwrap());
    assert!(meta.lacks_drums && meta.title.is_empty());
}

#[test]
fn refuses_what_it_cannot_play() {
    let error = |bytes: &[u8]| YmPlayer::new(bytes, RATE).err().unwrap();
    assert_eq!(error(b"not a tune"), YmError::NotYm);
    assert_eq!(error(b"MIX1LeOnArD!"), YmError::Unsupported("MIX1"));
    let mut tune = Tune::new(vec![quiet(); 4]);
    let whole = tune.bytes();
    assert_eq!(error(&whole[..whole.len() - 1]), YmError::Truncated);
    for (clock, rate) in [
        (400_000, 50),
        (9_000_000, 50),
        (2_000_000, 9),
        (2_000_000, 1_001),
    ] {
        (tune.clock, tune.rate) = (clock, rate);
        assert_eq!(error(&tune.bytes()), YmError::BadTiming);
    }
    // Any sample rate is survivable.
    (tune.clock, tune.rate) = (500_000, 1_000);
    for rate in [0, 1, 7, 500_000, u32::MAX] {
        let mut pump = FramePump::new(YmPlayer::new(&tune.bytes(), rate).unwrap());
        listen(&mut pump, 100);
        pump.seek(3);
        listen(&mut pump, 100);
    }
}
