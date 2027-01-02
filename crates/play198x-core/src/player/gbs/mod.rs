//! Playback for Game Boy tunes: a game's own music code, called each time the
//! screen finishes a picture or the timer runs out.

pub mod format;

use crate::host::game_boy::{CLOCK_HZ, Events, GameBoyHost, PICTURE_CLOCKS};
use crate::player::dc::DcBlocker;
use crate::player::pump::{FrameSource, VOICES};
use emu198x_nintendo_game_boy_apu::Apu;
use format::{GbsError, GbsFile};

/// Where the tune's routines return to. The machine has nothing here, so
/// reaching it can only mean that a routine has finished.
const SENTINEL: u16 = 0xfea0;
/// Two seconds, after which an init routine is taken to be waiting rather
/// than working.
const INIT_BUDGET: u32 = 2 * CLOCK_HZ / 4;
/// The two pulses, the wave channel and noise.
const CHANNELS: usize = 4;

/// The sound chip's output on its way to samples: each channel's level,
/// averaged over the time a sample lasts.
struct Output {
    sample_rate: u32,
    /// Clocks towards the next sample, times the sample rate.
    phase: u32,
    sums: [u32; CHANNELS],
    readings: u32,
    muted: [bool; CHANNELS],
    mix: Vec<[f32; 2]>,
    mix_dc: [DcBlocker; 2],
    voices: [Vec<f32>; CHANNELS],
    voice_dc: [DcBlocker; CHANNELS],
    /// Whether each channel has made any sound this frame.
    sounding: [bool; CHANNELS],
}

/// The most samples one frame can hold.
fn longest_frame(sample_rate: u32) -> usize {
    (u64::from(PICTURE_CLOCKS) * u64::from(sample_rate) / u64::from(CLOCK_HZ)) as usize + 2
}

impl Output {
    fn new(sample_rate: u32) -> Self {
        let longest = longest_frame(sample_rate);
        Self {
            sample_rate,
            phase: 0,
            sums: [0; CHANNELS],
            readings: 0,
            muted: [false; CHANNELS],
            mix: Vec::with_capacity(longest),
            mix_dc: std::array::from_fn(|_| DcBlocker::new(sample_rate)),
            voices: std::array::from_fn(|_| Vec::with_capacity(longest)),
            voice_dc: std::array::from_fn(|_| DcBlocker::new(sample_rate)),
            sounding: [false; CHANNELS],
        }
    }

    /// Read the chip, two clocks after the last time.
    fn take(&mut self, apu: &Apu) {
        let (pulses, others) = (apu.pcm12(), apu.pcm34());
        let levels = [pulses & 15, pulses >> 4, others & 15, others >> 4];
        for (sum, level) in self.sums.iter_mut().zip(levels) {
            *sum += u32::from(level);
        }
        self.readings += 1;
        self.phase += 2 * self.sample_rate;
        if self.phase < CLOCK_HZ {
            return;
        }
        self.phase -= CLOCK_HZ;
        let full = (15 * self.readings) as f32;
        let levels = self.sums.map(|sum| sum as f32 / full);
        self.sums = [0; CHANNELS];
        self.readings = 0;

        let (volume, routing) = (apu.read(0xff24), apu.read(0xff25));
        let side = |shift: u8| {
            let sum: f32 = (0..CHANNELS)
                .filter(|&channel| !self.muted[channel] && routing >> shift & 1 << channel != 0)
                .map(|channel| levels[channel])
                .sum();
            sum * f32::from((volume >> shift & 7) + 1) / (8 * CHANNELS) as f32
        };
        let (left, right) = (side(4), side(0));
        self.mix
            .push([self.mix_dc[0].filter(left), self.mix_dc[1].filter(right)]);
        for (channel, &level) in levels.iter().enumerate() {
            self.sounding[channel] |= level > 0.0;
            self.voices[channel].push(self.voice_dc[channel].filter(level));
        }
    }

    fn clear(&mut self) {
        self.mix.clear();
        for voice in &mut self.voices {
            voice.clear();
        }
        self.sounding = [false; CHANNELS];
    }
}

/// The tune's routines that are due, as the interrupts behind them would be.
#[derive(Default)]
struct Due {
    /// The tune's own handler for the screen.
    picture: bool,
    play: bool,
    /// The tune's own handler for the timer.
    timer: bool,
}

pub struct GbsPlayer {
    pub file: GbsFile,
    host: GameBoyHost,
    song: usize,
    due: Due,
    /// Clocks run past the end of the last frame.
    overrun: u32,
    output: Output,
    last_error: Option<GbsError>,
}

impl GbsPlayer {
    pub fn new(bytes: &[u8], song: usize, sample_rate: u32) -> Result<Self, GbsError> {
        let file = format::parse(bytes)?;
        if song >= usize::from(file.songs) {
            return Err(GbsError::NoSuchSong);
        }
        let mut host = GameBoyHost::new(file.load_address, &file.data, file.is_double_speed());
        // As the machine's own start-up code leaves the sound chip, but for the
        // volume of its chime. Some tunes read back the first pulse's shape.
        for (register, value) in [
            (0xff26, 0x80),
            (0xff11, 0x80),
            (0xff24, 0x77),
            (0xff25, 0xf3),
        ] {
            host.write(register, value);
        }
        for (at, register) in (0xff30..=0xff3f).enumerate() {
            host.write(register, if at % 2 == 0 { 0x00 } else { 0xff });
        }
        host.write(0xff05, file.timer_modulo);
        host.write(0xff06, file.timer_modulo);
        host.write(0xff07, file.timer_control);
        host.cpu.a = song as u8;
        let mut player = Self {
            host,
            song,
            due: Due::default(),
            overrun: 0,
            output: Output::new(sample_rate.clamp(1, CLOCK_HZ / 2)),
            last_error: None,
            file,
        };
        player.begin(player.file.init_address);
        for _ in 0..INIT_BUDGET {
            // Some games start their music and then wait for ever for the next
            // picture. Leave such a routine there, and call the play routine
            // as the picture would have.
            if !player.host.cpu_running || player.host.cpu.halt_mode {
                break;
            }
            player.step();
            if player.output.mix.len() == player.output.mix.capacity() {
                player.output.clear();
            }
        }
        while player.host.cpu_running && !player.host.cpu.instruction_complete() {
            player.step();
        }
        if player.host.cpu.diag_unimplemented {
            return Err(GbsError::Stopped);
        }
        player.host.cpu_running = false;
        player.due = Due::default();
        player.output.clear();
        Ok(player)
    }

    /// Run for as long as the screen takes over a picture, calling the tune's
    /// routines as they fall due.
    ///
    /// A routine still going when it is due again finishes first, then runs
    /// once more, as an interrupt held off would.
    pub fn frame(&mut self) -> Result<(), GbsError> {
        if let Some(error) = self.last_error.clone() {
            return Err(error);
        }
        self.output.clear();
        let mut clocks = self.overrun;
        while clocks < PICTURE_CLOCKS {
            self.step();
            clocks += if self.host.double_speed { 2 } else { 4 };
        }
        self.overrun = clocks - PICTURE_CLOCKS;
        if self.host.cpu.diag_unimplemented {
            self.last_error = Some(GbsError::Stopped);
            return Err(GbsError::Stopped);
        }
        Ok(())
    }

    #[must_use]
    pub fn last_error(&self) -> Option<&GbsError> {
        self.last_error.as_ref()
    }

    /// Start one of the tune's routines, as if by CALL from [`SENTINEL`].
    fn begin(&mut self, address: u16) {
        let [low, high] = SENTINEL.to_le_bytes();
        let stack = self.file.stack_pointer;
        self.host.write(stack.wrapping_sub(1), high);
        self.host.write(stack.wrapping_sub(2), low);
        self.host.cpu.sp = stack.wrapping_sub(2);
        self.host.jump(address);
        self.host.cpu_running = true;
    }

    fn step(&mut self) {
        if !self.host.cpu_running {
            let load = self.file.load_address;
            if std::mem::take(&mut self.due.picture) {
                self.begin(load.wrapping_add(0x40));
            } else if std::mem::take(&mut self.due.play) {
                self.begin(self.file.play_address);
            } else if std::mem::take(&mut self.due.timer) {
                self.begin(load.wrapping_add(0x48));
            }
        }
        let output = &mut self.output;
        let events = self.host.step(|apu| output.take(apu));
        if self.host.cpu_running
            && self.host.cpu.instruction_complete()
            && self.host.cpu.pc == SENTINEL
        {
            self.host.cpu_running = false;
        }
        self.note(events);
    }

    fn note(&mut self, events: Events) {
        let handlers = self.file.has_handlers();
        let calls_play = if self.file.uses_timer() && !handlers {
            events.timer_ran_out
        } else {
            events.picture_done
        };
        self.due.picture |= handlers && events.picture_done;
        self.due.play |= calls_play;
        self.due.timer |= handlers && events.timer_ran_out;
        // A routine that waits for an interrupt wakes on any of them.
        if events.picture_done || events.timer_ran_out {
            self.host.cpu.halt_mode = false;
        }
        self.host.cpu.stopped = false;
    }
}

impl FrameSource for GbsPlayer {
    fn frame(&mut self) {
        if GbsPlayer::frame(self).is_err() {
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
    fn song(&self) -> usize {
        self.song
    }
    fn longest_frame(&self) -> usize {
        longest_frame(self.output.sample_rate)
    }
    fn voice_samples(&self, voice: usize) -> &[f32] {
        self.output.voices.get(voice).map_or(&[], Vec::as_slice)
    }
    /// The note written to the chip. A sweep, which the chip does by itself,
    /// isn't followed. Noise has no pitch to name.
    fn voice_pitch(&self, voice: usize) -> Option<f32> {
        let sounds = self.output.sounding.get(voice).copied().unwrap_or(false);
        self.host.frequency(voice).filter(|_| sounds)
    }
    fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        if let Some(slot) = self.output.muted.get_mut(voice) {
            *slot = muted;
        }
    }
}

const _: () = assert!(CHANNELS <= VOICES);
