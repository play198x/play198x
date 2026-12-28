//! Playback for NES tunes: a game's own music code, called on a timer.
//!
//! The host supplies the processor and its built-in sound chip. A tune that
//! needs a cartridge's extra sound chip is declined by name.

pub mod format;

use crate::host::nes::{ApuChannel, ApuRegion, NesHost};
use crate::player::dc::DcBlocker;
use crate::player::pump::FrameSource;
use format::{NsfError, NsfFile, Region};

/// Where the tune's routines return to. Nothing answers here on the host, so
/// reaching it can only mean that a routine has finished.
const SENTINEL: u16 = 0x4100;
/// Two seconds, after which an init routine is taken to be waiting rather
/// than working.
const INIT_BUDGET: u32 = 2 * 1_789_773;
/// Samples the chip may hold before they are taken from it, well inside the
/// 1/50 s it makes room for.
const DRAIN_AT: usize = 64;

const VOICES: usize = 5;

const CHANNELS: [ApuChannel; VOICES] = [
    ApuChannel::Pulse1,
    ApuChannel::Pulse2,
    ApuChannel::Triangle,
    ApuChannel::Noise,
    ApuChannel::Dmc,
];

pub struct NsfPlayer {
    pub file: NsfFile,
    host: NesHost,
    song: usize,
    sample_rate: u32,
    /// Microseconds between calls of the play routine.
    period: u16,
    /// Millionths of a cycle carried from one call to the next.
    remainder: u64,
    samples: Vec<f32>,
    /// Each voice's own samples for the last frame.
    voices: [Vec<f32>; VOICES],
    voice_dc: [DcBlocker; VOICES],
    /// Where the chip's samples land before joining those.
    drained: Vec<f32>,
    drained_voices: [Vec<f32>; VOICES],
    last_error: Option<NsfError>,
}

/// The most samples one frame can hold: the longest period the header allows.
fn longest_frame(sample_rate: u32) -> usize {
    (u64::from(u16::MAX) * u64::from(sample_rate) / 1_000_000) as usize + 2
}

impl NsfPlayer {
    pub fn new(bytes: &[u8], song: usize, sample_rate: u32) -> Result<Self, NsfError> {
        let file = format::parse(bytes)?;
        let chips = file.chips();
        if !chips.is_empty() {
            return Err(NsfError::NeedsChips(chips));
        }
        if song >= usize::from(file.songs) {
            return Err(NsfError::NoSuchSong);
        }
        // A tune made for both plays as it did on the first machines.
        let (region, period) = if file.region == Region::Pal {
            (ApuRegion::Pal, file.pal_period)
        } else {
            (ApuRegion::Ntsc, file.ntsc_period)
        };
        let sample_rate = sample_rate.clamp(1, region.cpu_hz());
        let padding =
            usize::from(file.load_address) & if file.is_banked() { 0x0fff } else { 0x7fff };
        let mut host = NesHost::new(region, sample_rate, padding, &file.data);
        for register in 0x4000..=0x4013 {
            host.write(register, 0);
        }
        host.write(0x4015, 0x00);
        host.write(0x4015, 0x0f);
        host.write(0x4017, 0x40);
        if file.is_banked() {
            for (register, &bank) in (0x5ff8..).zip(&file.banks) {
                host.write(register, bank);
            }
        }
        let mut player = Self {
            host,
            song,
            sample_rate,
            period,
            remainder: 0,
            samples: Vec::with_capacity(longest_frame(sample_rate)),
            voices: std::array::from_fn(|_| Vec::with_capacity(longest_frame(sample_rate))),
            voice_dc: std::array::from_fn(|_| DcBlocker::new(sample_rate)),
            drained: Vec::with_capacity(DRAIN_AT * 2),
            drained_voices: std::array::from_fn(|_| Vec::with_capacity(DRAIN_AT * 2)),
            last_error: None,
            file,
        };
        player.host.cpu.regs.a = song as u8;
        player.host.cpu.regs.x = u8::from(region == ApuRegion::Pal);
        player.host.cpu.regs.y = 0;
        player.begin(player.file.init_address);
        for _ in 0..INIT_BUDGET {
            player.step(DRAIN_AT);
            if !player.host.cpu_running || player.host.cpu.halted {
                break;
            }
            player.clear_if_full();
        }
        // Some games start their music and then wait for ever for the next
        // picture. Leave such a routine there, between two instructions, and
        // call the play routine as the picture would have.
        while player.host.cpu_running
            && !player.host.cpu.halted
            && !player.host.cpu.instruction_complete()
        {
            player.step(DRAIN_AT);
        }
        if player.host.cpu.halted {
            return Err(NsfError::Stopped);
        }
        player.host.cpu_running = false;
        player.drain(0);
        player.clear();
        Ok(player)
    }

    /// Cycles until the next call. Never too few to fill one sample, which
    /// would stall the caller.
    fn cycles_to_next_call(&mut self) -> u64 {
        let clock = u64::from(self.host.apu.region().cpu_hz());
        let due = clock * u64::from(self.period) + self.remainder;
        self.remainder = due % 1_000_000;
        (due / 1_000_000).max(clock / u64::from(self.sample_rate) + 1)
    }

    /// Run from one call of the play routine to the next.
    ///
    /// A routine that is still going when its time is up carries on into the
    /// next frame, and that frame's call is skipped. Tunes that play long
    /// samples by hand rely on it.
    pub fn frame(&mut self) -> Result<(), NsfError> {
        if let Some(error) = self.last_error.clone() {
            return Err(error);
        }
        self.clear();
        if !self.host.cpu_running {
            self.begin(self.file.play_address);
        }
        for _ in 0..self.cycles_to_next_call() {
            self.step(DRAIN_AT);
        }
        self.drain(0);
        if self.host.cpu.halted {
            self.last_error = Some(NsfError::Stopped);
            return Err(NsfError::Stopped);
        }
        Ok(())
    }

    #[must_use]
    pub fn last_error(&self) -> Option<&NsfError> {
        self.last_error.as_ref()
    }

    /// Start one of the tune's routines, as if by JSR from [`SENTINEL`].
    fn begin(&mut self, address: u16) {
        let [low, high] = SENTINEL.wrapping_sub(1).to_le_bytes();
        self.host.write(0x01ff, high);
        self.host.write(0x01fe, low);
        self.host.cpu.regs.sp = 0xfd;
        self.host.prime_fetch(address);
        self.host.cpu_running = true;
    }

    fn step(&mut self, drain_at: usize) {
        self.host.step();
        if self.host.cpu_running
            && self.host.cpu.instruction_complete()
            && self.host.cpu.regs.pc == SENTINEL
        {
            self.host.cpu_running = false;
        }
        self.drain(drain_at);
    }

    fn clear(&mut self) {
        self.samples.clear();
        for voice in &mut self.voices {
            voice.clear();
        }
    }

    /// Nobody hears the init routine, so its samples need not pile up.
    fn clear_if_full(&mut self) {
        if self.samples.len() + DRAIN_AT * 2 > self.samples.capacity() {
            self.clear();
        }
    }

    /// Take the chip's samples once it has more than `limit`, so that its own
    /// buffers never have to grow on the audio thread.
    fn drain(&mut self, limit: usize) {
        if self.host.apu.buffer_len() <= limit {
            return;
        }
        self.host
            .apu
            .drain_channel_buffers_into(&mut self.drained_voices);
        self.host.apu.drain_buffer_into(&mut self.drained);
        self.samples.extend_from_slice(&self.drained);
        for ((voice, dc), drained) in self
            .voices
            .iter_mut()
            .zip(&mut self.voice_dc)
            .zip(&self.drained_voices)
        {
            // The chip counts from -1 for silence. From zero, a quiet channel
            // doesn't begin with a jump.
            voice.extend(drained.iter().map(|&level| dc.filter((level + 1.0) / 2.0)));
        }
    }
}

impl FrameSource for NsfPlayer {
    fn frame(&mut self) {
        if NsfPlayer::frame(self).is_err() {
            // Silence, not the last frame over and over.
            self.clear();
        }
    }
    fn render_frame(&mut self, out: &mut [f32]) -> usize {
        let frames = self.samples.len().min(out.len() / 2);
        for (slot, &sample) in out.as_chunks_mut::<2>().0.iter_mut().zip(&self.samples) {
            *slot = [sample.clamp(-1.0, 1.0); 2];
        }
        frames
    }
    fn samples_per_frame(&self) -> usize {
        self.samples.len().max(1)
    }
    fn song(&self) -> usize {
        self.song
    }
    fn longest_frame(&self) -> usize {
        longest_frame(self.sample_rate)
    }
    fn voice_samples(&self, voice: usize) -> &[f32] {
        self.voices.get(voice).map_or(&[], Vec::as_slice)
    }
    fn voice_pitch(&self, voice: usize) -> Option<f32> {
        let apu = &self.host.apu;
        // A pulse channel falls silent below a period of 8. A triangle that
        // low is far above hearing: games use it to stop the channel.
        let (period, sounds, steps) = match voice {
            0 => {
                let sounds = apu.pulse1_length() > 0 && apu.pulse1_envelope() > 0;
                (apu.pulse1_period(), sounds, 16)
            }
            1 => {
                let sounds = apu.pulse2_length() > 0 && apu.pulse2_envelope() > 0;
                (apu.pulse2_period(), sounds, 16)
            }
            2 => {
                let sounds = apu.triangle_length() > 0 && apu.triangle_linear() > 0;
                (apu.triangle_period(), sounds, 32)
            }
            // Noise and samples have no pitch to name.
            _ => return None,
        };
        let cycles = steps * (u32::from(period) + 1);
        (sounds && period >= if voice == 2 { 2 } else { 8 })
            .then(|| apu.region().cpu_hz() as f32 / cycles as f32)
    }
    fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        if let Some(&channel) = CHANNELS.get(voice) {
            self.host.apu.set_audio_channel_enabled(channel, !muted);
        }
    }
}
