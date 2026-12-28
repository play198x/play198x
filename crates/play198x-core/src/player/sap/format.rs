//! Reading a SAP file. How it is played lives one level up.
//!
//! The layout is Piotr Fusik's *SAP (Slight Atari Player) file format
//! specification* (ASAP project).

use std::time::Duration;

use crate::player::text::text;
use crate::probe::SAP_MAGIC;

/// How the player's routines are called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Type B: an init routine that returns, and a play routine.
    Called { init: u16, play: u16 },
    /// Type C: the Chaos Music Composer's player, and its music's address.
    Cmc { player: u16, music: u16 },
    /// Type D: an init routine that never returns, since it plays samples,
    /// and perhaps a play routine that breaks in on it.
    Digital { init: u16, play: Option<u16> },
    /// Type S: SoftSynth's, which counts time in memory instead.
    SoftSynth { init: u16 },
}

/// How long one song lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Length {
    pub duration: Duration,
    /// It goes round again rather than ending.
    pub loops: bool,
}

/// Bytes to load, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub address: u16,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SapFile {
    pub kind: Kind,
    pub title: String,
    pub author: String,
    pub date: String,
    pub songs: u8,
    /// Counts from 0, and is always one of `songs`.
    pub start_song: u8,
    /// Whether it was written for two sound chips, one for each speaker.
    pub stereo: bool,
    pub ntsc: bool,
    /// Scanlines from one call of the play routine to the next.
    pub lines_per_call: u16,
    /// One for each song that has one.
    pub lengths: Vec<Option<Length>>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SapError {
    NotSap,
    Truncated,
    InvalidHeader(&'static str),
    UnsupportedFeature(&'static str),
    /// Type R: what was sent to the sound chip, rather than a program.
    Recording,
    NoSuchSong,
    /// The tune's code ran an instruction that stops the processor.
    Stopped,
}

impl std::fmt::Display for SapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotSap => f.write_str("not a SAP file"),
            Self::Truncated => f.write_str("the SAP file has no music code after its header"),
            Self::InvalidHeader(what) => write!(f, "invalid SAP header: {what}"),
            Self::UnsupportedFeature(what) => write!(f, "this SAP file needs unsupported {what}"),
            Self::Recording => f.write_str("recorded (type R) SAP files are not supported"),
            Self::NoSuchSong => f.write_str("the SAP file has no such song"),
            Self::Stopped => f.write_str("the tune's own program stopped the processor"),
        }
    }
}

impl std::error::Error for SapError {}

impl SapFile {
    /// Whether the tune's code has an instruction that writes to the
    /// computer's own speaker.
    #[must_use]
    pub fn uses_speaker(&self) -> bool {
        // STY, STA, STX, STA indexed, DEC and INC.
        const WRITES: [u8; 7] = [0x8c, 0x8d, 0x8e, 0x99, 0x9d, 0xce, 0xee];
        let mut triples = self.blocks.iter().flat_map(|block| block.data.windows(3));
        triples.any(|it| WRITES.contains(&it[0]) && it[1..] == [0x1f, 0xd0])
    }
}

/// `minutes:seconds`, perhaps with a decimal fraction, then perhaps `LOOP`.
fn length(value: &str) -> Option<Length> {
    let mut words = value.split_whitespace();
    let (minutes, rest) = words.next()?.split_once(':')?;
    let (seconds, fraction) = rest.split_once('.').unwrap_or((rest, ""));
    let digits = |it: &str| it.bytes().all(|byte| byte.is_ascii_digit());
    if minutes.len() > 2 || seconds.len() > 2 || fraction.len() > 3 || !digits(fraction) {
        return None;
    }
    let whole = minutes.parse::<u64>().ok()? * 60 + seconds.parse::<u64>().ok()?;
    let thousandths = format!("{fraction:0<3}").parse::<u64>().ok()?;
    Some(Length {
        duration: Duration::from_millis(whole * 1000 + thousandths),
        loops: words.next() == Some("LOOP"),
    })
}

/// Text in quotes, which is `<?>` when nobody knows.
fn quoted(value: &[u8]) -> String {
    let value = value.strip_prefix(b"\"").unwrap_or(value);
    let text = text(value.strip_suffix(b"\"").unwrap_or(value));
    if text == "<?>" { String::new() } else { text }
}

fn blocks(mut data: &[u8]) -> Result<Vec<Block>, SapError> {
    let mut blocks = Vec::new();
    while !data.is_empty() {
        // Every block may begin with this. The first one has to.
        data = data.strip_prefix(&[0xff, 0xff]).unwrap_or(data);
        let Some((&[a, b, c, d], rest)) = data.split_first_chunk() else {
            break;
        };
        let (first, last) = (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]));
        let Some(len) = last.checked_sub(first) else {
            return Err(SapError::InvalidHeader("a block ends before it starts"));
        };
        // Players accept a last block that was cut short.
        let (block, rest) = rest.split_at((usize::from(len) + 1).min(rest.len()));
        if !block.is_empty() {
            blocks.push(Block {
                address: first,
                data: block.to_vec(),
            });
        }
        data = rest;
    }
    if blocks.is_empty() {
        return Err(SapError::Truncated);
    }
    Ok(blocks)
}

pub fn parse(bytes: &[u8]) -> Result<SapFile, SapError> {
    let Some(mut rest) = bytes.strip_prefix(SAP_MAGIC) else {
        return Err(SapError::NotSap);
    };
    let [mut title, mut author, mut date] = [const { String::new() }; 3];
    let (mut kind, mut init, mut play, mut music) = (None, None, None, None);
    let (mut songs, mut start_song, mut lines) = (1, 0, None);
    let (mut stereo, mut ntsc) = (false, false);
    let mut lengths = Vec::new();
    while !rest.starts_with(&[0xff, 0xff]) {
        let Some(end) = rest.iter().position(|&byte| byte == b'\n') else {
            return Err(SapError::Truncated);
        };
        let line = rest[..end].trim_ascii_end();
        rest = &rest[end + 1..];
        let split = line.iter().position(|&byte| byte == b' ');
        let (tag, value) = line.split_at(split.unwrap_or(line.len()));
        let value = value.trim_ascii();
        let word = std::str::from_utf8(value).unwrap_or_default();
        let number = |what| {
            word.parse::<u16>()
                .map_err(|_| SapError::InvalidHeader(what))
        };
        let address = |what| {
            u16::from_str_radix(word, 16)
                .map(Some)
                .map_err(|_| SapError::InvalidHeader(what))
        };
        match tag {
            b"AUTHOR" => author = quoted(value),
            b"NAME" => title = quoted(value),
            b"DATE" => date = quoted(value),
            b"SONGS" => songs = number("its number of songs")?,
            b"DEFSONG" => start_song = number("its first song")?,
            b"STEREO" => stereo = true,
            b"NTSC" => ntsc = true,
            b"TYPE" => kind = value.first().copied(),
            b"FASTPLAY" => lines = Some(number("its speed")?),
            b"INIT" => init = address("its init address")?,
            b"MUSIC" => music = address("its music address")?,
            b"PLAYER" => play = address("its player address")?,
            b"COVOX" => return Err(SapError::UnsupportedFeature("COVOX sound hardware")),
            b"TIME" => lengths.push(length(word)),
            // A tag from a later version says nothing about these.
            _ => {}
        }
    }
    let need = |address: Option<u16>, what| address.ok_or(SapError::InvalidHeader(what));
    let kind = match kind {
        Some(b'B') => Kind::Called {
            init: need(init, "it has no init address")?,
            play: need(play, "it has no player address")?,
        },
        Some(b'C') => Kind::Cmc {
            player: need(play, "it has no player address")?,
            music: need(music, "it has no music address")?,
        },
        Some(b'D') => Kind::Digital {
            init: need(init, "it has no init address")?,
            play,
        },
        Some(b'S') => Kind::SoftSynth {
            init: need(init, "it has no init address")?,
        },
        Some(b'R') => return Err(SapError::Recording),
        _ => return Err(SapError::InvalidHeader("it has no known type")),
    };
    let songs = u8::try_from(songs)
        .ok()
        .filter(|&songs| songs > 0)
        .ok_or(SapError::InvalidHeader("its number of songs"))?;
    let usual = match kind {
        Kind::SoftSynth { .. } => 78,
        _ if ntsc => 262,
        _ => 312,
    };
    let lines_per_call = lines.unwrap_or(usual);
    if lines_per_call == 0 {
        return Err(SapError::InvalidHeader("its speed"));
    }
    lengths.resize(usize::from(songs), None);
    Ok(SapFile {
        kind,
        title,
        author,
        date,
        songs,
        start_song: start_song.min(u16::from(songs) - 1) as u8,
        stereo,
        ntsc,
        lines_per_call,
        lengths,
        blocks: blocks(rest)?,
    })
}
