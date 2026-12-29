//! Reading an SPC file: the SNES's sound module as it was at one moment, with
//! a few facts about the tune.
//!
//! The layout is from *SPC and RSN File Format* (SPC File Format v0.31), on the
//! Super Famicom Development Wiki.

use crate::player::text::text;
use std::fmt;
use std::time::Duration;

const REGISTERS: usize = 0x25;
const RAM: usize = 0x100;
const DSP: usize = 0x1_0100;
const UNDER_ROM: usize = 0x1_01c0;
const EXTENDED: usize = 0x1_0200;
/// Everything up to the sound chip's registers. The rest can be missing.
const MIN_LEN: usize = DSP + 0x80;
/// Longer than any tune, and short enough to count in samples.
const LONGEST: Duration = Duration::from_secs(100 * 60 * 60);

/// Why an SPC file could not be read or played.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SpcError {
    /// The file does not start as an SPC file does.
    NotSpc,
    /// The file ends before the sound chip's registers do.
    Truncated,
    /// The tune's program stopped the processor.
    Stopped,
}

impl fmt::Display for SpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotSpc => "not an SPC file",
            Self::Truncated => "SPC file is cut short",
            Self::Stopped => "the tune's program stopped the processor",
        })
    }
}

impl std::error::Error for SpcError {}

/// A parsed SPC file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SpcFile {
    pub title: String,
    pub game: String,
    pub artist: String,
    pub comment: String,
    /// The game's publisher and year, which few files give.
    pub publisher: String,
    pub year: Option<u16>,
    /// How long to play before fading out.
    pub length: Option<Duration>,
    pub fade: Duration,
    /// PC, A, X, Y, PSW and SP, in the file's order.
    pub(crate) registers: [u8; 7],
    pub(crate) ram: Vec<u8>,
    pub(crate) dsp: Vec<u8>,
    pub(crate) under_rom: Option<Vec<u8>>,
}

pub fn parse(bytes: &[u8]) -> Result<SpcFile, SpcError> {
    if !bytes.starts_with(crate::probe::SPC_MAGIC) {
        return Err(SpcError::NotSpc);
    }
    if bytes.len() < MIN_LEN {
        return Err(SpcError::Truncated);
    }
    let mut file = SpcFile {
        title: String::new(),
        game: String::new(),
        artist: String::new(),
        comment: String::new(),
        publisher: String::new(),
        year: None,
        length: None,
        fade: Duration::ZERO,
        registers: std::array::from_fn(|n| bytes[REGISTERS + n]),
        ram: bytes[RAM..DSP].to_vec(),
        dsp: bytes[DSP..MIN_LEN].to_vec(),
        under_rom: bytes.get(UNDER_ROM..EXTENDED).map(<[u8]>::to_vec),
    };
    // 27 says that there is no tag. Anything else is worth a look.
    if bytes[0x23] != 27 {
        read_tag(&mut file, bytes);
    }
    if let Some(chunk) = bytes.get(EXTENDED..) {
        read_extended(&mut file, chunk);
    }
    file.length = file.length.map(|it| it.min(LONGEST));
    file.fade = file.fade.min(LONGEST);
    Ok(file)
}

/// The tag in the header, which comes in two layouts with nothing to say which.
/// One writes its numbers out as text, and has the artist a byte later.
fn read_tag(file: &mut SpcFile, bytes: &[u8]) {
    file.title = text(&bytes[0x2e..0x4e]);
    file.game = text(&bytes[0x4e..0x6e]);
    file.comment = text(&bytes[0x7e..0x9e]);
    let written = (written(&bytes[0xa9..0xac]), written(&bytes[0xac..0xb1]));
    let (seconds, fade, artist) = if let (Some(seconds), Some(fade)) = written {
        (seconds, fade, &bytes[0xb1..0xd1])
    } else {
        (
            binary(&bytes[0xa9..0xac]),
            binary(&bytes[0xac..0xb0]),
            &bytes[0xb0..0xd0],
        )
    };
    file.artist = text(artist);
    // Some headers hold odd bytes here. No tune is written to last hours.
    if (1..3600).contains(&seconds) {
        file.length = Some(Duration::from_secs(seconds.into()));
        file.fade = Duration::from_millis(fade.into());
    }
}

/// A number written out in digits, or nothing at all, which is zero.
fn written(field: &[u8]) -> Option<u32> {
    let digits = field.iter().take_while(|it| it.is_ascii_digit()).count();
    let (digits, rest) = field.split_at(digits);
    let number = digits
        .iter()
        .fold(0, |sum, digit| sum * 10 + u32::from(digit - b'0'));
    rest.iter()
        .all(|it| matches!(it, 0 | b' '))
        .then_some(number)
}

fn binary(field: &[u8]) -> u32 {
    let bytes = field.iter().rev();
    bytes.fold(0, |sum, &byte| sum << 8 | u32::from(byte))
}

/// The longer tag some files have at the end, whose names are not cut short.
fn read_extended(file: &mut SpcFile, chunk: &[u8]) {
    if !chunk.starts_with(b"xid6") || chunk.len() < 8 {
        return;
    }
    let size = binary(&chunk[4..8]) as usize;
    let mut rest = &chunk[8..];
    rest = &rest[..size.min(rest.len())];
    let (mut intro, mut around, mut end, mut fade) = (None, None, 0_i64, None);
    let mut times = 1;
    while let Some((&[id, kind, low, high], after)) = rest.split_first_chunk() {
        let value = u16::from_le_bytes([low, high]);
        let data = if kind == 0 {
            rest = after;
            &[][..]
        } else {
            let length = usize::from(value);
            let Some(data) = after.get(..length) else {
                return;
            };
            rest = after.get(length.next_multiple_of(4)..).unwrap_or(&[]);
            data
        };
        let ticks = (data.len() == 4).then(|| binary(data));
        let name = match id {
            0x01 => Some(&mut file.title),
            0x02 => Some(&mut file.game),
            0x03 => Some(&mut file.artist),
            0x07 => Some(&mut file.comment),
            0x13 => Some(&mut file.publisher),
            _ => None,
        };
        if let Some(name) = name {
            let longer = text(data);
            if !longer.is_empty() {
                *name = longer;
            }
        }
        match id {
            0x14 if kind == 0 && value != 0 => file.year = Some(value),
            0x30 => intro = ticks,
            0x31 => around = ticks,
            // This one can be negative.
            0x32 => end = ticks.map_or(0, |it| i64::from(it as i32)),
            0x33 => fade = ticks,
            0x35 if kind == 0 => times = i64::from(low.max(1)),
            _ => {}
        }
    }
    if intro.is_some() || around.is_some() {
        let ticks = i64::from(intro.unwrap_or(0)) + i64::from(around.unwrap_or(0)) * times + end;
        if ticks > 0 {
            file.length = Some(ticks_long(ticks as u64));
        }
    }
    if let Some(fade) = fade {
        file.fade = ticks_long(fade.into());
    }
}

/// A tick is a 64,000th of a second.
fn ticks_long(ticks: u64) -> Duration {
    Duration::from_micros(ticks * 125 / 8)
}
