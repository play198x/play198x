//! Playback for SNES tunes: the console's sound module, picked up from where a
//! snapshot left it.

pub mod format;

use crate::host::snes::{SAMPLE_CYCLES, SAMPLE_RATE, SnesHost};
use crate::player::pump::{FrameSource, VOICES};
use emu198x_sony_spc700::{Flags, Halt, Registers};
use format::{SpcError, SpcFile};

/// The chip's samples in one frame, a fiftieth of a second.
const FRAME_SAMPLES: u32 = SAMPLE_RATE / 50;
/// Left, right, then each voice.
const TRACKS: usize = 2 + VOICES;

/// Takes the chip's 32,000 samples a second to the rate asked for, along a
/// curve through the four nearest.
struct Output {
    sample_rate: u32,
    /// The chip's last four samples, the newest last.
    recent: [[f32; TRACKS]; 4],
    /// How far the next output sample is past the second of those, out of
    /// `sample_rate`.
    next: u32,
    mix: Vec<[f32; 2]>,
    voices: [Vec<f32>; VOICES],
}

/// The most samples one frame can hold.
fn longest_frame(sample_rate: u32) -> usize {
    sample_rate as usize / 50 + 2
}

impl Output {
    fn new(sample_rate: u32) -> Self {
        let longest = longest_frame(sample_rate);
        Self {
            sample_rate,
            recent: [[0.0; TRACKS]; 4],
            next: 0,
            mix: Vec::with_capacity(longest),
            voices: std::array::from_fn(|_| Vec::with_capacity(longest)),
        }
    }

    fn take(&mut self, tracks: [f32; TRACKS]) {
        self.recent.rotate_left(1);
        self.recent[3] = tracks;
        while self.next < self.sample_rate {
            let t = self.next as f32 / self.sample_rate as f32;
            let at = |track: usize| {
                let [a, b, c, d] = self.recent.map(|it| it[track]);
                let bend = 3.0 * (b - c) + d - a;
                b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * bend))
            };
            self.mix.push([at(0), at(1)]);
            for (voice, samples) in self.voices.iter_mut().enumerate() {
                samples.push(at(2 + voice));
            }
            self.next += SAMPLE_RATE;
        }
        self.next -= self.sample_rate;
    }

    fn clear(&mut self) {
        self.mix.clear();
        self.voices.iter_mut().for_each(Vec::clear);
    }
}

pub struct SpcPlayer {
    pub file: SpcFile,
    host: SnesHost,
    output: Output,
    last_error: Option<SpcError>,
}

impl SpcPlayer {
    pub fn new(bytes: &[u8], sample_rate: u32) -> Result<Self, SpcError> {
        let file = format::parse(bytes)?;
        let [pc_low, pc_high, a, x, y, psw, sp] = file.registers;
        let regs = Registers {
            a,
            x,
            y,
            sp,
            pc: u16::from_le_bytes([pc_low, pc_high]),
            p: Flags::from_bits(psw),
            halt: Halt::None,
        };
        Ok(Self {
            host: SnesHost::new(regs, &file.ram, &file.dsp, file.under_rom.as_deref()),
            output: Output::new(sample_rate.clamp(1, 1_000_000)),
            last_error: None,
            file,
        })
    }

    /// Run a fiftieth of a second.
    pub fn frame(&mut self) -> Result<(), SpcError> {
        if let Some(error) = self.last_error.clone() {
            return Err(error);
        }
        self.output.clear();
        for _ in 0..FRAME_SAMPLES {
            for _ in 0..SAMPLE_CYCLES {
                self.host.step();
            }
            let mut tracks = [0.0; TRACKS];
            for (left, right) in self.host.dsp.drain_samples() {
                tracks[0] = f32::from(left) / 32_768.0;
                tracks[1] = f32::from(right) / 32_768.0;
            }
            for (voice, level) in tracks[2..].iter_mut().enumerate() {
                *level = self.host.voice_level(voice);
            }
            self.output.take(tracks);
        }
        if self.host.is_stopped() {
            self.last_error = Some(SpcError::Stopped);
            return Err(SpcError::Stopped);
        }
        Ok(())
    }

    #[must_use]
    pub fn last_error(&self) -> Option<&SpcError> {
        self.last_error.as_ref()
    }

    /// Where the song starts to fade and how long that takes, in output
    /// frames, when the file says.
    #[must_use]
    pub fn ends_after(&self) -> Option<(u64, u64)> {
        let frames = |time: std::time::Duration| {
            (time.as_micros() * u128::from(self.output.sample_rate) / 1_000_000) as u64
        };
        Some((frames(self.file.length?), frames(self.file.fade)))
    }
}

impl FrameSource for SpcPlayer {
    fn frame(&mut self) {
        if SpcPlayer::frame(self).is_err() {
            // Silence, not the last frame over and over.
            self.output.clear();
        }
    }
    fn render_frame(&mut self, out: &mut [f32]) -> usize {
        let frames = self.output.mix.len().min(out.len() / 2);
        for (slot, sample) in out.as_chunks_mut::<2>().0.iter_mut().zip(&self.output.mix) {
            *slot = sample.map(|side| side.clamp(-1.0, 1.0));
        }
        frames
    }
    fn samples_per_frame(&self) -> usize {
        self.output.mix.len().max(1)
    }
    fn longest_frame(&self) -> usize {
        longest_frame(self.output.sample_rate)
    }
    // No pitches: a voice plays a recording, and nothing says what note that
    // is.
    fn voice_samples(&self, voice: usize) -> &[f32] {
        self.output.voices.get(voice).map_or(&[], Vec::as_slice)
    }
    fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        if voice < VOICES {
            self.host.set_muted(voice, muted);
        }
    }
}
