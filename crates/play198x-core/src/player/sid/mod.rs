//! ROM-free playback for callable PSID tunes.

pub mod format;

use crate::host::c64::{C64Host, SidChannel};
use crate::player::pump::FrameSource;
use format::{Clock, Kind, SidError, SidFile, Speed};

const PAL_CLOCK: u64 = 985_248;
const NTSC_CLOCK: u64 = 1_022_727;
// Kept in always-RAM low memory. RTS performs a dummy read at return_address
// before incrementing PC; putting the sentinel under KERNAL would make that
// CPU bus cycle look like a tune's ROM dependency.
const SENTINEL: u16 = 0x02ff;
const INIT_BUDGET: u32 = 4 * 20_000;
const PLAY_BUDGET: u32 = 20_000;
/// Samples the chip may hold before they are taken from it, well inside the
/// 1/50 s it makes room for.
const DRAIN_AT: usize = 64;

/// The most samples one frame can hold: the longest timer, or a play routine
/// that uses its whole budget.
fn longest_frame(clock: u64, sample_rate: u32) -> usize {
    let cycles = u64::from(PLAY_BUDGET).max(u64::from(u16::MAX) + 1);
    (cycles * u64::from(sample_rate) / clock) as usize + 2
}

pub struct SidPlayer {
    pub file: SidFile,
    host: C64Host,
    song: usize,
    /// Cycles between calls to a tune that follows the screen, or `None` for
    /// one that follows CIA 1's timer A.
    screen_cycles: Option<u32>,
    sample_rate: u32,
    samples: Vec<f32>,
    /// Each voice's own samples for the last frame.
    voices: [Vec<f32>; 3],
    /// Where the chip's samples land before joining those.
    drained: [Vec<f32>; 4],
    frame_samples: usize,
    last_error: Option<SidError>,
}

impl SidPlayer {
    pub fn new(bytes: &[u8], song: usize, sample_rate: u32) -> Result<Self, SidError> {
        let file = format::parse(bytes)?;
        if file.kind == Kind::Rsid {
            return Err(SidError::RsidNotSupported);
        }
        if file.play_address == 0 {
            return Err(SidError::SelfDrivenNotSupported);
        }
        if file.mus_player {
            return Err(SidError::UnsupportedFeature(
                "Compute!'s Sidplayer MUS data",
            ));
        }
        if file.second_sid_address != 0 || file.third_sid_address != 0 {
            return Err(SidError::UnsupportedFeature("multi-SID hardware"));
        }
        if song >= usize::from(file.songs) {
            return Err(SidError::NoSuchSong);
        }
        let clock = if file.clock == Clock::Ntsc {
            NTSC_CLOCK
        } else {
            PAL_CLOCK
        };
        let sample_rate = sample_rate.max(1);
        let screen_cycles = match file.speed(song) {
            Speed::Cia => None,
            Speed::Vbi if file.clock == Clock::Ntsc => Some((clock / 60) as u32),
            Speed::Vbi => Some((clock / 50) as u32),
        };
        let mut host = C64Host::new(clock, sample_rate, file.model);
        // 60 calls a second, unless the tune sets a rate of its own.
        host.set_cia_timer_a(if file.clock == Clock::Ntsc {
            0x4295
        } else {
            0x4025
        });
        host.load(file.load_address, &file.data);
        // The PSID environment byte: zero NTSC, one PAL.
        host.load(0x02a6, &[u8::from(file.clock != Clock::Ntsc)]);
        let mut player = Self {
            file,
            host,
            song,
            screen_cycles,
            sample_rate,
            samples: Vec::with_capacity(longest_frame(clock, sample_rate)),
            voices: std::array::from_fn(|_| Vec::with_capacity(longest_frame(clock, sample_rate))),
            drained: std::array::from_fn(|_| Vec::with_capacity(DRAIN_AT * 2)),
            frame_samples: 0,
            last_error: None,
        };
        let init = player.file.init_address;
        player.host.cpu.regs.a = song as u8;
        if !player.call(init, INIT_BUDGET) {
            return Err(player.failure(SidError::InitDidNotReturn));
        }
        player.host.sid.drain_buffer_into(&mut player.samples);
        player.clear();
        Ok(player)
    }

    /// Cycles from one call of the play routine to the next.
    ///
    /// Read each time, because a tune may change the timer as it plays. A
    /// timer too short to fill one sample would stall the caller.
    fn cycles_per_frame(&self) -> u64 {
        let least = self.host.sid.cpu_frequency() / u64::from(self.sample_rate) + 1;
        match self.screen_cycles {
            Some(cycles) => u64::from(cycles),
            None => (u64::from(self.host.cia_timer_a()) + 1).max(least),
        }
    }

    pub fn frame(&mut self) -> Result<(), SidError> {
        if let Some(error) = self.last_error.clone() {
            return Err(error);
        }
        self.clear();
        let start = self.host.cpu.total_cycles;
        let address = self.file.play_address;
        if !self.call(address, PLAY_BUDGET) {
            return Err(self.failure(SidError::PlayDidNotReturn));
        }
        let cycles = self.cycles_per_frame();
        while self.host.cpu.total_cycles.wrapping_sub(start) < cycles {
            self.host.sid.tick();
            self.host.cpu.total_cycles = self.host.cpu.total_cycles.wrapping_add(1);
            self.drain(DRAIN_AT);
        }
        self.drain(0);
        self.frame_samples = self.samples.len();
        Ok(())
    }

    fn clear(&mut self) {
        self.samples.clear();
        for voice in &mut self.voices {
            voice.clear();
        }
    }

    /// Take the chip's samples once it has more than `limit`, so that its own
    /// buffers never have to grow on the audio thread.
    fn drain(&mut self, limit: usize) {
        if self.host.sid.buffer_len() <= limit {
            return;
        }
        let [mix, voices @ ..] = &mut self.drained;
        self.host.sid.drain_channel_buffers_into(voices);
        self.host.sid.drain_buffer_into(mix);
        self.samples.extend_from_slice(mix);
        for (voice, drained) in self.voices.iter_mut().zip(voices) {
            voice.extend_from_slice(drained);
        }
    }

    #[must_use]
    pub fn last_error(&self) -> Option<&SidError> {
        self.last_error.as_ref()
    }

    fn failure(&self, fallback: SidError) -> SidError {
        self.host.needed_rom.map_or(fallback, SidError::NeedsRom)
    }

    fn call(&mut self, address: u16, budget: u32) -> bool {
        self.host.prepare_call(address);
        self.host.cpu.halted = false;
        let saved_sp = self.host.cpu.regs.sp;
        let pushed_sp = saved_sp.wrapping_sub(2);
        self.host.cpu.regs.sp = pushed_sp;
        let return_address = SENTINEL.wrapping_sub(1).to_le_bytes();
        self.host.poke(
            0x0100 | u16::from(pushed_sp.wrapping_add(1)),
            return_address[0],
        );
        self.host.poke(
            0x0100 | u16::from(pushed_sp.wrapping_add(2)),
            return_address[1],
        );
        self.host.prime_fetch(address);
        for _ in 0..budget {
            let rom_before = self.host.needed_rom;
            self.host.step();
            self.drain(DRAIN_AT);
            if self.host.cpu.instruction_complete() && self.host.cpu.regs.pc == SENTINEL {
                // The core has already presented the following opcode fetch.
                // That is our host-only return sentinel, not tune activity.
                self.host.needed_rom = rom_before;
                return true;
            }
            if self.host.needed_rom.is_some() {
                self.host.cpu.regs.sp = saved_sp;
                return false;
            }
        }
        self.host.cpu.regs.sp = saved_sp;
        false
    }
}

impl FrameSource for SidPlayer {
    fn frame(&mut self) {
        if let Err(error) = SidPlayer::frame(self) {
            self.last_error = Some(error);
            // Silence, not the last frame over and over.
            self.frame_samples = 0;
        }
    }
    fn render_frame(&mut self, out: &mut [f32]) -> usize {
        let frames = self.frame_samples.min(out.len() / 2);
        for (slot, &sample) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(self.samples.iter())
            .take(frames)
        {
            let sample = sample.clamp(-1.0, 1.0);
            slot[0] = sample;
            slot[1] = sample;
        }
        frames
    }
    fn samples_per_frame(&self) -> usize {
        self.frame_samples.max(1)
    }
    fn song(&self) -> usize {
        self.song
    }
    fn longest_frame(&self) -> usize {
        longest_frame(self.host.sid.cpu_frequency(), self.sample_rate)
    }
    fn voice_samples(&self, voice: usize) -> &[f32] {
        self.voices.get(voice).map_or(&[], Vec::as_slice)
    }
    fn voice_pitch(&self, voice: usize) -> Option<f32> {
        let sid = &self.host.sid;
        let level = sid.envelopes.get(voice)?.level;
        let voice = sid.voices.get(voice)?;
        // Bits 4 to 6 choose a triangle, a sawtooth or a pulse. Noise, bit 7,
        // has no pitch.
        let sounds = level > 0 && voice.control & 0x70 != 0 && voice.frequency > 0;
        sounds.then(|| f32::from(voice.frequency) * sid.cpu_frequency() as f32 / 16_777_216.0)
    }
    fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        let voices = [SidChannel::Voice1, SidChannel::Voice2, SidChannel::Voice3];
        if let Some(&channel) = voices.get(voice) {
            self.host.sid.set_audio_channel_enabled(channel, !muted);
        }
    }
}
