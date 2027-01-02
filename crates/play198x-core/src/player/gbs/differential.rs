//! Comparing with gbsplay, an older player by other people:
//! `GBSPLAY=/path/to/gbsplay PLAY198X_GBS=/path/to/gbs cargo test --release -p play198x-core --features gbs --lib differential -- --ignored --nocapture`
//!
//! `tests/README.md` says what is compared, how closely, and why. Neither the
//! player nor the tunes are in the repository. gbsplay only writes to files
//! and pipes here, so nothing is heard.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{CHANNELS, GbsPlayer, format::GbsError};
use crate::host::game_boy::CLOCK_HZ;
use crate::player::dc::DcBlocker;
use crate::player::pump::FrameSource;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const RATE: u32 = 48_000;
const SECONDS: u32 = 20;
/// 30 milliseconds: two cycles of the lowest note a pulse can play.
const WINDOW: usize = 1_440;
/// The longest delay that [`character`] tries: a cycle of a 120 Hz note.
const LAG: usize = 400;
/// Quieter than this is silence: a hundredth of a channel at its loudest.
const QUIET: f32 = 0.002;

/// gbsplay's level for a sound that is 1 in ours.
const GBSPLAY_LEVEL: f32 = 0.943;
/// How far a write may stray from its usual distance, in clocks: less than a
/// sample.
const DRIFT: i64 = 64;
/// The same for a tune that runs the processor at double speed, which gbsplay
/// does not: 3 milliseconds.
const DRIFT_DOUBLE: i64 = 12_583;
/// For each channel, how far apart in decibels and how alike.
const TOLERANCES: [(f32, f32); CHANNELS] = [(0.5, 0.95), (0.5, 0.95), (1.5, 0.95), (2.0, 0.0)];
const WORKERS: usize = 3;

/// When, where and what.
type Write = (u64, u16, u8);

fn gbsplay(tune: &Path, song: usize, options: &[&str]) -> Output {
    let player = std::env::var_os("GBSPLAY").expect("GBSPLAY names the gbsplay program");
    let song = (song + 1).to_string();
    let seconds = SECONDS.to_string();
    Command::new(player)
        .args(["-qqq", "-T", "0", "-f", "0", "-g", "0", "-t", &seconds])
        .args(options)
        .arg("--")
        .arg(tune)
        .args([&song, &song])
        .stdin(Stdio::null())
        .output()
        .expect("gbsplay should start")
}

/// What gbsplay wrote to the sound chip, or `None` if the tune asks for a bank
/// it doesn't have: gbsplay then reads ones, where a cartridge ignores the
/// number's upper bits. Each line of its dump is the clocks since the last,
/// the register and the value, in hex.
fn their_writes(tune: &Path, song: usize) -> Option<Vec<Write>> {
    let output = gbsplay(tune, song, &["-o", "iodumper"]);
    if String::from_utf8_lossy(&output.stderr).contains("out of range") {
        return None;
    }
    let dump = String::from_utf8(output.stdout).unwrap();
    let mut now = 0_u64;
    let mut writes = Vec::new();
    for line in dump.lines() {
        let Some((gap, (register, value))) = line
            .split_once(' ')
            .and_then(|(gap, rest)| Some((gap, rest.split_once('=')?)))
        else {
            continue;
        };
        now = now.wrapping_add(u64::from_str_radix(gap, 16).unwrap());
        let register = u32::from_str_radix(register, 16).unwrap();
        if (0xff10..=0xff3f).contains(&register) {
            let value = u8::from_str_radix(value, 16).unwrap();
            writes.push((now, register as u16, value));
        }
    }
    Some(writes)
}

/// One of gbsplay's channels, both sides together.
fn their_channel(tune: &Path, song: usize, channel: usize) -> Vec<f32> {
    let mut options = vec!["-o", "stdout", "-E", "l", "-H", "off", "-r", "48000"];
    let mutes = ["-1", "-2", "-3", "-4"];
    options.extend(
        (0..CHANNELS)
            .filter(|&it| it != channel)
            .map(|it| mutes[it]),
    );
    // Through our filter for constant levels too, so that both lose the same.
    let mut filter = DcBlocker::new(RATE);
    let bytes = gbsplay(tune, song, &options).stdout;
    let frames = bytes.as_chunks::<4>().0.iter();
    frames
        .map(|it| {
            let left = f32::from(i16::from_le_bytes([it[0], it[1]]));
            let right = f32::from(i16::from_le_bytes([it[2], it[3]]));
            filter.filter(louder([left, right]) / 32_768.0)
        })
        .collect()
}

/// The louder side of a stereo sample.
fn louder([left, right]: [f32; 2]) -> f32 {
    if left.abs() > right.abs() {
        left
    } else {
        right
    }
}

struct Ours {
    writes: Vec<Write>,
    double_speed: bool,
    /// The clock the sound starts at.
    start: u64,
    sound: Vec<f32>,
}

/// What we make of a tune, with only one of its channels heard.
fn our_channel(bytes: &[u8], song: usize, channel: usize) -> Result<Ours, GbsError> {
    let mut player = GbsPlayer::new(bytes, song, RATE)?;
    for other in (0..CHANNELS).filter(|&it| it != channel) {
        player.set_voice_muted(other, true);
    }
    let start = player.host.now;
    let mut heard = Vec::new();
    while player.host.now < u64::from(SECONDS * CLOCK_HZ) {
        player.frame()?;
        // gbsplay leaves out the two overall volumes.
        let volume = player.host.apu.read(0xff24);
        heard.extend(player.output.mix.iter().map(|&[left, right]| {
            let full = |sample: f32, shift: u8| sample * 8.0 / f32::from((volume >> shift & 7) + 1);
            louder([full(left, 4), full(right, 0)])
        }));
    }
    Ok(Ours {
        // The rest are what the start-up code leaves, before the tune runs.
        writes: player
            .host
            .written
            .iter()
            .copied()
            .filter(|it| it.0 > 0)
            .collect(),
        double_speed: player.host.double_speed,
        start,
        sound: heard,
    })
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|it| it * it).sum::<f32>() / samples.len() as f32).sqrt()
}

/// What a sound is like, whatever part of its cycle it starts at: how well it
/// matches itself a little later, for every delay up to [`LAG`].
fn character(samples: &[f32]) -> Vec<f32> {
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    let level: Vec<f32> = samples.iter().map(|it| it - mean).collect();
    (1..=LAG)
        .map(|lag| level.iter().zip(&level[lag..]).map(|(a, b)| a * b).sum())
        .collect()
}

/// How alike two sounds are, up to 1. Level makes no difference.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (a, b) = (character(a), character(b));
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    dot(&a, &b) / (dot(&a, &a) * dot(&b, &b)).sqrt().max(1e-12)
}

/// The middle value, and 0 for none.
fn median<T: Copy + Default + PartialOrd>(values: &mut [T]) -> T {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    values.get(values.len() / 2).copied().unwrap_or_default()
}

/// How one channel's sound compares, taking the middle of all its windows.
struct Heard {
    /// How much louder ours is, in decibels.
    level: f32,
    likeness: f32,
}

/// Compare the windows where either player makes a sound. `offset` is how many
/// samples further on ours is.
fn listen(ours: &[f32], theirs: &[f32], offset: i64) -> Option<Heard> {
    let (mut levels, mut likenesses) = (Vec::new(), Vec::new());
    // After the first second, and a fifth of the rest, which is plenty.
    for at in (RATE as usize..ours.len().saturating_sub(WINDOW)).step_by(WINDOW * 5) {
        let window = usize::try_from(at as i64 - offset).ok();
        let Some(b) = window.and_then(|it| theirs.get(it..it + WINDOW)) else {
            continue;
        };
        let a = &ours[at..at + WINDOW];
        if rms(a) > QUIET || rms(b) / GBSPLAY_LEVEL > QUIET {
            let ratio = rms(a).max(1e-5) * GBSPLAY_LEVEL / rms(b).max(1e-5);
            levels.push(20.0 * ratio.log10());
            likenesses.push(likeness(a, b));
        }
    }
    (levels.len() >= 10).then(|| Heard {
        level: median(&mut levels),
        likeness: median(&mut likenesses),
    })
}

enum Outcome {
    Same {
        /// The furthest any write is from its usual distance, in clocks.
        drift: i64,
        double_speed: bool,
        heard: [Option<Heard>; CHANNELS],
    },
    /// gbsplay wrote the same, but not as much.
    Shorter,
    Different(String),
    /// There is nothing to compare, for the reason given.
    Skipped(String),
}

fn compare(path: &Path) -> Outcome {
    let bytes = std::fs::read(path).unwrap();
    let song = usize::from(bytes[5].max(1) - 1);
    let first = match our_channel(&bytes, song, 0) {
        Ok(ours) => ours,
        // gbsplay waits for ever on a tune that stops the processor.
        Err(error) => return Outcome::Skipped(error.to_string()),
    };
    let Some(theirs) = their_writes(path, song) else {
        return Outcome::Skipped("it asks for a bank it doesn't have".into());
    };
    if theirs.is_empty() {
        return Outcome::Skipped("gbsplay won't play it".into());
    }
    let pairs = || first.writes.iter().zip(&theirs);
    if let Some(at) = pairs().position(|(a, b)| (a.1, a.2) != (b.1, b.2)) {
        let (ours, theirs) = (first.writes[at], theirs[at]);
        return Outcome::Different(format!("write {at}: {ours:x?} and {theirs:x?}"));
    }
    // Their 20 seconds end up to a second from ours.
    if theirs.len() * 10 < first.writes.len() * 9 {
        return Outcome::Shorter;
    }
    // The first second has the init routine, which our sound leaves out.
    let mut apart: Vec<i64> = pairs()
        .filter(|(a, _)| a.0 > u64::from(CLOCK_HZ))
        .map(|(a, b)| a.0 as i64 - b.0 as i64)
        .collect();
    let usual = median(&mut apart);
    let drift = apart.iter().map(|it| (it - usual).abs()).max();
    let offset = (usual - first.start as i64) * i64::from(RATE) / i64::from(CLOCK_HZ);
    let (double_speed, mut first) = (first.double_speed, Some(first.sound));
    let heard = std::array::from_fn(|channel| {
        let ours = first
            .take()
            .unwrap_or_else(|| our_channel(&bytes, song, channel).unwrap().sound);
        // A tune that never fills the wave memory plays what the machine
        // happened to have there.
        let silent = channel == 2 && !theirs.iter().any(|it| it.1 >= 0xff30);
        let theirs = (!silent).then(|| their_channel(path, song, channel))?;
        listen(&ours, &theirs, offset)
    });
    Outcome::Same {
        drift: drift.unwrap_or(0),
        double_speed,
        heard,
    }
}

#[test]
#[ignore = "needs gbsplay and a local folder of GBS files"]
fn tunes_play_as_gbsplay_plays_them() {
    let root = std::env::var_os("PLAY198X_GBS").expect("PLAY198X_GBS names the folder");
    let entries = std::fs::read_dir(root).unwrap();
    let mut paths: Vec<PathBuf> = entries.map(|it| it.unwrap().path()).collect();
    paths.retain(|it| it.extension().is_some_and(|it| it == "gbs"));
    paths.sort();

    let next = AtomicUsize::new(0);
    let outcomes: Vec<(String, Outcome)> = std::thread::scope(|scope| {
        let work = || {
            let paths = std::iter::from_fn(|| paths.get(next.fetch_add(1, Ordering::Relaxed)));
            let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
            paths.map(|it| (name(it), compare(it))).collect::<Vec<_>>()
        };
        let threads: Vec<_> = (0..WORKERS).map(|_| scope.spawn(work)).collect();
        let done = threads.into_iter().flat_map(|it| it.join().unwrap());
        done.collect()
    });

    let (mut same, mut different, mut late) = (0, Vec::new(), Vec::new());
    let mut agree = [[0; 2]; CHANNELS];
    for (name, outcome) in &outcomes {
        match outcome {
            Outcome::Same {
                drift,
                double_speed,
                heard,
            } => {
                same += 1;
                if *drift > if *double_speed { DRIFT_DOUBLE } else { DRIFT } {
                    late.push((name, drift));
                }
                for (channel, heard) in heard.iter().enumerate() {
                    let Some(Heard { level, likeness }) = heard else {
                        continue;
                    };
                    let (loudness, least) = TOLERANCES[channel];
                    let agrees = level.abs() <= loudness && *likeness >= least;
                    agree[channel][0] += usize::from(agrees);
                    agree[channel][1] += 1;
                    if !agrees {
                        println!(
                            "{name}: channel {channel}, {level:+.1} dB, likeness {likeness:.3}"
                        );
                    }
                }
            }
            Outcome::Shorter => println!("{name}: the same, as far as gbsplay goes"),
            Outcome::Different(why) => different.push((name, why)),
            Outcome::Skipped(why) => println!("{name}: {why}"),
        }
    }
    println!("{} tunes, {same} with the same writes", outcomes.len());
    println!("channels that sound the same, of those heard: {agree:?}");
    assert!(same * 10 >= outcomes.len() * 9, "too few to compare");
    assert!(different.is_empty(), "{different:#?}");
    assert!(late.is_empty(), "{late:#?}");
    for [agree, heard] in agree {
        assert!(agree * 20 >= heard * 19, "{agree} of {heard}");
    }
}
