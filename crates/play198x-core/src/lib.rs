//! Open, identify and render retro media.
//!
//! The crate takes bytes from a plain file, a ZIP archive or an Amiga disk
//! image, works out what they are, and produces an RGBA image, an animation
//! that plays frame by frame, or a ProTracker module that plays.
//!
//! Nothing here panics on bad input, holds global state, or assumes a main
//! thread: the crate is built for an FFI boundary and for thumbnailers running
//! once per file inside somebody else's process.
//!
//! That covers what it allocates, which is the harder half of the promise. A
//! container is bounded when it is opened and an entry when it is read,
//! because an allocation large enough to fail aborts the process rather than
//! unwinding — worse than a panic in exactly the setting this crate is built
//! for, and precisely what a hostile file asks for when it declares a size
//! nobody checks.

// Absolute, for the shipped code. The workspace lint table only denies, so
// that a test binary can install the counting allocator that proves
// `Engine::render` allocates nothing; nothing in this crate's own source is
// allowed to reach for `unsafe` on the strength of that.
#![forbid(unsafe_code)]

pub mod anim;
mod atari_st;
pub mod container;
pub mod decode;
pub mod engine;
pub mod metadata;
pub mod motion;
pub mod probe;

#[cfg(any(
    feature = "ay",
    feature = "gbs",
    feature = "nsf",
    feature = "sap",
    feature = "sid",
    feature = "spc"
))]
pub mod host;
pub mod player;

/// Everything that can go wrong, from opening a path to decoding an entry.
///
/// Container errors say what is true rather than what is convenient. A
/// bootblock Amiga disk is **not** a corrupt ADF — it is a disk with no DOS
/// filesystem, and reporting it as corruption sends the reader looking for a
/// damaged image that does not exist.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The path could not be read.
    Io(std::io::Error),
    /// The container opened, but this entry is not in it.
    NoSuchEntry { path: String },
    /// The bytes are not any format this crate recognises.
    Unrecognised,
    /// A decoder rejected the bytes. Carries the decoder's own message.
    Decode { format: probe::Format, what: String },
    /// The container itself is malformed.
    Container { what: String },
    /// The thing named is larger than this crate will read into memory. Not
    /// damage: a well-formed archive can hold an entry bigger than we choose to
    /// open, and a well-formed file can be bigger than we choose to load.
    ///
    /// Separate from [`Self::Container`] because a caller needs the two apart —
    /// a thumbnailer skips an oversized entry and moves to the next one, but
    /// reports a corrupt archive.
    TooLarge {
        /// The entry name, or the path, that was refused.
        path: String,
        /// How many bytes it is, or claims to be.
        len: u64,
        /// The limit it passed.
        limit: u64,
    },
    /// The disk has no DOS filesystem — a bootblock or non-DOS disk, which is
    /// a different thing from a damaged one.
    NotAFilesystem,
    /// The file is a disk image this crate does not read: a flux or archive
    /// container such as IPF or DMS, or a high-density image. Named rather
    /// than measured, for the same reason [`Self::NotAFilesystem`] exists —
    /// telling the reader an IPF is the wrong *size* for an ADF sends them
    /// checking a truncated file that was never an ADF in the first place.
    UnsupportedContainer {
        /// Short name of the format the bytes identify — `"IPF"`, `"DMS"`.
        format: String,
        /// What it is, in a clause that finishes "…, which this crate does
        /// not read".
        detail: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "could not read the file: {err}"),
            Self::NoSuchEntry { path } => {
                write!(f, "the container holds no entry named `{path}`")
            }
            Self::Unrecognised => f.write_str("the bytes are not a format this crate recognises"),
            Self::Decode { format, what } => {
                write!(f, "the {format:?} decoder rejected the bytes: {what}")
            }
            Self::Container { what } => write!(f, "the container is damaged: {what}"),
            // Deliberately not phrased as damage. The archive is fine; this
            // crate simply will not read something this big into memory.
            Self::TooLarge { path, len, limit } => write!(
                f,
                "`{path}` is {len} bytes, past the {limit}-byte limit this crate will read"
            ),
            // Says what is true. A disk that boots from its bootblock simply
            // carries no DOS filesystem, so this must not read as damage.
            Self::NotAFilesystem => {
                f.write_str("the disk carries no DOS filesystem, so it has no files to list")
            }
            Self::UnsupportedContainer { format, detail } => write!(
                f,
                "the file is {format} — {detail}, which this crate does not read"
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}
