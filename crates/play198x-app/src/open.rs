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

/// The files in one folder of an archive.
pub struct Folder {
    /// Empty at the top level. An archive inside another is a folder too.
    pub path: String,
    pub items: Vec<Item>,
}

/// A file that is not itself an archive. Its names come from the archive
/// exactly as written, so they are for showing and never for saving to.
pub struct Item {
    /// The file's place in each archive on the way down to it.
    pub id: Vec<usize>,
    pub name: String,
    pub kind: Kind,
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

    /// Everything inside, including archives within this one. It reads every
    /// file, so it can take a while.
    pub fn contents(&self) -> Vec<Folder> {
        self.folders(&[], "")
    }

    /// Open the file with this [`Item::id`].
    pub fn open_item(&self, id: &[usize], sample_rate: u32) -> Result<Opened, String> {
        let missing = || "There is no such file in here.".to_owned();
        let (last, outer) = id.split_last().ok_or_else(missing)?;
        let mut inner;
        let mut archive = self;
        for index in outer {
            let Opened::Archive(next) = archive.open(*index, sample_rate)? else {
                return Err(missing());
            };
            inner = next;
            archive = &inner;
        }
        archive.open(*last, sample_rate)
    }

    fn folders(&self, id: &[usize], path: &str) -> Vec<Folder> {
        let mut folders: Vec<Folder> = Vec::new();
        let mut inner = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let (folder, name) = entry.path.rsplit_once('/').unwrap_or(("", &entry.path));
            let folder = join(path, folder);
            let id = [id, &[index]].concat();
            let kind = self.kind(index);
            // A damaged archive can nest for ever.
            if kind.is_archive
                && id.len() < MAX_DEPTH
                && let Ok((bytes, path)) = self.read(index)
                && let Ok(Unwrapped::Archive(archive)) = unwrap(bytes, path)
            {
                inner.extend(archive.folders(&id, &join(&folder, name)));
                continue;
            }
            let item = Item {
                id,
                name: name.to_owned(),
                kind: Kind {
                    opens: kind.opens && !kind.is_archive,
                    ..kind
                },
            };
            match folders.iter_mut().find(|it| it.path == folder) {
                Some(folder) => folder.items.push(item),
                None => folders.push(Folder {
                    path: folder,
                    items: vec![item],
                }),
            }
        }
        folders.extend(inner);
        folders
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

fn join(folder: &str, name: &str) -> String {
    match (folder, name) {
        ("", name) => name.to_owned(),
        (folder, "") => folder.to_owned(),
        (folder, name) => format!("{folder}/{name}"),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP with its files stored uncompressed.
    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let crc = !bytes.iter().fold(!0_u32, |crc, byte| {
                (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                    crc >> 1 ^ (0xEDB8_8320 * (crc & 1))
                })
            });
            let length = (bytes.len() as u32).to_le_bytes();
            let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
            common.extend(crc.to_le_bytes());
            common.extend(length);
            common.extend(length);
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            directory.extend(b"PK\x01\x02\x14\x00");
            directory.extend(&common);
            directory.extend([0; 10]);
            directory.extend((out.len() as u32).to_le_bytes());
            directory.extend(name.as_bytes());
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(*bytes);
        }
        let start = (out.len() as u32).to_le_bytes();
        let count = (files.len() as u16).to_le_bytes();
        out.extend(&directory);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(count);
        out.extend(count);
        out.extend((directory.len() as u32).to_le_bytes());
        out.extend(start);
        out.extend([0, 0]);
        out
    }

    fn archive(bytes: Vec<u8>) -> Archive {
        match open(bytes, "test.zip", 48_000) {
            Ok(Opened::Archive(archive)) => archive,
            Ok(_) => panic!("this isn't an archive"),
            Err(message) => panic!("{message}"),
        }
    }

    #[test]
    fn lists_folders_and_the_archives_within() {
        let screen = [0; 6_912];
        let inner = zip(&[("Songs/note", b"hello"), ("b.scr", &screen)]);
        let archive = archive(zip(&[
            ("read.me", b"hello"),
            ("Art/a.scr", &screen),
            ("disks/one.zip", &inner),
            ("last.scr", &screen),
        ]));
        let folders = archive.contents();
        let paths: Vec<_> = folders.iter().map(|it| it.path.as_str()).collect();
        assert_eq!(paths, ["", "Art", "disks/one.zip/Songs", "disks/one.zip"]);
        let names: Vec<_> = folders[0].items.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["read.me", "last.scr"]);
        assert!(!folders[0].items[0].kind.opens && folders[0].items[0].kind.name.is_none());

        let deep = &folders[3].items[0];
        assert_eq!((deep.id.as_slice(), deep.kind.opens), (&[2, 1][..], true));
        let opened = archive.open_item(&deep.id, 48_000);
        assert!(matches!(opened, Ok(Opened::Picture { .. })));
        for missing in [&[][..], &[9], &[1, 0], &[2, 9]] {
            assert!(archive.open_item(missing, 48_000).is_err(), "{missing:?}");
        }
    }

    #[test]
    fn stops_looking_inside_endless_archives() {
        let mut nested = zip(&[("a", b"hello"), ("b", b"hello")]);
        for _ in 0..8 {
            nested = zip(&[("a", b"hello"), ("in.zip", &nested)]);
        }
        let folders = archive(nested).contents();
        let last = folders.last().and_then(|it| it.items.last());
        let last = last.map(|it| (it.id.len(), it.kind.name, it.kind.opens));
        assert_eq!(last, Some((MAX_DEPTH, Some(c"ZIP archive"), false)));
    }
}
