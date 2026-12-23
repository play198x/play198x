//! A tune shared between the interface and the audio thread.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use play198x_core::engine::{Engine, ModulePosition};

/// The transport, crossing threads without a lock: the interface asks, and the
/// audio thread answers once per buffer.
#[derive(Default)]
pub struct Transport {
    playing: AtomicBool,
    position: AtomicU64,
}

impl Transport {
    pub fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::Relaxed);
    }

    /// Order, pattern and row, all from the same moment.
    pub fn position(&self) -> (u32, u32, u32) {
        let packed = self.position.load(Ordering::Relaxed);
        let part = |shift: u32| u32::from((packed >> shift) as u16);
        (part(32), part(16), part(0))
    }

    pub fn render(&self, engine: &mut Engine, out: &mut [f32]) {
        engine.set_playing(self.playing.load(Ordering::Relaxed));
        engine.render(out);
        self.position
            .store(pack(engine.position()), Ordering::Relaxed);
    }
}

/// An order table holds 128 entries and a pattern 64 rows, so 16 bits do.
fn pack(position: ModulePosition) -> u64 {
    let part = |value: usize| u64::from(u16::try_from(value).unwrap_or(u16::MAX));
    part(position.order) << 32 | part(position.pattern) << 16 | part(position.row)
}
