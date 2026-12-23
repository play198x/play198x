//! A tune shared between the interface and the audio thread.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use play198x_core::container::Container;
use play198x_core::engine::{Engine, ModulePosition};
use play198x_core::metadata::{ModuleMeta, module_meta};
use play198x_core::probe::{Format, identify};
use play198x_core::{Error, decode};

/// Everything read once when the file opens, plus the player.
pub struct Opened {
    pub meta: ModuleMeta,
    pub engine: Engine,
}

/// Open the one tune in `bytes`. Errors are messages for the listener.
pub fn open(bytes: Vec<u8>, name: &str, sample_rate: u32) -> Result<Opened, String> {
    let container = Container::from_bytes(bytes, name).map_err(message)?;
    let entries = container.entries().map_err(message)?;
    let [entry] = entries.as_slice() else {
        return Err(format!(
            "This holds {} files. Play198x can't list them yet.",
            entries.len()
        ));
    };
    let bytes = container.read(&entry.path).map_err(message)?;
    match identify(&bytes) {
        Some((Format::ProTracker, _)) => {}
        Some((format, _)) => {
            return Err(format!(
                "This is a {format:?} file. Play198x plays only MODs so far."
            ));
        }
        None => return Err("Play198x doesn't recognise this file.".to_owned()),
    }
    let module = decode::module(&bytes).map_err(message)?;
    Ok(Opened {
        meta: module_meta(&module, sample_rate),
        engine: Engine::new(module, sample_rate),
    })
}

/// The core's own message, as a sentence.
fn message(error: Error) -> String {
    let text = error.to_string();
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), chars.as_str())
    })
}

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
