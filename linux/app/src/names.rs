//! What each machine's channels are called.

use std::time::Duration;

use play198x_core::probe::Format;

/// Short enough to head a strip. `channel` counts from zero.
#[must_use]
pub fn channel(format: Format, channels: u8, channel: usize) -> String {
    let names: &[&str] = match (format, channels) {
        (Format::Ay, _) => &["A", "B", "C", "Speaker"],
        (Format::Ym, _) => &["A", "B", "C"],
        (Format::Nsf, _) => &["Pulse 1", "Pulse 2", "Triangle", "Noise", "Samples"],
        (Format::Gbs, _) => &["Pulse 1", "Pulse 2", "Wave", "Noise"],
        (Format::Sap, 5) => &["1", "2", "3", "4", "Speaker"],
        (Format::Sap, 8) => &["L1", "L2", "L3", "L4", "R1", "R2", "R3", "R4"],
        _ => &[],
    };
    names
        .get(channel)
        .map_or_else(|| (channel + 1).to_string(), |it| (*it).to_owned())
}

/// The same name, in the middle of a sentence.
#[must_use]
pub fn spoken(name: &str) -> String {
    match name.as_bytes() {
        [_] => format!("channel {name}"),
        // One of two sound chips, each playing to a speaker.
        [b'L', number] => format!("left channel {}", char::from(*number)),
        [b'R', number] => format!("right channel {}", char::from(*number)),
        _ if name.starts_with("Pulse") => name.to_lowercase(),
        _ => format!("the {}", name.to_lowercase()),
    }
}

/// What a format's `comment` holds.
#[must_use]
pub fn comment(format: Format) -> &'static str {
    match format {
        Format::Sid => "Released",
        Format::Nsf | Format::Gbs => "Copyright",
        Format::Sap => "Date",
        Format::Spc => "Game",
        _ => "Notes",
    }
}

/// Minutes and seconds.
#[must_use]
pub fn clock(time: Duration) -> String {
    format!("{}:{:02}", time.as_secs() / 60, time.as_secs() % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_have_their_machines_names() {
        assert_eq!(channel(Format::ProTracker, 4, 3), "4");
        assert_eq!(channel(Format::Sap, 8, 4), "R1");
        assert_eq!(channel(Format::Sap, 4, 3), "4");
        assert_eq!(spoken("R1"), "right channel 1");
        assert_eq!(spoken("A"), "channel A");
        assert_eq!(spoken("Pulse 1"), "pulse 1");
        assert_eq!(spoken("Noise"), "the noise");
    }

    #[test]
    fn times_are_minutes_and_seconds() {
        assert_eq!(clock(Duration::from_millis(61_900)), "1:01");
    }
}
