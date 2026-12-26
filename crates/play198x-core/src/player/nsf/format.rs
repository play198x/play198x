//! Reading an NSF header. How it is played lives one level up.
//!
//! The layout is Kevin Horton's *NES Music Format Spec* 1.61 (2000), with the
//! length and flag bytes that NSF2 later took from the reserved ones, as the
//! NESdev Wiki describes them ("NSF", "NSF2").

use crate::player::text::text;

const HEADER_LEN: usize = 0x80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Ntsc,
    Pal,
    /// Made for both.
    Either,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NsfFile {
    pub version: u8,
    pub songs: u8,
    /// Counts from 1, and is always one of `songs`.
    pub start_song: u8,
    pub load_address: u16,
    pub init_address: u16,
    pub play_address: u16,
    pub title: String,
    pub author: String,
    pub copyright: String,
    /// Microseconds between calls of the play routine on an NTSC machine.
    pub ntsc_period: u16,
    /// The same on a PAL one.
    pub pal_period: u16,
    /// The 4 KB bank each eighth of $8000-$FFFF starts with. All zero when
    /// the tune doesn't switch banks.
    pub banks: [u8; 8],
    pub region: Region,
    /// One bit for each extra sound chip. See [`Self::chips`].
    pub chip_bits: u8,
    pub data: Vec<u8>,
}

impl NsfFile {
    #[must_use]
    pub fn is_banked(&self) -> bool {
        self.banks.iter().any(|&bank| bank != 0)
    }

    /// The extra sound chips, inside the game's cartridge or disk drive, that
    /// the tune was written for.
    #[must_use]
    pub fn chips(&self) -> Vec<&'static str> {
        [
            "Konami VRC6",
            "Konami VRC7",
            "Famicom Disk System",
            "Nintendo MMC5",
            "Namco 163",
            "Sunsoft 5B",
            "VT02+",
            "unknown",
        ]
        .into_iter()
        .enumerate()
        .filter(|(bit, _)| self.chip_bits & 1 << bit != 0)
        .map(|(_, name)| name)
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NsfError {
    NotNsf,
    Truncated,
    UnsupportedVersion(u8),
    InvalidHeader(&'static str),
    /// The tune uses these extra sound chips.
    NeedsChips(Vec<&'static str>),
    UnsupportedFeature(&'static str),
    NoSuchSong,
    /// The tune's code ran an instruction that stops the processor.
    Stopped,
}

impl std::fmt::Display for NsfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotNsf => f.write_str("not an NSF file"),
            Self::Truncated => f.write_str("the NSF file has no music code after its header"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported NSF version {v}"),
            Self::InvalidHeader(what) => write!(f, "invalid NSF header: {what}"),
            Self::NeedsChips(chips) => write!(
                f,
                "this tune needs the cartridge's extra {} sound chip, which Play198x can't play yet",
                chips.join(" and ")
            ),
            Self::UnsupportedFeature(what) => write!(f, "this NSF file needs unsupported {what}"),
            Self::NoSuchSong => f.write_str("the NSF file has no such song"),
            Self::Stopped => f.write_str("the tune's own program stopped the processor"),
        }
    }
}

impl std::error::Error for NsfError {}

pub fn parse(bytes: &[u8]) -> Result<NsfFile, NsfError> {
    if !bytes.starts_with(b"NESM\x1a") {
        return Err(NsfError::NotNsf);
    }
    let Some((header, mut data)) = bytes
        .split_first_chunk::<HEADER_LEN>()
        .filter(|(_, data)| !data.is_empty())
    else {
        return Err(NsfError::Truncated);
    };
    let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    let version = header[5];
    // A few files say 0, and are otherwise version 1.
    if version > 2 {
        return Err(NsfError::UnsupportedVersion(version));
    }
    if version == 2 {
        for (bit, what) in [
            (0x10, "interrupts"),
            (0x20, "init routine that never returns"),
            (0x40, "playback without a play routine"),
        ] {
            if header[0x7c] & bit != 0 {
                return Err(NsfError::UnsupportedFeature(what));
            }
        }
        // Anything past this is NSF2's own metadata.
        let [low, mid, high] = [header[0x7d], header[0x7e], header[0x7f]].map(usize::from);
        let len = low | mid << 8 | high << 16;
        if len != 0 {
            data = data.get(..len).unwrap_or(data);
        }
    }
    let songs = header[6];
    if songs == 0 {
        return Err(NsfError::InvalidHeader("it has no songs"));
    }
    let load_address = word(8);
    let mut banks = [0; 8];
    banks.copy_from_slice(&header[0x70..0x78]);
    if load_address < 0x8000 && banks == [0; 8] && header[0x7b] & 0x04 == 0 {
        return Err(NsfError::InvalidHeader(
            "it loads below the cartridge's memory",
        ));
    }
    let field = |at: usize| {
        let text = text(&header[at..at + 32]);
        if text == "<?>" { String::new() } else { text }
    };
    let period = |at: usize, usual: u16| match word(at) {
        0 => usual,
        period => period,
    };
    Ok(NsfFile {
        version,
        songs,
        start_song: header[7].clamp(1, songs),
        load_address,
        init_address: word(0x0a),
        play_address: word(0x0c),
        title: field(0x0e),
        author: field(0x2e),
        copyright: field(0x4e),
        ntsc_period: period(0x6e, 16_639),
        pal_period: period(0x78, 19_997),
        banks,
        region: match header[0x7a] & 3 {
            0 => Region::Ntsc,
            1 => Region::Pal,
            _ => Region::Either,
        },
        chip_bits: header[0x7b],
        data: data.to_vec(),
    })
}
