//! Notes and pattern cells, as trackers write them.

use play198x_core::engine::note;

use crate::tune::Transport;

const NAMES: [&str; 12] = [
    "C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-",
];

/// Counts from 1 at C-1. Zero is no note.
#[must_use]
pub fn tracker(note: u8) -> String {
    note.checked_sub(1).map_or_else(
        || "···".to_owned(),
        |note| format!("{}{}", NAMES[usize::from(note % 12)], note / 12 + 1),
    )
}

/// The nearest note to a chip's pitch, with A-4 at 440 Hz.
#[must_use]
pub fn midi(note: u8) -> String {
    (note / 12)
        .checked_sub(1)
        .map_or_else(String::new, |octave| {
            format!("{}{octave}", NAMES[usize::from(note % 12)])
        })
}

/// The text of a module's pattern row, one cell for each channel, and whether
/// each is empty.
#[must_use]
pub fn row(transport: &Transport, pattern: usize, row: usize) -> Vec<(String, bool)> {
    let row = transport
        .seeker()
        .and_then(|it| it.module().patterns.get(pattern)?.get(row));
    row.into_iter()
        .flatten()
        .map(|it| {
            (
                cell(it.period, it.sample, it.effect, it.param),
                (it.period, it.sample, it.effect, it.param) == (0, 0, 0, 0),
            )
        })
        .collect()
}

/// Note, sample and effect, with dots for what is empty.
#[must_use]
pub fn cell(period: u16, sample: u8, effect: u8, param: u8) -> String {
    let note = note(period).map_or(0, |note| u8::try_from(note + 1).unwrap_or(0));
    let sample = if sample == 0 {
        "··".to_owned()
    } else {
        format!("{sample:02}")
    };
    let effect = if (effect, param) == (0, 0) {
        "···".to_owned()
    } else {
        format!("{effect:X}{param:02X}")
    };
    format!("{} {sample} {effect}", tracker(note))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_patterns_as_trackers_do() {
        assert_eq!(cell(428, 1, 0, 0), "C-2 01 ···");
        assert_eq!(cell(0, 0, 0xC, 0x40), "··· ·· C40");
        assert_eq!(cell(0, 0, 0, 0), "··· ·· ···");
        assert_eq!(tracker(1), "C-1");
        assert_eq!(tracker(36), "B-3");
    }

    #[test]
    fn names_a_chips_pitch() {
        assert_eq!(midi(69), "A-4");
        assert_eq!(midi(12), "C-0");
        assert_eq!(midi(0), "", "silence");
    }
}
