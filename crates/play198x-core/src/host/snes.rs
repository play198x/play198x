//! The SNES's sound module, which an SPC file is a snapshot of: a processor of
//! its own, the S-DSP sound chip, 64 KB of RAM that the two share, and three
//! timers.
//!
//! On the console the module starts by running a 64-byte ROM that loads a
//! program from the main processor. A snapshot is taken after that, so the ROM
//! is not here. Where a snapshot has it switched in, reads see the bytes the
//! file holds for that part of memory.

use emu198x_sony_s_dsp::{SDsp, STEPS_PER_SAMPLE};
use emu198x_sony_spc700::{BusCycle, Halt, Registers, Spc700};

/// Processor cycles in one output sample of the sound chip.
pub const SAMPLE_CYCLES: u32 = STEPS_PER_SAMPLE as u32;
pub use emu198x_sony_s_dsp::SAMPLE_RATE;

/// The register that starts voices.
const KEY_ON: u8 = 0x4c;
/// Where the start-up ROM sits when it is switched in.
const ROM: u16 = 0xffc0;

/// Counts up to its target, then adds one to a four-bit count that reading
/// clears.
#[derive(Default)]
struct Timer {
    on: bool,
    target: u8,
    ticks: u8,
    count: u8,
}

impl Timer {
    fn tick(&mut self) {
        if !self.on {
            return;
        }
        self.ticks = self.ticks.wrapping_add(1);
        // A target of zero is 256.
        if self.ticks == self.target {
            self.ticks = 0;
            self.count = (self.count + 1) & 0x0f;
        }
    }
}

pub struct SnesHost {
    cpu: Spc700,
    pub(crate) dsp: SDsp,
    timers: [Timer; 3],
    /// Cycles since the start, for the timers.
    clock: u8,
    /// What the main processor last sent, which nothing changes now.
    ports: [u8; 4],
    spare: [u8; 2],
    dsp_address: u8,
    rom: [u8; 64],
    rom_on: bool,
    /// Each voice's volume as the tune set it, left then right.
    volumes: [[u8; 2]; 8],
    muted: [bool; 8],
}

impl SnesHost {
    /// Carry on from a snapshot. `under_rom` is the RAM that the start-up ROM
    /// hides while it is switched in.
    #[must_use]
    pub fn new(regs: Registers, ram: &[u8], dsp: &[u8], under_rom: Option<&[u8]>) -> Self {
        let mut host = Self {
            cpu: Spc700::with_registers(regs),
            dsp: SDsp::new(),
            timers: Default::default(),
            clock: 0,
            ports: [0; 4],
            spare: [0; 2],
            dsp_address: 0,
            rom: [0; 64],
            rom_on: false,
            volumes: [[0; 2]; 8],
            muted: [false; 8],
        };
        for (address, &value) in (0..0x80).zip(dsp).filter(|it| it.0 != KEY_ON) {
            host.write_dsp(address, value);
        }
        // The chip picks up where its echo is as it goes. Let it do that
        // before there is anything in the RAM for a stray echo to land on.
        for _ in 0..SAMPLE_CYCLES {
            host.dsp.tick();
        }
        host.dsp.drain_samples();

        let own = host.dsp.ram_mut();
        let length = own.len().min(ram.len());
        own[..length].copy_from_slice(&ram[..length]);

        let io = |address: usize| ram.get(address).copied().unwrap_or(0);
        let control = io(0xf1);
        host.dsp_address = io(0xf2);
        host.ports = std::array::from_fn(|port| io(0xf4 + port));
        host.spare = std::array::from_fn(|byte| io(0xf8 + byte));
        for (n, timer) in host.timers.iter_mut().enumerate() {
            timer.on = control >> n & 1 != 0;
            timer.target = io(0xfa + n);
            timer.count = io(0xfd + n) & 0x0f;
        }
        host.rom_on = control & 0x80 != 0;
        let top = usize::from(ROM);
        host.rom.copy_from_slice(&host.dsp.ram()[top..]);
        if let Some(under) = under_rom.filter(|it| host.rom_on && it.len() == 64) {
            host.dsp.ram_mut()[top..].copy_from_slice(under);
        }

        // The echo is the last thing the console was playing, and in many
        // files it is only noise. Start it silent.
        let register = |address: usize| dsp.get(address).copied().unwrap_or(0);
        if register(0x6c) & 0x20 == 0 {
            let from = usize::from(register(0x6d)) << 8;
            let length = usize::from(register(0x7d) & 0x0f) << 11;
            let to = (from + length).min(0x1_0000);
            host.dsp.ram_mut()[from..to].fill(0);
        }
        // A snapshot can't hold a note that is under way, only the order to start
        // it, which the tune may be about to take back. Let the chip act on it:
        // it looks every other sample.
        host.write_dsp(KEY_ON, register(usize::from(KEY_ON)));
        for _ in 0..2 * SAMPLE_CYCLES {
            host.dsp.tick();
        }
        host.dsp.drain_samples();
        host.cpu.tick();
        host
    }

    /// One cycle of the processor, and a step of the sound chip.
    pub fn step(&mut self) {
        self.dsp.tick();
        self.clock = self.clock.wrapping_add(1);
        if self.clock.is_multiple_of(16) {
            self.timers[2].tick();
        }
        if self.clock.is_multiple_of(128) {
            self.timers[0].tick();
            self.timers[1].tick();
        }
        match self.cpu.bus_cycle() {
            BusCycle::Read(address) => self.cpu.data_in = self.read(address),
            BusCycle::Write(address, value) => self.write(address, value),
            BusCycle::Idle => {}
        }
        self.cpu.tick();
    }

    /// Whether the program has stopped the processor. Only a reset would start
    /// it again.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.cpu.regs.halt != Halt::None
    }

    /// What a voice is putting out, from -1.0 to 1.0, at the louder of its two
    /// volumes. Muting makes no difference to it.
    #[must_use]
    pub fn voice_level(&self, voice: usize) -> f32 {
        let output = self.dsp.read((voice as u8) << 4 | 9) as i8;
        let [left, right] = self.volumes[voice].map(|it| (it as i8).unsigned_abs());
        f32::from(output) * f32::from(left.max(right)) / (128.0 * 128.0)
    }

    /// Take a voice out of the mix and the echo, or put it back. The tune
    /// still reads the volumes it wrote.
    pub fn set_muted(&mut self, voice: usize, muted: bool) {
        self.muted[voice] = muted;
        for (side, volume) in self.volumes[voice].into_iter().enumerate() {
            let heard = if muted { 0 } else { volume };
            self.dsp.write((voice as u8) << 4 | side as u8, heard);
        }
    }

    fn read_dsp(&self, address: u8) -> u8 {
        let (voice, register) = (address >> 4 & 7, address & 0x0f);
        match register {
            0 | 1 => self.volumes[usize::from(voice)][usize::from(register)],
            _ => self.dsp.read(address),
        }
    }

    fn write_dsp(&mut self, address: u8, value: u8) {
        // The top half only reads.
        if address & 0x80 != 0 {
            return;
        }
        let (voice, register) = (usize::from(address >> 4), usize::from(address & 0x0f));
        let mut heard = value;
        if register < 2 {
            self.volumes[voice][register] = value;
            if self.muted[voice] {
                heard = 0;
            }
        }
        self.dsp.write(address, heard);
    }

    fn read(&mut self, address: u16) -> u8 {
        match address {
            0xf0 | 0xf1 | 0xfa..=0xfc => 0,
            0xf2 => self.dsp_address,
            0xf3 => self.read_dsp(self.dsp_address),
            0xf4..=0xf7 => self.ports[usize::from(address - 0xf4)],
            0xf8 | 0xf9 => self.spare[usize::from(address - 0xf8)],
            0xfd..=0xff => std::mem::take(&mut self.timers[usize::from(address - 0xfd)].count),
            ROM.. if self.rom_on => self.rom[usize::from(address - ROM)],
            _ => self.dsp.ram()[usize::from(address)],
        }
    }

    fn write(&mut self, address: u16, value: u8) {
        // Every write reaches the RAM, whatever else it does.
        self.dsp.ram_mut()[usize::from(address)] = value;
        match address {
            0xf1 => {
                for (n, timer) in self.timers.iter_mut().enumerate() {
                    let on = value >> n & 1 != 0;
                    if on && !timer.on {
                        (timer.ticks, timer.count) = (0, 0);
                    }
                    timer.on = on;
                }
                for (pair, bit) in self.ports.chunks_mut(2).zip([0x10, 0x20]) {
                    if value & bit != 0 {
                        pair.fill(0);
                    }
                }
                self.rom_on = value & 0x80 != 0;
            }
            0xf2 => self.dsp_address = value,
            0xf3 => self.write_dsp(self.dsp_address, value),
            0xf8 | 0xf9 => self.spare[usize::from(address - 0xf8)] = value,
            0xfa..=0xfc => self.timers[usize::from(address - 0xfa)].target = value,
            _ => {}
        }
    }
}
