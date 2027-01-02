//! The small Game Boy-shaped host a GBS tune runs on: a processor, the sound
//! chip, the timer, RAM, and the tune in 16 KB banks. There is no picture, but
//! the registers that say how far down the screen it has got still count.

use crate::player::gbs::format::asks_for_double_speed;
use emu198x_nintendo_game_boy_apu::Apu;
use emu198x_sharp_lr35902::Sm83;

/// The clock everything is divided from.
pub const CLOCK_HZ: u32 = emu198x_nintendo_game_boy_apu::MASTER_HZ;
/// Clocks from one picture to the next.
pub const PICTURE_CLOCKS: u32 = 154 * LINE_CLOCKS;
const LINE_CLOCKS: u32 = 456;
const PICTURE_LINES: u32 = 144;
const BANK_LEN: usize = 0x4000;

/// What a cycle of the processor brought about.
#[derive(Clone, Copy, Default)]
pub struct Events {
    pub picture_done: bool,
    pub timer_ran_out: bool,
}

pub struct GameBoyHost {
    pub cpu: Sm83,
    pub apu: Apu,
    /// The tune, padded so that it fills whole banks.
    rom: Vec<u8>,
    /// Which bank shows at $4000.
    bank: usize,
    /// $A000 to $DFFF: the cartridge's RAM, then the machine's own.
    ram: Box<[u8; 0x4000]>,
    /// $FF00 to $FFFF, for the registers that nothing here acts on, and the
    /// processor's own RAM.
    high: [u8; 0x100],
    /// Whether the processor is running the tune's code. The sound chip and
    /// the timer always run.
    pub cpu_running: bool,
    pub(crate) double_speed: bool,
    /// Clocks since the start, which the divider register shows.
    clocks: u16,
    /// Clocks into the picture.
    picture: u32,
    /// Clocks towards the timer's next count.
    timer: u32,
    /// The frequency registers of the two pulses and the wave channel.
    frequencies: [u16; 3],
    /// Clocks since the start, which nothing resets.
    #[cfg(test)]
    pub now: u64,
    /// Every write to the sound chip: when, where and what.
    #[cfg(test)]
    pub written: Vec<(u64, u16, u8)>,
}

impl GameBoyHost {
    /// `load_address` is where `data` begins.
    #[must_use]
    pub fn new(load_address: u16, data: &[u8], double_speed: bool) -> Self {
        let load = usize::from(load_address);
        let banks = (load + data.len()).div_ceil(BANK_LEN).max(2);
        let mut rom = vec![0; banks.next_power_of_two() * BANK_LEN];
        rom[load..load + data.len()].copy_from_slice(data);
        // The short calls to fixed addresses land in the tune's own table.
        for vector in (0..0x40_u16).step_by(8) {
            let at = usize::from(vector);
            if at + 3 <= load {
                let [low, high] = load_address.wrapping_add(vector).to_le_bytes();
                rom[at..at + 3].copy_from_slice(&[0xc3, low, high]);
            }
        }
        let mut apu = Apu::new();
        // Games for either machine play on a Color, and its sound chip has
        // fewer traps.
        apu.set_color(true);
        Self {
            cpu: Sm83::new(),
            apu,
            rom,
            bank: 1,
            ram: Box::new([0; 0x4000]),
            high: [0; 0x100],
            cpu_running: false,
            double_speed,
            clocks: 0,
            picture: 0,
            timer: 0,
            frequencies: [0; 3],
            #[cfg(test)]
            now: 0,
            #[cfg(test)]
            written: Vec::new(),
        }
    }

    /// One cycle of the processor's clock. `each` is called after every other
    /// clock of the sound chip, as often as its channels can change.
    pub fn step(&mut self, mut each: impl FnMut(&Apu)) -> Events {
        if self.cpu_running {
            self.cpu.tick();
            let address = self.cpu.addr;
            if self.cpu.rd {
                self.cpu.data_in = self.read(address);
            } else if self.cpu.wr {
                self.write(address, self.cpu.data);
            }
        }
        let clocks = if self.double_speed { 2 } else { 4 };
        for _ in 0..clocks {
            self.clocks = self.clocks.wrapping_add(1);
            self.apu.tick(self.clocks);
            if self.clocks & 1 == 0 {
                each(&self.apu);
            }
        }
        #[cfg(test)]
        {
            self.now += u64::from(clocks);
        }
        let line = self.picture / LINE_CLOCKS;
        self.picture = (self.picture + clocks) % PICTURE_CLOCKS;
        Events {
            picture_done: line + 1 == PICTURE_LINES && self.picture / LINE_CLOCKS == PICTURE_LINES,
            timer_ran_out: self.count(clocks),
        }
    }

    /// Run the timer on, and say whether it ran out.
    fn count(&mut self, clocks: u32) -> bool {
        let control = self.high[0x07];
        if control & 0x04 == 0 {
            return false;
        }
        let per_count = [1024, 16, 64, 256][usize::from(control & 3)];
        self.timer += clocks;
        let per_count = if self.double_speed {
            per_count / 2
        } else {
            per_count
        };
        if self.timer < per_count {
            return false;
        }
        self.timer = 0;
        let (count, ran_out) = self.high[0x05].overflowing_add(1);
        self.high[0x05] = if ran_out { self.high[0x06] } else { count };
        ran_out
    }

    /// Have the processor carry on from `address`.
    pub fn jump(&mut self, address: u16) {
        let mut cpu = Sm83::new();
        (cpu.a, cpu.f, cpu.b, cpu.c) = (self.cpu.a, self.cpu.f, self.cpu.b, self.cpu.c);
        (cpu.d, cpu.e, cpu.h, cpu.l) = (self.cpu.d, self.cpu.e, self.cpu.h, self.cpu.l);
        cpu.sp = self.cpu.sp;
        cpu.pc = address;
        cpu.addr = address;
        cpu.rd = true;
        cpu.mreq = true;
        cpu.data_in = self.read(address);
        self.cpu = cpu;
    }

    /// The pitch a channel is set to, in hertz: a pulse, or the wave channel
    /// playing its whole wave once a cycle.
    #[must_use]
    pub fn frequency(&self, channel: usize) -> Option<f32> {
        let period = 2048 - u32::from(*self.frequencies.get(channel)?);
        let steps = if channel == 2 { 64 } else { 32 };
        Some(CLOCK_HZ as f32 / (steps * period) as f32)
    }

    #[must_use]
    pub fn read(&self, address: u16) -> u8 {
        let at = usize::from(address);
        match address {
            0x0000..=0x3fff => self.rom[at],
            0x4000..=0x7fff => self.rom[self.bank * BANK_LEN + at - BANK_LEN],
            0xa000..=0xdfff => self.ram[at - 0xa000],
            0xe000..=0xfdff => self.ram[at - 0xc000],
            0xff04 => {
                let shift = if self.double_speed { 7 } else { 8 };
                (self.clocks >> shift) as u8
            }
            0xff10..=0xff3f => self.apu.read(address),
            0xff41 => {
                let mode = match (self.picture / LINE_CLOCKS, self.picture % LINE_CLOCKS) {
                    (PICTURE_LINES.., _) => 1,
                    (_, 0..80) => 2,
                    (_, 80..252) => 3,
                    _ => 0,
                };
                self.high[0x41] & 0xf8 | mode
            }
            0xff44 => (self.picture / LINE_CLOCKS) as u8,
            0xff4d => u8::from(self.double_speed) << 7,
            0xff00..=0xffff => self.high[at - 0xff00],
            _ => 0xff,
        }
    }

    pub fn write(&mut self, address: u16, value: u8) {
        let at = usize::from(address);
        match address {
            // As on most cartridges, asking for bank 0 gets bank 1.
            0x2000..=0x3fff => {
                self.bank = (usize::from(value) & (self.rom.len() / BANK_LEN - 1)).max(1);
            }
            0xa000..=0xdfff => self.ram[at - 0xa000] = value,
            0xe000..=0xfdff => self.ram[at - 0xc000] = value,
            0xff04 => self.clocks = 0,
            0xff07 => {
                // No machine has this bit, so a tune that writes it means what
                // a GBS header does by it.
                self.double_speed |= asks_for_double_speed(value);
                self.high[0x07] = value;
            }
            0xff10..=0xff3f => {
                #[cfg(test)]
                self.written.push((self.now, address, value));
                self.apu.write(address, value);
                let mut set = |channel: usize, mask: u16, bits: u16| {
                    let frequency = &mut self.frequencies[channel];
                    *frequency = *frequency & !mask | bits & mask;
                };
                match address {
                    0xff13 | 0xff18 | 0xff1d => {
                        set((at - 0xff13) / 5, 0x00ff, u16::from(value));
                    }
                    0xff14 | 0xff19 | 0xff1e => {
                        set((at - 0xff14) / 5, 0x0700, u16::from(value) << 8);
                    }
                    _ => {}
                }
            }
            0xff00..=0xffff => self.high[at - 0xff00] = value,
            _ => {}
        }
    }
}
