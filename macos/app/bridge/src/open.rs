//! Open a file and find out whether it is something to hear, to look at, or to
//! look inside.

use std::ffi::CStr;

use play198x_core::anim::Animation;
use play198x_core::container::{Container, Entry};
use play198x_core::decode::Image;
use play198x_core::motion::Motion;
use play198x_core::probe::{Confidence, Format, identify};
use play198x_core::{Error, decode};

use crate::song::{self, Song};

pub enum Opened {
    Tune(Box<Song>),
    Picture {
        image: Image,
        motion: Option<Motion>,
        format: &'static CStr,
        /// The file has no signature, so this is a guess from its size.
        probable: bool,
    },
    Animation(Box<Animation>),
    Archive(Archive),
}

/// Containers inside containers, past which this stops looking.
const MAX_DEPTH: usize = 4;

/// Open `bytes`. Errors are messages for the reader.
///
/// An archive or disk image holding one file opens as that file.
pub fn open(bytes: Vec<u8>, name: &str, sample_rate: u32) -> Result<Opened, String> {
    match unwrap(bytes, name)? {
        Unwrapped::File(bytes) => open_file(&bytes, sample_rate),
        Unwrapped::Archive(archive) => Ok(Opened::Archive(archive)),
    }
}

enum Unwrapped {
    File(Vec<u8>),
    Archive(Archive),
}

fn unwrap(mut bytes: Vec<u8>, name: &str) -> Result<Unwrapped, String> {
    let mut name = name.to_owned();
    for _ in 0..MAX_DEPTH {
        let container = Container::from_bytes(bytes, &name).map_err(message)?;
        let plain = matches!(container, Container::PlainBytes(..));
        let mut entries = container.entries().map_err(message)?;
        // The Mac's own ZIPs carry a hidden twin of each file in here.
        entries.retain(|entry| !entry.path.starts_with("__MACOSX/"));
        let [entry] = entries.as_slice() else {
            return if entries.is_empty() {
                Err("There are no files in here.".to_owned())
            } else {
                Ok(Unwrapped::Archive(Archive { container, entries }))
            };
        };
        bytes = container.read(&entry.path).map_err(message)?;
        if plain {
            return Ok(Unwrapped::File(bytes));
        }
        name.clone_from(&entry.path);
    }
    Err("There are too many files inside one another here.".to_owned())
}

/// An archive or disk image with several files in it.
pub struct Archive {
    container: Container,
    entries: Vec<Entry>,
}

/// What a file is, without decoding it.
pub struct Kind {
    /// `None` when Play198x doesn't recognise it.
    pub name: Option<&'static CStr>,
    pub opens: bool,
    pub is_archive: bool,
}

impl Archive {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn open(&self, index: usize, sample_rate: u32) -> Result<Opened, String> {
        let (bytes, path) = self.read(index)?;
        open(bytes, path, sample_rate)
    }

    pub fn kind(&self, index: usize) -> Kind {
        let kind = |name, opens, is_archive| Kind {
            name,
            opens,
            is_archive,
        };
        match self
            .read(index)
            .and_then(|(bytes, path)| unwrap(bytes, path))
        {
            Ok(Unwrapped::Archive(archive)) => match archive.container {
                Container::Adf(_) => kind(Some(c"Amiga disk"), true, true),
                Container::Lha(_) => kind(Some(c"LHA archive"), true, true),
                _ => kind(Some(c"ZIP archive"), true, true),
            },
            Ok(Unwrapped::File(bytes)) => match identify(&bytes) {
                Some((format, _)) => kind(Some(name(format)), opens(format, &bytes), false),
                None => kind(None, false, false),
            },
            Err(_) => kind(Some(c"Can't be read"), false, false),
        }
    }

    fn read(&self, index: usize) -> Result<(Vec<u8>, &str), String> {
        let Some(entry) = self.entries.get(index) else {
            return Err("There is no such file in here.".to_owned());
        };
        let bytes = self.container.read(&entry.path).map_err(message)?;
        Ok((bytes, &entry.path))
    }
}

fn open_file(bytes: &[u8], sample_rate: u32) -> Result<Opened, String> {
    let Some((format, confidence)) = identify(bytes) else {
        return Err("Play198x doesn't recognise this file.".to_owned());
    };
    match format {
        Format::ProTracker
        | Format::Ay
        | Format::Gbs
        | Format::Nsf
        | Format::Sap
        | Format::Sid
        | Format::Spc
        | Format::Ym => song::open(bytes.into(), format, None, sample_rate)
            .map(|song| Opened::Tune(Box::new(song))),
        Format::Anim => {
            let animation = Animation::open(bytes.to_vec()).map_err(message)?;
            Ok(Opened::Animation(Box::new(animation)))
        }
        _ if opens(format, bytes) => Ok(Opened::Picture {
            image: decode::image(bytes, format).map_err(message)?,
            motion: Motion::open(bytes, format).map_err(message)?,
            format: name(format),
            probable: confidence == Confidence::Probable,
        }),
        _ => Err("This is a file from a newer format. Play198x can't open those yet.".to_owned()),
    }
}

fn opens(format: Format, bytes: &[u8]) -> bool {
    match format {
        Format::Sid => song::sid_opens(bytes),
        Format::Nsf => song::nsf_opens(bytes),
        Format::Sap => song::sap_opens(bytes),
        Format::Spc => song::spc_opens(bytes),
        Format::Ym => song::ym_opens(bytes),
        Format::ProTracker
        | Format::Ay
        | Format::Gbs
        | Format::Scr
        | Format::Koala
        | Format::ArtStudio
        | Format::Ilbm
        | Format::Degas
        | Format::Neochrome
        | Format::Anim => true,
        _ => false,
    }
}

fn name(format: Format) -> &'static CStr {
    match format {
        Format::Scr => c"ZX Spectrum screen",
        Format::Koala => c"C64 Koala picture",
        Format::ArtStudio => c"C64 Art Studio picture",
        Format::Ilbm => c"Amiga ILBM picture",
        Format::Degas => c"Atari ST DEGAS picture",
        Format::Neochrome => c"Atari ST NEOchrome picture",
        Format::ProTracker => c"ProTracker module",
        Format::Ay => c"ZX Spectrum .ay tune",
        Format::Gbs => c"Game Boy tune",
        Format::Nsf => c"NES tune",
        Format::Sap => c"Atari 8-bit tune",
        Format::Spc => c"SNES tune",
        Format::Sid => c"C64 SID tune",
        Format::Ym => c"YM tune",
        Format::Anim => c"Amiga animation",
        _ => c"Newer format",
    }
}

/// The core's own message, as a sentence.
pub fn message(error: Error) -> String {
    let text = error.to_string();
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), chars.as_str())
    })
}
