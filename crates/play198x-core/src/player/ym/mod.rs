//! Plays YM tunes, the form most Atari ST music is kept in.
//!
//! Unlike the other chip tunes, a YM file is not a program. It records what a
//! program sent to the sound chip in each frame, so any frame can be played
//! next and a tune can be moved about in.
//!
//! ST programs also changed the chip many times within a frame, from the
//! machine's timers. Files name the four usual ways of doing it, and this
//! plays three: SID voices, digital drums and sync-buzzers. A sinus SID plays
//! at its plain volume, because files don't hold the wave it needs.

use std::time::Duration;

use emu198x_gi_ay_3_8910::{Ay3_8910, Variant};
use format198x_atari_st_ym::{self as format, Effect, TIMER_HZ, Timer, Ym};

use crate::engine::Timing;
use crate::player::dc::DcBlocker;
use crate::player::downsample::{Downsampler, OVERSAMPLING};
use crate::player::pump::{FramePump, FrameSource};

const VOICES: usize = 3;
const MIXER: u8 = 7;
const VOLUME: u8 = 8;
const SHAPE: u8 = 13;
/// The one voice that [`Effect::MissingDrum`] is for.
const MISSING_DRUM_VOICE: u8 = 2;

/// Chip clocks to believe. Real files say 1 to 2 MHz.
const CLOCKS: std::ops::RangeInclusive<u32> = 500_000..=8_000_000;
/// Frame rates to believe. Real files say 50 to 300.
const RATES: std::ops::RangeInclusive<u16> = 10..=1_000;

/// Why a YM tune won't play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum YmError {
    /// Not a YM tune.
    NotYm,
    /// A related kind of file, by name, that Play198x can't play.
    Unsupported(&'static str),
    /// The file is cut short.
    Truncated,
    /// The clock or frame rate it gives can't be right.
    BadTiming,
}

impl std::fmt::Display for YmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotYm => f.write_str("not a YM tune"),
            Self::Unsupported(kind) => write!(f, "{kind} files are not supported"),
            Self::Truncated => f.write_str("the YM tune is cut short"),
            Self::BadTiming => f.write_str("the YM tune's clock or frame rate can't be right"),
        }
    }
}

impl std::error::Error for YmError {}

/// Read a tune without playing it.
///
/// # Errors
///
/// When it isn't one Play198x can play.
pub fn parse(bytes: &[u8]) -> Result<Ym, YmError> {
    let ym = format::parse(bytes).map_err(|error| match error {
        format::Error::Unsupported(kind) => YmError::Unsupported(kind),
        format::Error::Truncated => YmError::Truncated,
        format::Error::BadHeader => YmError::BadTiming,
        _ => YmError::NotYm,
    })?;
    if CLOCKS.contains(&ym.clock) && RATES.contains(&ym.rate) {
        Ok(ym)
    } else {
        Err(YmError::BadTiming)
    }
}

/// How long a tune is, and where it goes back to at the end.
#[must_use]
pub fn timing(ym: &Ym) -> Timing {
    let at = |frame: usize| Duration::from_secs_f64(frame as f64 / f64::from(ym.rate.max(1)));
    Timing {
        duration: at(ym.frames.len()),
        loops: true,
        loop_start: Some(at(ym.loop_frame)),
    }
}

/// Whether the tune has drums that its file doesn't hold.
#[must_use]
pub fn lacks_drums(ym: &Ym) -> bool {
    (0..ym.frames.len())
        .filter_map(|index| ym.frame(index))
        .any(|frame| matches!(frame.effects[0], Some(Effect::MissingDrum { .. })))
}

/// The volume register's value nearest to an 8-bit loudness.
fn nearest_volume(loudness: u8) -> u8 {
    // The chip's levels are 3 dB apart.
    let volume = |level: u8| match level {
        0 => 0.0,
        _ => 10_f32.powf((f32::from(level) - 15.0) * 3.0 / 20.0),
    };
    let wanted = f32::from(loudness) / 255.0;
    (0..16)
        .min_by(|&a, &b| {
            let distance = |level| (volume(level) - wanted).abs();
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or(0)
}

/// A timer, counted in chip ticks.
#[derive(Clone, Copy)]
struct Clock {
    period: u64,
    elapsed: u64,
}

impl Clock {
    fn new(timer: Timer, chip: u32) -> Self {
        Self {
            period: u64::from(timer.period()) * u64::from(chip),
            elapsed: 0,
        }
    }

    /// Move on by one chip tick. True when the timer comes round.
    fn tick(&mut self) -> bool {
        self.elapsed += u64::from(TIMER_HZ);
        let due = self.elapsed >= self.period;
        if due {
            self.elapsed -= self.period;
        }
        due
    }
}

#[derive(Clone, Copy)]
struct Sid {
    level: u8,
    silent: bool,
    clock: Clock,
}

#[derive(Clone, Copy)]
struct Drum {
    sample: usize,
    at: usize,
    clock: Clock,
}

pub struct YmPlayer {
    ym: Ym,
    chip: Ay3_8910,
    sample_rate: u32,
    /// The frame to play next.
    next: usize,
    /// What is left over from sharing out the samples between frames.
    remainder: u32,
    /// The chip's own count towards its next sample, so that a frame stops
    /// exactly where one ends.
    towards_sample: u32,
    mixer: u8,
    sids: [Option<Sid>; VOICES],
    drums: [Option<Drum>; VOICES],
    /// At most one for each of the file's two timers.
    buzzers: [Option<(u8, Clock)>; 2],
    /// Volume register values for 8-bit drums.
    volumes: [u8; 256],
    /// The chip's output at every tick of the frame.
    ticks: Vec<f32>,
    /// Of the three voices, and then the mix.
    sampler: Downsampler<{ VOICES + 1 }>,
    samples: Vec<f32>,
    filled: usize,
    dc: DcBlocker,
    voices: [Vec<f32>; VOICES],
    voice_dc: [DcBlocker; VOICES],
}

impl YmPlayer {
    /// # Errors
    ///
    /// See [`parse`].
    pub fn new(bytes: &[u8], sample_rate: u32) -> Result<Self, YmError> {
        let ym = parse(bytes)?;
        // At least a sample a frame, and at most what the sampler can make.
        let sample_rate = sample_rate.clamp(u32::from(ym.rate), ym.clock / OVERSAMPLING);
        let longest = longest_frame(sample_rate, ym.rate);
        // A frame ends on a sample, which can be up to one late.
        let ticks = ym.clock.div_ceil(u32::from(ym.rate)) + ym.clock.div_ceil(sample_rate);
        let mut chip = Ay3_8910::new(ym.clock, ym.clock, ticks as usize);
        chip.set_variant(Variant::Ym2149);
        chip.record_channels(true);
        Ok(Self {
            chip,
            sample_rate,
            next: 0,
            remainder: 0,
            towards_sample: 0,
            mixer: 0,
            sids: [None; VOICES],
            drums: [None; VOICES],
            buzzers: [None; 2],
            volumes: std::array::from_fn(|loudness| nearest_volume(loudness as u8)),
            ticks: vec![0.0; ticks as usize],
            sampler: Downsampler::new(ym.clock, sample_rate),
            samples: vec![0.0; longest],
            filled: 0,
            dc: DcBlocker::new(sample_rate),
            voices: std::array::from_fn(|_| vec![0.0; longest]),
            voice_dc: std::array::from_fn(|_| DcBlocker::new(sample_rate)),
            ym,
        })
    }

    #[must_use]
    pub fn ym(&self) -> &Ym {
        &self.ym
    }

    fn write(&mut self, register: u8, value: u8) {
        self.chip.select_register(register);
        self.chip.write_data(value);
    }

    /// Set the mixer, with tone and noise off for any voice that is playing a
    /// drum: a drum is the volume alone.
    fn write_mixer(&mut self) {
        let drums = (0..VOICES).filter(|&voice| self.drums[voice].is_some());
        let mixer = drums.fold(self.mixer, |mixer, voice| mixer | 0b1001 << voice);
        self.write(MIXER, mixer);
    }

    /// Send one frame's registers, and set its effects going.
    fn start(&mut self, index: usize) {
        let Some(frame) = self.ym.frame(index) else {
            return;
        };
        self.mixer = frame.registers[usize::from(MIXER)];
        for (register, value) in (0..).zip(frame.registers) {
            self.write(register, value);
        }
        if let Some(shape) = frame.envelope {
            self.write(SHAPE, shape);
        }
        // A SID voice or buzzer lasts as long as frames go on naming it, and
        // keeps its place from one to the next. A drum plays to its end.
        let old = std::mem::take(&mut self.sids);
        let old_buzzers = std::mem::take(&mut self.buzzers);
        for (slot, effect) in frame.effects.into_iter().enumerate() {
            match effect {
                Some(Effect::Sid {
                    voice,
                    level,
                    timer,
                }) => {
                    let voice = usize::from(voice);
                    let mut clock = Clock::new(timer, self.ym.clock);
                    let mut silent = false;
                    if let Some(old) = old[voice] {
                        clock.elapsed = old.clock.elapsed.min(clock.period - 1);
                        silent = old.silent;
                    }
                    self.sids[voice] = Some(Sid {
                        level,
                        silent,
                        clock,
                    });
                }
                Some(Effect::Drum {
                    voice,
                    sample,
                    timer,
                }) => {
                    self.drums[usize::from(voice)] = Some(Drum {
                        sample: usize::from(sample),
                        at: 0,
                        clock: Clock::new(timer, self.ym.clock),
                    });
                }
                Some(Effect::SyncBuzzer { shape, timer, .. }) => {
                    let mut clock = Clock::new(timer, self.ym.clock);
                    if let Some((_, old)) = old_buzzers[slot] {
                        clock.elapsed = old.elapsed.min(clock.period - 1);
                    }
                    self.buzzers[slot] = Some((shape, clock));
                }
                Some(Effect::MissingDrum { .. }) => {
                    // The volume holds the drum's number. The drum would take
                    // the place of the voice's own sound, so leave it silent.
                    self.mixer |= 0b1001 << MISSING_DRUM_VOICE;
                    self.write(VOLUME + MISSING_DRUM_VOICE, 0);
                }
                _ => {}
            }
        }
        for voice in 0..VOICES {
            self.write_volume(voice);
        }
        self.write_mixer();
    }

    /// Put an effect's volume in place of the frame's own, if there is one.
    fn write_volume(&mut self, voice: usize) {
        let value = if let Some(drum) = self.drums[voice] {
            let value = self.ym.drums[drum.sample][drum.at];
            if self.ym.drums_are_levels {
                value
            } else {
                self.volumes[usize::from(value)]
            }
        } else if let Some(sid) = self.sids[voice] {
            if sid.silent { 0 } else { sid.level }
        } else {
            return;
        };
        self.write(VOLUME + voice as u8, value);
    }

    /// Whatever the timers do at this tick.
    fn run_timers(&mut self) {
        for voice in 0..VOICES {
            let mut changed = false;
            if let Some(sid) = &mut self.sids[voice]
                && sid.clock.tick()
            {
                sid.silent = !sid.silent;
                changed = true;
            }
            if let Some(drum) = &mut self.drums[voice]
                && drum.clock.tick()
            {
                drum.at += 1;
                changed = true;
                if drum.at >= self.ym.drums[drum.sample].len() {
                    self.drums[voice] = None;
                    self.end_drum(voice);
                }
            }
            if changed {
                self.write_volume(voice);
            }
        }
        for slot in 0..self.buzzers.len() {
            if let Some((shape, clock)) = &mut self.buzzers[slot]
                && clock.tick()
            {
                let shape = *shape;
                self.write(SHAPE, shape);
            }
        }
    }

    /// Give a voice back to the frame that is playing.
    fn end_drum(&mut self, voice: usize) {
        let playing = self.next.checked_sub(1).unwrap_or(self.ym.frames.len() - 1);
        if let Some(frame) = self.ym.frame(playing) {
            // The frame that starts a drum holds its number here, not a volume.
            let starts = frame.effects.into_iter().flatten().any(
                |effect| matches!(effect, Effect::Drum { voice: it, .. } if usize::from(it) == voice),
            );
            let volume = frame.registers[usize::from(VOLUME) + voice];
            self.write(VOLUME + voice as u8, if starts { 0 } else { volume });
        }
        self.write_mixer();
    }

    /// Play from `frame` next, or from the last if there are fewer.
    fn go_to(&mut self, frame: usize) {
        self.next = frame.min(self.ym.frames.len() - 1);
        self.sids = [None; VOICES];
        self.drums = [None; VOICES];
        self.buzzers = [None; 2];
        // The envelope runs on from its last write, which was in an earlier
        // frame. Start that one again, as near as can be.
        let before = (0..self.next).rev();
        let shape = before
            .filter_map(|index| self.ym.frame(index)?.envelope)
            .next();
        self.write(SHAPE, shape.unwrap_or(0));
    }
}

/// The most samples a frame can have.
fn longest_frame(sample_rate: u32, rate: u16) -> usize {
    sample_rate.div_ceil(u32::from(rate)) as usize
}

impl FrameSource for YmPlayer {
    fn frame(&mut self) {
        let index = self.next;
        self.next = if index + 1 < self.ym.frames.len() {
            index + 1
        } else {
            self.ym.loop_frame
        };
        self.start(index);
        let due = self.sample_rate + self.remainder;
        let rate = u32::from(self.ym.rate);
        self.remainder = due % rate;
        self.filled = (due / rate) as usize;
        let mut left = self.filled;
        let mut ticks = 0;
        while left > 0 {
            self.run_timers();
            self.chip.tick();
            ticks += 1;
            self.towards_sample += self.sample_rate;
            if self.towards_sample >= self.ym.clock {
                self.towards_sample -= self.ym.clock;
                left -= 1;
            }
        }
        self.chip.end_frame(&mut self.ticks[..ticks]);
        let mut at = 0;
        for (tick, &mix) in self.ticks[..ticks].iter().enumerate() {
            let [a, b, c] = std::array::from_fn(|voice| self.chip.channel_samples(voice)[tick]);
            let Some([a, b, c, mix]) = self.sampler.push([a, b, c, mix]) else {
                continue;
            };
            // The chip counts up from silence. Take the constant part away.
            self.samples[at] = self.dc.filter(mix);
            for (voice, level) in [a, b, c].into_iter().enumerate() {
                self.voices[voice][at] = self.voice_dc[voice].filter(level);
            }
            at += 1;
        }
    }

    fn render_frame(&mut self, out: &mut [f32]) -> usize {
        let frames = self.filled.min(out.len() / 2);
        for (slot, &sample) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(&self.samples[..frames])
        {
            *slot = [sample.clamp(-1.0, 1.0); 2];
        }
        frames
    }

    fn samples_per_frame(&self) -> usize {
        self.filled.max(1)
    }

    fn longest_frame(&self) -> usize {
        longest_frame(self.sample_rate, self.ym.rate)
    }

    fn voice_samples(&self, voice: usize) -> &[f32] {
        self.voices
            .get(voice)
            .map_or(&[], |samples| &samples[..self.filled])
    }

    fn voice_pitch(&self, voice: usize) -> Option<f32> {
        let registers = self.chip.registers();
        if voice >= VOICES || self.drums[voice].is_some() {
            return None;
        }
        let volume = registers[usize::from(VOLUME) + voice] & 0x1F;
        let clock = self.ym.clock as f32;
        if self.mixer & 1 << voice == 0 {
            let sounds = volume != 0 || self.sids[voice].is_some_and(|sid| sid.level > 0);
            let period = u16::from_le_bytes([registers[voice * 2], registers[voice * 2 + 1]]);
            return sounds.then(|| clock / (16.0 * f32::from(period.max(1))));
        }
        // With its tone off, a voice can still follow a repeating envelope
        // fast enough to be a note. ST tunes use it for bass.
        let ticks = match registers[usize::from(SHAPE)] {
            8 | 12 => 256.0,
            10 | 14 => 512.0,
            _ => return None,
        };
        let period = u16::from_le_bytes([registers[11], registers[12]]);
        let pitch = clock / (ticks * f32::from(period.max(1)));
        (volume & 0x10 != 0 && pitch > 20.0).then_some(pitch)
    }

    fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        self.chip.set_channel_muted(voice, muted);
    }
}

impl FramePump<YmPlayer> {
    /// Go to `elapsed` output frames from the start of the tune, or as near
    /// as the start of one of its own frames, which is less than a fiftieth
    /// of a second away. Returns where that was. Allocates nothing.
    pub fn seek(&mut self, elapsed: u64) -> u64 {
        let ym = self.source().ym();
        let (rate, last) = (u64::from(ym.rate), ym.frames.len() as u64 - 1);
        let sample_rate = u64::from(self.source().sample_rate);
        let frame = (u128::from(elapsed) * u128::from(rate) / u128::from(sample_rate))
            .min(u128::from(last)) as u64;
        let start = frame * sample_rate;
        self.jump(start / rate, |player| {
            player.go_to(frame as usize);
            player.remainder = (start % rate) as u32;
        });
        start / rate
    }
}
