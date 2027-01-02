//! Reading a GBS header. How it is played lives one level up.
//!
//! The layout is Scott Worley's *GBS File Specification* 1.02 (2001).

use crate::player::text::text;

const HEADER_LEN: usize = 0x70;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GbsFile {
    pub songs: u8,
    /// Counts from 1, and is always one of `songs`.
    pub start_song: u8,
    pub load_address: u16,
    pub init_address: u16,
    pub play_address: u16,
    pub stack_pointer: u16,
    pub timer_modulo: u8,
    pub timer_control: u8,
    pub title: String,
    pub author: String,
    pub copyright: String,
    pub data: Vec<u8>,
}

impl GbsFile {
    /// Whether the timer calls the play routine, and not the screen.
    #[must_use]
    pub fn uses_timer(&self) -> bool {
        self.timer_control & 0x04 != 0
    }

    /// Whether the tune wants the Game Boy Color's faster processor speed.
    #[must_use]
    pub fn is_double_speed(&self) -> bool {
        asks_for_double_speed(self.timer_control)
    }

    /// Whether the tune has its own handlers for the screen and the timer,
    /// $40 and $48 after its load address. The specification reserves the bit
    /// for this. Players agreed on its meaning later.
    #[must_use]
    pub fn has_handlers(&self) -> bool {
        self.timer_control & 0x78 == 0x40
    }
}

/// Whether a value for the timer control register asks for the faster speed,
/// with its top bit.
///
/// The register's top five bits don't exist, and read as ones. So a file with
/// all of them set holds a value read back from a machine, and asks nothing.
pub(crate) fn asks_for_double_speed(timer_control: u8) -> bool {
    timer_control & 0xb0 == 0x80
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GbsError {
    NotGbs,
    Truncated,
    UnsupportedVersion(u8),
    InvalidHeader(&'static str),
    NoSuchSong,
    /// The tune's code ran an instruction that locks the processor up.
    Stopped,
}

impl std::fmt::Display for GbsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotGbs => f.write_str("not a GBS file"),
            Self::Truncated => f.write_str("the GBS file has no music code after its header"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported GBS version {v}"),
            Self::InvalidHeader(what) => write!(f, "invalid GBS header: {what}"),
            Self::NoSuchSong => f.write_str("the GBS file has no such song"),
            Self::Stopped => f.write_str("the tune's own program stopped the processor"),
        }
    }
}

impl std::error::Error for GbsError {}

pub fn parse(bytes: &[u8]) -> Result<GbsFile, GbsError> {
    if !bytes.starts_with(b"GBS") {
        return Err(GbsError::NotGbs);
    }
    let Some((header, data)) = bytes
        .split_first_chunk::<HEADER_LEN>()
        .filter(|(_, data)| !data.is_empty())
    else {
        return Err(GbsError::Truncated);
    };
    if header[3] != 1 {
        return Err(GbsError::UnsupportedVersion(header[3]));
    }
    let songs = header[4];
    if songs == 0 {
        return Err(GbsError::InvalidHeader("it has no songs"));
    }
    let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let load_address = word(6);
    if load_address >= 0x8000 {
        return Err(GbsError::InvalidHeader(
            "it loads above the cartridge's memory",
        ));
    }
    let field = |at: usize| {
        let text = text(&header[at..at + 32]);
        if matches!(text.as_str(), "?" | "<?>") {
            String::new()
        } else {
            text
        }
    };
    Ok(GbsFile {
        songs,
        start_song: header[5].clamp(1, songs),
        load_address,
        init_address: word(0x08),
        play_address: word(0x0a),
        stack_pointer: word(0x0c),
        timer_modulo: header[0x0e],
        timer_control: header[0x0f],
        title: field(0x10),
        author: field(0x30),
        copyright: field(0x50),
        data: data.to_vec(),
    })
}
