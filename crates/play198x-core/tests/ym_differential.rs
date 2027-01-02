#![cfg(feature = "ym")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Comparing with AtariAudio, a player by the author of the YM format:
//! `ATARIAUDIO2WAV=/path/to/AtariAudio2Wav PLAY198X_YM=/path/to/ym cargo test --release -p play198x-core --features ym --test ym_differential -- --ignored --nocapture`
//!
//! `tests/README.md` says what is compared, how closely, and why. Neither the
//! player nor the tunes are in the repository. It only writes files here, so
//! nothing is heard.

use format198x_atari_st_ym::{Effect, Version, Ym};
use play198x_core::container::Container;
use play198x_core::player::pump::FrameSource;
use play198x_core::player::ym::{self, YmPlayer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const RATE: u32 = 48_000;
const VOICES: usize = 3;
/// Half a minute of most tunes.
const FRAMES: usize = 1_500;
/// Windows a second: 3 frames of most tunes.
const WINDOWS: u16 = 17;
/// The longest delay that [`character`] tries: a cycle of a 100 Hz note.
const LAG: usize = 480;
/// Quieter than this is silence, in decibels: a hundredth of full level.
const QUIET: f32 = -45.0;

const WORKERS: usize = 3;

/// The start of a tune with two of its voices silenced, as a file. Both
/// players then play the same bytes, and neither needs to take its mix apart.
///
/// A SID voice's own tone is silenced too, which leaves the timer's, and so is
/// the tone of a voice with a fast envelope. The two have almost the same pitch,
/// so how they sound together depends on where each started, and no file says
/// that.
fn alone(ym: &Ym, voice: usize) -> Vec<u8> {
    let frames: Vec<[u8; 16]> = (0..ym.frames.len().min(FRAMES))
        .map(|at| {
            let mut frame = ym.frames[at];
            if matches!(kind(ym, at, voice), Kind::Sid | Kind::Buzz) {
                frame[7] |= 0b1001 << voice;
            }
            for other in (0..VOICES).filter(|&it| it != voice) {
                // Above the volume are bits of an effect's timer, or the sign
                // of a YM2 drum.
                frame[8 + other] &= if ym.version == Version::Ym2 { 0 } else { 0xE0 };
            }
            for register in [1, 3] {
                if usize::from(frame[register] >> 4 & 3) != voice + 1 {
                    frame[register] &= 0x0F;
                }
            }
            frame
        })
        .collect();
    let registers = |count: usize| {
        let rows = (0..count).flat_map(|register| frames.iter().map(move |it| it[register]));
        rows.collect::<Vec<u8>>()
    };
    let name = match ym.version {
        Version::Ym2 => b"YM2!",
        Version::Ym5 => b"YM5!",
        Version::Ym6 => b"YM6!",
        _ => b"YM3!",
    };
    if !matches!(ym.version, Version::Ym5 | Version::Ym6) {
        return [name.to_vec(), registers(14)].concat();
    }
    let mut file = [&name[..], b"LeOnArD!"].concat();
    file.extend((frames.len() as u32).to_be_bytes());
    file.extend((1 | u32::from(ym.drums_are_levels) << 2).to_be_bytes());
    file.extend((ym.drums.len() as u16).to_be_bytes());
    file.extend(ym.clock.to_be_bytes());
    file.extend(ym.rate.to_be_bytes());
    file.extend([0; 6]);
    for drum in &ym.drums {
        file.extend((drum.len() as u32).to_be_bytes());
        file.extend(drum);
    }
    file.extend([0; 3]);
    file.extend(registers(16));
    file.extend(b"End!");
    file
}

fn ours(file: &[u8], frames: usize) -> Vec<Vec<f32>> {
    let mut player = YmPlayer::new(file, RATE).unwrap();
    let mut out = vec![0.0; player.longest_frame() * 2];
    let mut next = || {
        player.frame();
        let count = player.render_frame(&mut out);
        out[..count * 2].iter().step_by(2).copied().collect()
    };
    sharpened((0..frames).map(|_| next()).collect())
}

/// What AtariAudio makes of a file, a frame at a time. It runs at the real
/// machine's 50.05 pictures a second, and drops the part of a sample left over.
fn theirs(file: &[u8], rate: u16) -> Vec<Vec<f32>> {
    static FILES: AtomicUsize = AtomicUsize::new(0);
    let number = FILES.fetch_add(1, Ordering::Relaxed);
    let player = std::env::var_os("ATARIAUDIO2WAV").expect("ATARIAUDIO2WAV names the program");
    let folder = std::env::temp_dir();
    let name = format!("play198x-ym-{}-{number}", std::process::id());
    let (tune, wav) = (
        folder.join(format!("{name}.ym")),
        folder.join(format!("{name}.wav")),
    );
    std::fs::write(&tune, file).unwrap();
    let status = Command::new(player)
        .args([&tune, &wav])
        .stdout(Stdio::null())
        .status()
        .expect("AtariAudio2Wav should start");
    let sound = std::fs::read(&wav);
    for path in [&tune, &wav] {
        let _ = std::fs::remove_file(path);
    }
    assert!(status.success());
    let sound = sound.unwrap();
    let data = sound.windows(4).position(|it| it == b"data").unwrap() + 8;
    let samples: Vec<f32> = sound[data..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|it| f32::from(i16::from_le_bytes(*it)) / 32_768.0)
        .collect();
    let frame = u64::from(RATE) * 313 * 512 * 50 / (u64::from(rate) * 8_021_247);
    let frames = samples.chunks_exact(frame as usize);
    sharpened(frames.map(<[f32]>::to_vec).collect())
}

/// Take away what is below about 300 Hz, twice over.
///
/// A voice only goes up from silence, so each change of its volume moves its
/// middle. The two players settle from that in different ways, neither of them
/// the machine's, and for a fading note the step would be most of the sound.
/// The note itself stays, as a square wave is rich in higher harmonics.
fn sharpened(mut frames: Vec<Vec<f32>>) -> Vec<Vec<f32>> {
    let keep = (-2.0 * std::f32::consts::PI * 300.0 / RATE as f32).exp();
    for _ in 0..2 {
        let (mut before, mut level) = (0.0, 0.0);
        for sample in frames.iter_mut().flatten() {
            level = keep * (level + *sample - before);
            before = std::mem::replace(sample, level);
        }
    }
    frames
}

/// A sound with its middle at zero.
fn centred(frames: &[Vec<f32>]) -> Vec<f32> {
    let samples = frames.concat();
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    samples.into_iter().map(|it| it - mean).collect()
}

fn decibels(samples: &[f32]) -> f32 {
    let power = samples.iter().map(|it| it * it).sum::<f32>() / samples.len() as f32;
    10.0 * power.max(1e-10).log10()
}

/// What a sound is like, whatever part of its cycle it starts at: how well it
/// matches itself a little later, for every delay up to [`LAG`].
fn character(samples: &[f32]) -> Vec<f32> {
    (1..=LAG)
        .map(|lag| {
            samples
                .iter()
                .zip(&samples[lag..])
                .map(|(a, b)| a * b)
                .sum()
        })
        .collect()
}

/// How alike two sounds are, up to 1. Level makes no difference.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (a, b) = (character(a), character(b));
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    dot(&a, &b) / (dot(&a, &a) * dot(&b, &b)).sqrt().max(1e-12)
}

/// What a voice does in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Tone,
    Noise,
    /// An envelope fast enough to be a note of its own.
    Buzz,
    Sid,
    Drum,
    /// Nothing, or something that can't be compared: a period too short to
    /// hear, a drum that isn't in the file, or an effect that neither player
    /// has.
    Other,
}

impl Kind {
    /// How far apart the levels may be in decibels, and how alike the sounds
    /// have to be.
    fn tolerances(self) -> (f32, f32) {
        match self {
            // A short window of noise is random, so only its level compares.
            Self::Noise => (1.5, 0.0),
            // AtariAudio has 16 levels for the envelope where the chip has 32.
            Self::Buzz => (4.0, 0.7),
            _ => (1.5, 0.9),
        }
    }
}

/// What a voice's digital effect is, or [`Kind::Tone`] for none.
fn effect(ym: &Ym, at: usize, voice: usize) -> Kind {
    let effects = ym.frame(at).unwrap().effects;
    let kinds = effects.into_iter().flatten().map(|it| {
        let (on, kind) = match it {
            Effect::Sid { voice, .. } => (voice, Kind::Sid),
            Effect::Drum { voice, .. } => (voice, Kind::Drum),
            Effect::SinusSid { voice, .. } | Effect::SyncBuzzer { voice, .. } => {
                (voice, Kind::Other)
            }
            _ => (2, Kind::Other),
        };
        if usize::from(on) == voice {
            kind
        } else {
            Kind::Tone
        }
    });
    kinds.max().unwrap_or(Kind::Tone)
}

fn kind(ym: &Ym, at: usize, voice: usize) -> Kind {
    let registers = &ym.frames[at];
    let word = |at: usize| u16::from_le_bytes([registers[at], registers[at + 1]]);
    let period = word(voice * 2) & 0xFFF;
    let sounds = |bit: usize| registers[7] >> (voice + bit) & 1 == 0;
    let envelope = registers[8 + voice] & 16 != 0;
    match effect(ym, at, voice) {
        // AtariAudio leaves out the noise of a voice whose period is 0.
        Kind::Tone if period == 0 || sounds(0) && period < 8 => Kind::Other,
        Kind::Tone if sounds(3) => Kind::Noise,
        Kind::Tone if envelope && word(11) < 512 => Kind::Buzz,
        kind => kind,
    }
}

/// Whether a voice has been told to make no sound.
fn silent(ym: &Ym, at: usize, voice: usize) -> bool {
    let registers = &ym.frames[at];
    registers[8 + voice] & 31 == 0 || registers[7] >> voice & 0b1001 == 0b1001
}

/// How much louder ours is at each volume, in decibels. The two players don't
/// have the same full level, and AtariAudio's steps are as measured on a real
/// machine, where ours are the data sheet's.
fn scale() -> [f32; 16] {
    std::array::from_fn(|volume| {
        let mut frame = [0_u8; 14];
        // A 1 kHz tone on the first voice.
        (frame[0], frame[7], frame[8]) = (125, 0x3E, volume.max(1) as u8);
        let registers = (0..14).flat_map(|register| [frame[register]; 50]);
        let file: Vec<u8> = b"YM3!".iter().copied().chain(registers).collect();
        let level = |sound: Vec<Vec<f32>>| decibels(&centred(&sound[20..40]));
        level(ours(&file, 50)) - level(theirs(&file, 50))
    })
}

/// The volume that the level in a frame mostly depends on.
fn volume(ym: &Ym, at: usize, voice: usize) -> usize {
    let volume = ym.frames[at][8 + voice];
    if volume & 16 != 0 || effect(ym, at, voice) == Kind::Drum {
        15
    } else {
        usize::from(volume & 15)
    }
}

/// How one voice compares in the windows where it does one kind of thing.
struct Heard {
    voice: usize,
    kind: Kind,
    /// How much louder ours is than [`scale`] says, in decibels.
    level: f32,
    likeness: f32,
}

fn median(values: &mut [f32]) -> f32 {
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

fn compare(path: &Path, scale: &[f32; 16]) -> Vec<Heard> {
    let container = Container::open(path).unwrap();
    let entry = &container.entries().unwrap()[0].path;
    let ym = ym::parse(&container.read(entry).unwrap()).unwrap();
    let window = usize::from(ym.rate.div_ceil(WINDOWS));
    let mut heard = Vec::new();
    for voice in 0..VOICES {
        let file = alone(&ym, voice);
        let theirs = theirs(&file, ym.rate);
        let ours = ours(&file, ym.frames.len().min(FRAMES));
        let mut kinds: BTreeMap<Kind, (Vec<f32>, Vec<f32>)> = BTreeMap::new();
        for at in (0..ours.len().min(theirs.len()).saturating_sub(window)).step_by(window) {
            // The filter that takes constant levels away takes its time, so the
            // window before counts as well.
            let before = at.saturating_sub(window);
            let kind = (before..at + window).map(|at| kind(&ym, at, voice)).max();
            let (a, b) = (
                centred(&ours[at..at + window]),
                centred(&theirs[at..at + window]),
            );
            let (loud, louder) = (decibels(&a), decibels(&b));
            // A note's last click depends on where in its cycle it ended.
            let silent = (at..at + window).all(|at| silent(&ym, at, voice));
            if kind == Some(Kind::Other)
                || silent && kind != Some(Kind::Drum)
                || loud.max(louder) < QUIET
            {
                continue;
            }
            let (levels, likenesses) = kinds.entry(kind.unwrap()).or_default();
            let volume = (at..at + window).map(|at| volume(&ym, at, voice)).max();
            levels.push(loud - louder - scale[volume.unwrap()]);
            likenesses.push(likeness(&a, &b));
        }
        for (kind, (mut levels, mut likenesses)) in kinds {
            if levels.len() >= 10 {
                heard.push(Heard {
                    voice,
                    kind,
                    level: median(&mut levels),
                    likeness: median(&mut likenesses),
                });
            }
        }
    }
    heard
}

#[test]
#[ignore = "needs AtariAudio2Wav and a local folder of YM files"]
fn tunes_sound_as_atariaudio_plays_them() {
    let root = std::env::var_os("PLAY198X_YM").expect("PLAY198X_YM names the folder");
    let entries = std::fs::read_dir(root).unwrap();
    let mut paths: Vec<PathBuf> = entries.map(|it| it.unwrap().path()).collect();
    paths.retain(|it| it.extension().is_some_and(|it| it == "ym"));
    paths.sort();

    let scale = scale();
    println!("{scale:.1?}");
    let next = AtomicUsize::new(0);
    let tunes: Vec<(&PathBuf, Vec<Heard>)> = std::thread::scope(|scope| {
        let work = || {
            let paths = std::iter::from_fn(|| paths.get(next.fetch_add(1, Ordering::Relaxed)));
            paths
                .map(|it| (it, compare(it, &scale)))
                .collect::<Vec<_>>()
        };
        let threads: Vec<_> = (0..WORKERS).map(|_| scope.spawn(work)).collect();
        let done = threads.into_iter().flat_map(|it| it.join().unwrap());
        done.collect()
    });

    let mut kinds: BTreeMap<Kind, [usize; 2]> = BTreeMap::new();
    for (path, heard) in &tunes {
        for Heard {
            voice,
            kind,
            level,
            likeness,
        } in heard
        {
            let (loudness, least) = kind.tolerances();
            let agrees = level.abs() <= loudness && *likeness >= least;
            let counts = kinds.entry(*kind).or_default();
            counts[0] += usize::from(agrees);
            counts[1] += 1;
            if !agrees {
                let name = path.file_name().unwrap().to_string_lossy();
                println!("{name}: voice {voice}, {kind:?}, {level:+.1} dB, likeness {likeness:.3}");
            }
        }
    }
    println!(
        "{} tunes; voices that sound the same, of those heard: {kinds:?}",
        tunes.len()
    );
    for kind in [Kind::Tone, Kind::Buzz, Kind::Noise, Kind::Sid, Kind::Drum] {
        let [agree, heard] = kinds[&kind];
        assert!(agree * 20 >= heard * 19, "{kind:?}: {agree} of {heard}");
    }
}
