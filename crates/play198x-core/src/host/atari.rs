//! The small Atari 8-bit-shaped host a SAP tune runs on: a processor, one or
//! two POKEY sound chips, the computer's own speaker, 64 KB of RAM, and as much of the screen's timing as
//! music code waits on. There is no picture and no operating system.

pub use emu198x_atari_pokey::Pokey;
use emu198x_mos_6502::M6502;

/// Cycles in a scanline.
pub const LINE_CYCLES: u32 = 114;
/// An endless loop the host supplies, in the part of the memory map a SAP
/// file must leave alone. A finished routine returns here, and interrupts
/// still arrive while the processor goes round it.
pub const IDLE: u16 = 0xd3f0;
/// Another, for a routine that broke into code which is still running.
pub const BACK: u16 = 0xd3f3;
/// The line at which the screen chip reports that the picture is done.
const PICTURE_LINES: u32 = 248;
/// Where in a line the processor carries on after waiting for its end.
const WAIT_ENDS: u32 = 105;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Pal,
    Ntsc,
}

impl Region {
    #[must_use]
    pub fn cpu_hz(self) -> u32 {
        match self {
            Self::Pal => 1_773_447,
            Self::Ntsc => 1_789_773,
        }
    }

    /// Scanlines from one picture to the next.
    #[must_use]
    pub fn lines(self) -> u32 {
        match self {
            Self::Pal => 312,
            Self::Ntsc => 262,
        }
    }
}

pub struct AtariHost {
    pub cpu: M6502,
    pub pokeys: Vec<Pokey>,
    pub ram: Box<[u8; 0x1_0000]>,
    region: Region,
    line: u32,
    line_cycle: u32,
    /// The processor is waiting for the end of the line.
    waiting: bool,
    /// What the screen chip says about why it last interrupted.
    status: u8,
    /// What was last written to the register for the speaker and the console
    /// keys.
    console: u8,
}

impl AtariHost {
    #[must_use]
    pub fn new(region: Region, chips: usize) -> Self {
        let mut pokeys: Vec<_> = (0..chips).map(|_| Pokey::new(region.cpu_hz())).collect();
        for pokey in &mut pokeys {
            for register in 0..=8 {
                pokey.write(register, 0);
            }
            pokey.write(0x0e, 0);
            pokey.write(0x0f, 3);
        }
        Self {
            cpu: M6502::new(),
            pokeys,
            ram: vec![0; 0x1_0000]
                .into_boxed_slice()
                .try_into()
                .unwrap_or_else(|_| unreachable!("the length is the one asked for")),
            region,
            line: 0,
            line_cycle: 0,
            waiting: false,
            status: 0x1f,
            console: 0,
        }
    }

    #[must_use]
    pub fn region(&self) -> Region {
        self.region
    }

    /// Whether the computer's own speaker is pushed out.
    #[must_use]
    pub fn speaker(&self) -> bool {
        self.console & 8 != 0
    }

    /// One cycle of the processor's clock.
    pub fn step(&mut self) {
        self.waiting &= self.line_cycle != WAIT_ENDS;
        // Nine cycles of every line go to refreshing the memory.
        let refreshing = (25..=57).contains(&self.line_cycle) && self.line_cycle % 4 == 1;
        if !refreshing && !self.waiting {
            self.cpu.irq = self.pokeys.iter().any(Pokey::irq_pending);
            self.cpu.tick();
            let address = self.cpu.addr;
            if self.cpu.rw {
                self.cpu.data_in = self.read(address);
            } else {
                self.write(address, self.cpu.data);
            }
        }
        for pokey in &mut self.pokeys {
            pokey.tick_chip();
        }
        self.line_cycle += 1;
        if self.line_cycle == LINE_CYCLES {
            self.line_cycle = 0;
            self.line = (self.line + 1) % self.region.lines();
            if self.line == PICTURE_LINES {
                self.status = 0x5f;
            }
        }
    }

    /// Whether the processor is about to go round the loop at `address`.
    #[must_use]
    pub fn is_at(&self, address: u16) -> bool {
        self.cpu.instruction_complete() && self.cpu.regs.pc == address
    }

    pub fn jump(&mut self, address: u16) {
        self.cpu.regs.pc = address;
        self.cpu.data_in = self.read(address);
    }

    /// Start a routine as if by JSR, so that it returns to `back`.
    pub fn call(&mut self, address: u16, back: u16) {
        for byte in back.wrapping_sub(1).to_be_bytes() {
            self.ram[0x100 + usize::from(self.cpu.regs.sp)] = byte;
            self.cpu.regs.sp = self.cpu.regs.sp.wrapping_sub(1);
        }
        self.jump(address);
    }

    /// Which chip an address reaches. With one, it fills the whole page.
    fn chip(&mut self, address: u16) -> &mut Pokey {
        let at = usize::from(address >> 4 & 1) % self.pokeys.len();
        &mut self.pokeys[at]
    }

    fn read(&mut self, address: u16) -> u8 {
        match address {
            // The television standard, which tunes check to keep their speed.
            0xd000..=0xd0ff if address & 0x1f == 0x14 => match self.region {
                Region::Pal => 0x01,
                Region::Ntsc => 0x0f,
            },
            // Nobody is pressing the console keys, but a line the tune holds
            // low reads as if they were.
            0xd000..=0xd0ff if address & 0x1f == 0x1f => !self.console & 7,
            0xd200..=0xd2ff => self.chip(address).read(address as u8 & 0x0f),
            // JMP, back to itself.
            IDLE | BACK => 0x4c,
            0xd3f1 => IDLE as u8,
            0xd3f4 => BACK as u8,
            0xd3f2 | 0xd3f5 => (IDLE >> 8) as u8,
            0xd400..=0xd4ff => match address & 0x0f {
                0x0b => (self.line / 2) as u8,
                0x0f => self.status,
                _ => self.ram[usize::from(address)],
            },
            _ => self.ram[usize::from(address)],
        }
    }

    fn write(&mut self, address: u16, value: u8) {
        match address {
            0xd000..=0xd0ff if address & 0x1f == 0x1f => self.console = value,
            0xd200..=0xd2ff => self.chip(address).write(address as u8 & 0x0f, value),
            0xd400..=0xd4ff if address & 0x0f == 0x0a => self.waiting = true,
            0xd400..=0xd4ff if address & 0x0f == 0x0f => self.status = 0x1f,
            _ => self.ram[usize::from(address)] = value,
        }
    }
}
