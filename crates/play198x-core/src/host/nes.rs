//! The small NES-shaped host an NSF tune runs on: a processor, its built-in
//! sound chip, RAM, and the tune in 4 KB banks. There is no picture chip and
//! no controller, and nothing raises an interrupt.

use emu198x_mos_6502::M6502;
pub use emu198x_ricoh_apu_2a03::{Apu, ApuChannel, ApuRegion};

const BANK_LEN: usize = 0x1000;

/// Cycles the processor waits while the sound chip fetches a sample byte.
/// It is three or four on the machine, depending on what was interrupted.
const FETCH_CYCLES: u8 = 4;

pub struct NesHost {
    pub cpu: M6502,
    pub apu: Apu,
    ram: Box<[u8; 0x800]>,
    /// The 8 KB at $6000 that many cartridges had.
    cartridge_ram: Box<[u8; 0x2000]>,
    /// The tune, padded so that it fills whole banks.
    rom: Vec<u8>,
    /// Which bank each eighth of $8000-$FFFF shows.
    banks: [u8; 8],
    /// Whether the processor is running the tune's code. The sound chip
    /// always runs.
    pub cpu_running: bool,
    stall: u8,
    cycle_is_odd: bool,
}

impl NesHost {
    /// `padding` is how far into the first bank `data` begins.
    #[must_use]
    pub fn new(region: ApuRegion, sample_rate: u32, padding: usize, data: &[u8]) -> Self {
        let mut apu = Apu::new_with_region(region);
        apu.set_sample_rate(sample_rate);
        let mut rom = vec![0; (padding + data.len()).next_multiple_of(BANK_LEN)];
        rom[padding..padding + data.len()].copy_from_slice(data);
        Self {
            cpu: M6502::new_2a03(),
            apu,
            ram: Box::new([0; 0x800]),
            cartridge_ram: Box::new([0; 0x2000]),
            rom,
            banks: std::array::from_fn(|bank| bank as u8),
            cpu_running: false,
            stall: 0,
            cycle_is_odd: false,
        }
    }

    /// One cycle of the processor's clock.
    pub fn step(&mut self) {
        if self.stall > 0 {
            self.stall -= 1;
        } else if self.cpu_running {
            self.cpu.tick();
            let address = self.cpu.addr;
            if self.cpu.rw {
                self.cpu.data_in = self.read(address);
            } else {
                self.write(address, self.cpu.data);
            }
        }
        self.cycle_is_odd = !self.cycle_is_odd;
        self.apu.cpu_cycle_odd = self.cycle_is_odd;
        self.apu.tick();
        if self.apu.dmc.dma_pending {
            if self.apu.dmc.bytes_remaining > 0 {
                let byte = self.read(self.apu.dmc.current_address);
                self.apu.dmc.receive_dma_byte(byte);
                self.stall = FETCH_CYCLES;
            } else {
                self.apu.dmc.dma_pending = false;
            }
        }
    }

    pub fn prime_fetch(&mut self, address: u16) {
        self.cpu.regs.pc = address;
        self.cpu.data_in = self.read(address);
    }

    pub fn read(&mut self, address: u16) -> u8 {
        let at = usize::from(address);
        match address {
            0x0000..=0x1fff => self.ram[at & 0x7ff],
            0x4015 => self.apu.read(address),
            0x6000..=0x7fff => self.cartridge_ram[at - 0x6000],
            0x8000..=0xffff => {
                let bank = usize::from(self.banks[(at - 0x8000) / BANK_LEN]);
                let at = bank * BANK_LEN + at % BANK_LEN;
                self.rom.get(at).copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    pub fn write(&mut self, address: u16, value: u8) {
        let at = usize::from(address);
        match address {
            0x0000..=0x1fff => self.ram[at & 0x7ff] = value,
            0x4000..=0x4013 | 0x4015 | 0x4017 => self.apu.write(address, value),
            0x5ff8..=0x5fff => self.banks[at - 0x5ff8] = value,
            0x6000..=0x7fff => self.cartridge_ram[at - 0x6000] = value,
            _ => {}
        }
    }
}
