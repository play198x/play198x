//! A tune of any format, opened at one of its songs.

use std::sync::Arc;
use std::time::Duration;

use play198x_core::decode;
use play198x_core::engine::{Engine, Timing};
use play198x_core::metadata::{
    ay_meta, gbs_meta, module_meta, nsf_meta, sap_meta, sid_meta, spc_meta, ym_meta,
};
use play198x_core::player::ay::{AyPlayer, format as ay};
use play198x_core::player::gbs::GbsPlayer;
use play198x_core::player::gbs::format::{self as gbs, GbsError};
use play198x_core::player::nsf::NsfPlayer;
use play198x_core::player::nsf::format::{self as nsf, NsfError};
use play198x_core::player::pump::FramePump;
use play198x_core::player::sap::SapPlayer;
use play198x_core::player::sap::format::{self as sap, SapError};
use play198x_core::player::sid::SidPlayer;
use play198x_core::player::sid::format::{self as sid, Kind, SidError, SidFile};
use play198x_core::player::spc::SpcPlayer;
use play198x_core::player::spc::format::{self as spc, SpcError};
use play198x_core::player::ym::{self, YmError, YmPlayer};
use play198x_core::probe::Format;

/// `.ay` files count time in fiftieths of a second.
const AY_FRAME: Duration = Duration::from_millis(20);

pub enum Source {
    Module(Box<Engine>),
    Ay(Box<FramePump<AyPlayer>>),
    Gbs(Box<FramePump<GbsPlayer>>),
    Nsf(Box<FramePump<NsfPlayer>>),
    Sap(Box<FramePump<SapPlayer>>),
    Sid(Box<FramePump<SidPlayer>>),
    Spc(Box<FramePump<SpcPlayer>>),
    Ym(Box<FramePump<YmPlayer>>),
}

/// What the tune says about itself. Fields a format lacks are empty or zero.
#[derive(Default)]
pub struct About {
    pub format: String,
    pub title: String,
    pub author: String,
    pub comment: String,
    /// One name for each song, which may be empty.
    pub songs: Vec<String>,
    pub channels: u8,
    pub patterns: usize,
    pub orders: usize,
    pub samples: Vec<String>,
    /// `None` when the file does not say.
    pub duration: Option<Duration>,
    pub loops: bool,
}

pub struct Song {
    pub source: Source,
    pub about: About,
    /// Which of `about.songs` this is.
    pub index: usize,
    /// How the clock of a module or YM tune maps to its song.
    pub timing: Option<Timing>,
    /// The whole file, to open its other songs from.
    pub bytes: Arc<[u8]>,
    pub format: Format,
}

/// Open one song, or the one the file starts with. Errors are messages for
/// the reader.
pub fn open(
    bytes: Arc<[u8]>,
    format: Format,
    index: Option<usize>,
    sample_rate: u32,
) -> Result<Song, String> {
    let (source, about, index, timing) = match format {
        Format::ProTracker => {
            let module = decode::module(&bytes).map_err(crate::open::message)?;
            let meta = module_meta(&module, sample_rate);
            let about = About {
                format: format!("ProTracker ({})", meta.format_tag),
                title: meta.title,
                songs: vec![String::new()],
                channels: meta.channels,
                patterns: meta.patterns,
                orders: meta.orders,
                samples: meta.sample_names,
                duration: Some(meta.timing.duration),
                loops: meta.timing.loops,
                ..About::default()
            };
            let engine = Box::new(Engine::new(module, sample_rate));
            (Source::Module(engine), about, 0, Some(meta.timing))
        }
        Format::Ay => {
            let index = index.unwrap_or(0);
            let file = ay::parse(&bytes).map_err(ay_message)?;
            let player = AyPlayer::new(&bytes, index, sample_rate).map_err(ay_message)?;
            let mut pump = FramePump::new(player);
            let meta = ay_meta(&file);
            let song = &meta.songs[index];
            // Zero means the file does not say.
            let duration = (song.length_frames > 0).then(|| {
                let frames = u64::from(sample_rate / 50);
                let (length, fade) = (song.length_frames, song.fade_frames);
                pump.end_after(u64::from(length) * frames, u64::from(fade) * frames);
                AY_FRAME * (u32::from(length) + u32::from(fade))
            });
            let about = About {
                format: "ZX Spectrum .ay tune".to_owned(),
                title: song.name.clone(),
                author: meta.author,
                comment: meta.misc,
                songs: meta.songs.into_iter().map(|song| song.name).collect(),
                channels: 4,
                duration,
                ..About::default()
            };
            (Source::Ay(Box::new(pump)), about, index, None)
        }
        Format::Sid => {
            let file = sid::parse(&bytes).map_err(sid_message)?;
            let meta = sid_meta(&file);
            let index = index.unwrap_or(meta.start_song);
            let player = SidPlayer::new(&bytes, index, sample_rate).map_err(sid_message)?;
            let about = About {
                format: "C64 SID tune".to_owned(),
                title: meta.title,
                author: meta.author,
                comment: meta.released,
                songs: vec![String::new(); usize::from(meta.songs)],
                channels: 3,
                ..About::default()
            };
            let pump = Box::new(FramePump::new(player));
            (Source::Sid(pump), about, index, None)
        }
        Format::Nsf => {
            let file = nsf::parse(&bytes).map_err(nsf_message)?;
            let meta = nsf_meta(&file);
            let index = index.unwrap_or(meta.start_song);
            let player = NsfPlayer::new(&bytes, index, sample_rate).map_err(nsf_message)?;
            let about = About {
                format: "NES tune".to_owned(),
                title: meta.title,
                author: meta.author,
                comment: meta.copyright,
                songs: vec![String::new(); usize::from(meta.songs)],
                channels: 5,
                ..About::default()
            };
            let pump = Box::new(FramePump::new(player));
            (Source::Nsf(pump), about, index, None)
        }
        Format::Gbs => {
            let file = gbs::parse(&bytes).map_err(gbs_message)?;
            let meta = gbs_meta(&file);
            let index = index.unwrap_or(meta.start_song);
            let player = GbsPlayer::new(&bytes, index, sample_rate).map_err(gbs_message)?;
            let about = About {
                format: "Game Boy tune".to_owned(),
                title: meta.title,
                author: meta.author,
                comment: meta.copyright,
                songs: vec![String::new(); usize::from(meta.songs)],
                channels: 4,
                ..About::default()
            };
            let pump = Box::new(FramePump::new(player));
            (Source::Gbs(pump), about, index, None)
        }
        Format::Sap => {
            let file = sap::parse(&bytes).map_err(sap_message)?;
            let meta = sap_meta(&file);
            let index = index.unwrap_or(meta.start_song);
            let player = SapPlayer::new(&bytes, index, sample_rate).map_err(sap_message)?;
            let format = if meta.stereo {
                "Atari 8-bit tune, for two sound chips"
            } else {
                "Atari 8-bit tune"
            };
            let about = About {
                format: format.to_owned(),
                title: meta.title,
                author: meta.author,
                comment: meta.date,
                songs: vec![String::new(); meta.songs.len()],
                channels: player.voice_count() as u8,
                duration: meta.songs[index].duration,
                loops: meta.songs[index].loops,
                ..About::default()
            };
            let length = player.ends_after();
            let mut pump = Box::new(FramePump::new(player));
            if let Some(length) = length {
                pump.end_after(length, 0);
            }
            (Source::Sap(pump), about, index, None)
        }
        Format::Spc => {
            let player = SpcPlayer::new(&bytes, sample_rate).map_err(spc_message)?;
            let meta = spc_meta(&player.file);
            let about = About {
                format: "SNES tune".to_owned(),
                title: meta.title,
                author: meta.artist,
                comment: match (meta.game, meta.copyright) {
                    (game, copyright) if copyright.is_empty() => game,
                    (game, copyright) => format!("{game} ({copyright})").trim().to_owned(),
                },
                songs: vec![String::new()],
                channels: 8,
                duration: meta.length.map(|length| length + meta.fade),
                ..About::default()
            };
            let end = player.ends_after();
            let mut pump = Box::new(FramePump::new(player));
            if let Some((length, fade)) = end {
                pump.end_after(length, fade);
            }
            (Source::Spc(pump), about, 0, None)
        }
        Format::Ym => {
            let player = YmPlayer::new(&bytes, sample_rate).map_err(ym_message)?;
            let meta = ym_meta(player.ym());
            let about = About {
                format: format!("YM tune ({})", meta.version),
                title: meta.title,
                author: meta.author,
                comment: if meta.lacks_drums {
                    "This tune's drums aren't in its file, so it plays without them.".to_owned()
                } else {
                    meta.comment
                },
                songs: vec![String::new()],
                channels: 3,
                duration: Some(meta.timing.duration),
                loops: meta.timing.loops,
                ..About::default()
            };
            let pump = Box::new(FramePump::new(player));
            (Source::Ym(pump), about, 0, Some(meta.timing))
        }
        _ => return Err("Play198x can't play this file.".to_owned()),
    };
    Ok(Song {
        source,
        about,
        index,
        timing,
        bytes,
        format,
    })
}

/// Whether a SID file is the kind Play198x can call, from its header alone.
pub fn sid_opens(bytes: &[u8]) -> bool {
    sid::parse(bytes).is_ok_and(|file: SidFile| {
        file.kind == Kind::Psid
            && file.play_address != 0
            && !file.mus_player
            && file.second_sid_address == 0
            && file.third_sid_address == 0
    })
}

/// Whether an NES tune needs only the chip inside the console.
pub fn nsf_opens(bytes: &[u8]) -> bool {
    nsf::parse(bytes).is_ok_and(|file| file.chip_bits == 0)
}

/// Whether this is a kind of SAP tune Play198x can play.
pub fn sap_opens(bytes: &[u8]) -> bool {
    sap::parse(bytes).is_ok()
}

/// Whether this is a whole SPC tune.
pub fn spc_opens(bytes: &[u8]) -> bool {
    spc::parse(bytes).is_ok()
}

/// Whether this is a kind of YM tune Play198x can play.
pub fn ym_opens(bytes: &[u8]) -> bool {
    ym::parse(bytes).is_ok()
}

fn ym_message(error: YmError) -> String {
    match error {
        YmError::Unsupported("YM4") => {
            "This is a YM4 tune, a version Play198x can't play.".to_owned()
        }
        YmError::Unsupported(kind) => format!(
            "This is a {kind} file, which holds recorded samples instead of sound chip music. \
             Play198x can't play this kind."
        ),
        _ => "This YM file is damaged.".to_owned(),
    }
}

fn spc_message(error: SpcError) -> String {
    match error {
        SpcError::Truncated => "This SPC file is cut short.",
        _ => "This SPC file is damaged, or newer than Play198x knows.",
    }
    .to_owned()
}

fn sap_message(error: SapError) -> String {
    match error {
        SapError::UnsupportedFeature(what) => {
            format!("This tune needs {what}, which Play198x can't play yet.")
        }
        SapError::Recording => {
            "This is a recording of what a program sent to the sound chip, a kind of SAP \
                                file Play198x can't play."
                .to_owned()
        }
        SapError::NoSuchSong => "There is no such song in this file.".to_owned(),
        SapError::Stopped => "This tune's own program stops before it plays.".to_owned(),
        _ => "This SAP file is damaged, or newer than Play198x knows.".to_owned(),
    }
}

fn gbs_message(error: GbsError) -> String {
    match error {
        GbsError::NoSuchSong => "There is no such song in this file.",
        GbsError::Stopped => "This tune's own program stops before it plays.",
        _ => "This GBS file is damaged, or newer than Play198x knows.",
    }
    .to_owned()
}

fn nsf_message(error: NsfError) -> String {
    match error {
        NsfError::NeedsChips(chips) => format!(
            "This tune needs the extra {} sound chip from its game's cartridge, \
             which Play198x can't play yet.",
            chips.join(" and ")
        ),
        NsfError::UnsupportedFeature(what) => {
            format!("This tune needs {what}, which Play198x can't play yet.")
        }
        NsfError::NoSuchSong => "There is no such song in this file.".to_owned(),
        NsfError::Stopped => "This tune's own program stops before it plays.".to_owned(),
        _ => "This NSF file is damaged, or newer than Play198x knows.".to_owned(),
    }
}

fn ay_message(error: ay::AyError) -> String {
    use ay::AyError::{InitDidNotReturn, NoSuchSong};
    match error {
        NoSuchSong => "There is no such song in this file.",
        InitDidNotReturn => "This tune never finishes getting ready to play.",
        _ => "This .ay file is damaged.",
    }
    .to_owned()
}

fn sid_message(error: SidError) -> String {
    match error {
        SidError::RsidNotSupported | SidError::SelfDrivenNotSupported => {
            "This tune drives the C64 directly, so it needs a whole C64 to play. \
             Play198x can't play this kind."
                .to_owned()
        }
        SidError::NeedsRom(kind) => format!(
            "This tune uses the C64's own {} ROM, which Play198x doesn't include.",
            kind.label()
        ),
        SidError::UnsupportedFeature(what) => {
            format!("This tune needs {what}, which Play198x can't play yet.")
        }
        SidError::NoSuchSong => "There is no such song in this file.".to_owned(),
        SidError::InitDidNotReturn | SidError::PlayDidNotReturn => {
            "This tune's own program never finishes, so it can't be played.".to_owned()
        }
        _ => "This SID file is damaged, or newer than Play198x knows.".to_owned(),
    }
}
