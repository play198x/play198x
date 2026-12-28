//! Playback for Atari 8-bit tunes: a program's own music code, called on a
//! timer, or left running to play samples by itself.

pub mod format;

use crate::host::atari::{AtariHost, BACK, IDLE, LINE_CYCLES, Pokey, Region};
use crate::player::dc::DcBlocker;
use crate::player::pump::{FrameSource, VOICES};
use emu198x_mos_6502::registers::{FLAG_I, FLAG_U, Registers};
use format::{Kind, SapError, SapFile};

/// Two seconds, after which an init routine is taken to be waiting rather
/// than working.
const INIT_BUDGET: u32 = 2 * 1_789_773;
const CHIP_CHANNELS: usize = 4;
/// The computer's own speaker, in a tune that uses it with one chip. A tune
/// for two has no voice to spare, and its speaker is only heard.
const SPEAKER: usize = CHIP_CHANNELS;

/// The sound chips' output on its way to samples: each channel's level,
/// averaged over the time a sample lasts.
struct Output {
    clock: u32,
    sample_rate: u32,
    /// Cycles towards the next sample, times the sample rate.
    phase: u32,
    sums: [u32; VOICES],
    speaker: u32,
    readings: u32,
    muted: [bool; VOICES],
    mix: Vec<[f32; 2]>,
    mix_dc: [DcBlocker; 2],
    /// Four for each chip, then perhaps the speaker.
    voices: Vec<Vec<f32>>,
    voice_dc: [DcBlocker; VOICES],
    /// Whether each channel has made any sound this frame.
    sounding: [bool; VOICES],
}

/// The most samples one frame, a picture long, can hold.
fn longest_frame(region: Region, sample_rate: u32) -> usize {
    let cycles = u64::from(region.lines() * LINE_CYCLES);
    (cycles * u64::from(sample_rate) / u64::from(region.cpu_hz())) as usize + 2
}

impl Output {
    fn new(region: Region, sample_rate: u32, voices: usize) -> Self {
        let longest = longest_frame(region, sample_rate);
        let voices = 0..voices;
        Self {
            clock: region.cpu_hz(),
            sample_rate,
            phase: 0,
            sums: [0; VOICES],
            speaker: 0,
            readings: 0,
            muted: [false; VOICES],
            mix: Vec::with_capacity(longest),
            mix_dc: std::array::from_fn(|_| DcBlocker::new(sample_rate)),
            voices: voices.map(|_| Vec::with_capacity(longest)).collect(),
            voice_dc: std::array::from_fn(|_| DcBlocker::new(sample_rate)),
            sounding: [false; VOICES],
        }
    }

    /// Read the chips, a cycle after the last time.
    fn take(&mut self, chips: &[Pokey], speaker: bool) {
        for (sums, chip) in self.sums.chunks_mut(CHIP_CHANNELS).zip(chips) {
            for (sum, level) in sums.iter_mut().zip(chip.channel_levels()) {
                *sum += u32::from(level);
            }
        }
        self.speaker += if speaker { 15 } else { 0 };
        self.readings += 1;
        self.phase += self.sample_rate;
        if self.phase < self.clock {
            return;
        }
        self.phase -= self.clock;
        let full = (15 * self.readings) as f32;
        let mut levels = self.sums.map(|sum| sum as f32 / full);
        let mut speaker = self.speaker as f32 / full;
        if self.voices.len() == SPEAKER + 1 {
            levels[SPEAKER] = speaker;
            speaker *= f32::from(u8::from(!self.muted[SPEAKER]));
        }
        self.sums = [0; VOICES];
        self.speaker = 0;
        self.readings = 0;

        // The first chip is the left speaker's. Alone, it is both's.
        let side = |chip: usize| {
            let first = chip % chips.len() * CHIP_CHANNELS;
            let channels = first..first + CHIP_CHANNELS;
            let heard = channels.filter(|&channel| !self.muted[channel]);
            let sum: f32 = heard.map(|channel| levels[channel]).sum();
            (sum + speaker) / CHIP_CHANNELS as f32
        };
        let (left, right) = (side(0), side(1));
        self.mix
            .push([self.mix_dc[0].filter(left), self.mix_dc[1].filter(right)]);
        for (channel, voice) in self.voices.iter_mut().enumerate() {
            self.sounding[channel] |= levels[channel] > 0.0;
            voice.push(self.voice_dc[channel].filter(levels[channel]));
        }
    }

    fn clear(&mut self) {
        self.mix.clear();
        for voice in &mut self.voices {
            voice.clear();
        }
        self.sounding = [false; VOICES];
    }
}

pub struct SapPlayer {
    pub file: SapFile,
    host: AtariHost,
    song: usize,
    /// Cycles until the play routine is next due.
    until_call: u32,
    due: bool,
    /// What the play routine of a digital tune broke in on.
    interrupted: Option<Registers>,
    output: Output,
    last_error: Option<SapError>,
}

impl SapPlayer {
    pub fn new(bytes: &[u8], song: usize, sample_rate: u32) -> Result<Self, SapError> {
        let file = format::parse(bytes)?;
        if song >= usize::from(file.songs) {
            return Err(SapError::NoSuchSong);
        }
        let region = if file.ntsc { Region::Ntsc } else { Region::Pal };
        let (chips, voices) = match (file.stereo, file.uses_speaker()) {
            (true, _) => (2, 2 * CHIP_CHANNELS),
            (false, true) => (1, SPEAKER + 1),
            (false, false) => (1, CHIP_CHANNELS),
        };
        let mut host = AtariHost::new(region, chips);
        for block in &file.blocks {
            for (address, &byte) in (usize::from(block.address)..).zip(&block.data) {
                host.ram[address] = byte;
            }
        }
        host.cpu.regs.sp = 0xff;
        host.cpu.regs.p = FLAG_U;
        host.jump(IDLE);
        let mut player = Self {
            host,
            song,
            until_call: 0,
            due: false,
            interrupted: None,
            output: Output::new(region, sample_rate.clamp(1, region.cpu_hz()), voices),
            last_error: None,
            file,
        };
        match player.file.kind {
            Kind::Called { init, .. } => {
                player.set_up(init, [song as u8, 0, 0]);
            }
            Kind::Cmc { player: at, music } => {
                let [low, high] = music.to_le_bytes();
                player.set_up(at.wrapping_add(3), [0x70, low, high]);
                player.set_up(at.wrapping_add(3), [0x00, song as u8, 0]);
            }
            Kind::Digital { init, .. } | Kind::SoftSynth { init } => {
                player.host.cpu.regs.a = song as u8;
                player.host.call(init, IDLE);
            }
        }
        if player.host.cpu.halted {
            return Err(SapError::Stopped);
        }
        player.output.clear();
        Ok(player)
    }

    /// Run a routine that gets the song ready, until it returns.
    fn set_up(&mut self, address: u16, [a, x, y]: [u8; 3]) {
        let regs = &mut self.host.cpu.regs;
        (regs.a, regs.x, regs.y) = (a, x, y);
        self.host.call(address, IDLE);
        for _ in 0..INIT_BUDGET {
            self.host.step();
            if self.host.is_at(IDLE) || self.host.cpu.halted {
                return;
            }
        }
        // Whatever it is waiting for, it is ready enough to be played. Leave
        // it between two instructions.
        while !self.host.cpu.instruction_complete() {
            self.host.step();
        }
        self.host.cpu.regs.sp = 0xff;
        self.host.cpu.regs.set_flag(FLAG_I, false);
        self.host.jump(IDLE);
    }

    /// Run for as long as the screen takes over a picture, calling the play
    /// routine as it falls due.
    ///
    /// A routine still going when it is due again finishes first, then runs
    /// once more.
    pub fn frame(&mut self) -> Result<(), SapError> {
        if let Some(error) = self.last_error.clone() {
            return Err(error);
        }
        self.output.clear();
        for _ in 0..self.host.region().lines() * LINE_CYCLES {
            self.step();
        }
        if self.host.cpu.halted {
            self.last_error = Some(SapError::Stopped);
            return Err(SapError::Stopped);
        }
        Ok(())
    }

    #[must_use]
    pub fn last_error(&self) -> Option<&SapError> {
        self.last_error.as_ref()
    }

    /// Output frames until the song is over, if it ends and the file says when.
    #[must_use]
    pub fn ends_after(&self) -> Option<u64> {
        let length = self.file.lengths[self.song].filter(|it| !it.loops)?;
        let frames = length.duration.as_millis() as u64 * u64::from(self.output.sample_rate);
        Some(frames / 1000)
    }

    /// Four for each sound chip, the left one's first. A tune for one chip that
    /// also uses the computer's own speaker has a fifth for that.
    #[must_use]
    pub fn voice_count(&self) -> usize {
        self.output.voices.len()
    }

    fn step(&mut self) {
        if self.until_call == 0 {
            self.until_call = u32::from(self.file.lines_per_call) * LINE_CYCLES;
            self.due = true;
        }
        self.until_call -= 1;
        if self.host.is_at(BACK)
            && let Some(regs) = self.interrupted.take()
        {
            self.host.jump(regs.pc);
            self.host.cpu.regs = regs;
        }
        if self.due {
            self.call_if_ready();
        }
        self.host.step();
        self.output.take(&self.host.pokeys, self.host.speaker());
    }

    fn call_if_ready(&mut self) {
        match self.file.kind {
            Kind::Called { play, .. } => self.call_when_idle(play),
            Kind::Cmc { player, .. } => self.call_when_idle(player.wrapping_add(6)),
            Kind::Digital { play, .. } => {
                let Some(play) = play else {
                    self.due = false;
                    return;
                };
                if self.interrupted.is_none() && self.host.cpu.instruction_complete() {
                    self.interrupted = Some(self.host.cpu.regs.clone());
                    self.host.call(play, BACK);
                    self.due = false;
                }
            }
            Kind::SoftSynth { .. } => {
                let ram = &mut self.host.ram;
                ram[0x45] = ram[0x45].wrapping_sub(1);
                if ram[0x45] == 0 {
                    ram[0xb07b] = ram[0xb07b].wrapping_add(1);
                }
                self.due = false;
            }
        }
    }

    fn call_when_idle(&mut self, play: u16) {
        if self.host.is_at(IDLE) {
            self.host.cpu.regs.sp = 0xff;
            self.host.call(play, IDLE);
            self.due = false;
        }
    }
}

/// How many cycles a channel's timer takes to run out, and what its control
/// register says to do with it. `None` when the channel only lends its timer
/// to the one it is joined with.
fn timer(chip: &Pokey, channel: usize) -> Option<(u32, u8)> {
    let (audf, audc, audctl) = (chip.audf(), chip.audc(), chip.audctl());
    let first = channel & !1;
    let (joined, fast) = match first {
        0 => (audctl & 0x10 != 0, audctl & 0x40 != 0),
        _ => (audctl & 0x08 != 0, audctl & 0x20 != 0),
    };
    if joined && channel == first {
        return None;
    }
    let count = if joined {
        u32::from(audf[first]) | u32::from(audf[channel]) << 8
    } else {
        u32::from(audf[channel])
    };
    let slow = if audctl & 1 != 0 { 114 } else { 28 };
    let cycles = match (joined, fast && (joined || channel == first)) {
        (true, true) => count + 7,
        (false, true) => count + 4,
        _ => (count + 1) * slow,
    };
    Some((cycles, audc[channel]))
}

impl FrameSource for SapPlayer {
    fn frame(&mut self) {
        if SapPlayer::frame(self).is_err() {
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
        longest_frame(self.host.region(), self.output.sample_rate)
    }
    fn voice_samples(&self, voice: usize) -> &[f32] {
        self.output.voices.get(voice).map_or(&[], Vec::as_slice)
    }
    /// The pitch of a pure tone, or of the buzz the chip makes by reading its
    /// shortest noise pattern over and over. Longer patterns are noise.
    fn voice_pitch(&self, voice: usize) -> Option<f32> {
        let chip = self.host.pokeys.get(voice / CHIP_CHANNELS)?;
        if !self.output.sounding[voice] {
            return None;
        }
        let (cycles, control) = timer(chip, voice % CHIP_CHANNELS)?;
        let turns = match control >> 4 {
            0xa | 0xe => 2,
            // The pattern is 15 cycles long, so how much of it the timer sees
            // depends on what the two have in common.
            0xc => match (cycles % 3, cycles % 5) {
                (0, 0) => return None,
                (0, _) => 5,
                (_, 0) => 3,
                _ => 15,
            },
            _ => return None,
        };
        Some(self.output.clock as f32 / (cycles * turns) as f32)
    }
    fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        if let Some(slot) = self.output.muted.get_mut(voice) {
            *slot = muted;
        }
    }
}
