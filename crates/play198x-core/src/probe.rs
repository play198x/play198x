//! Identify a format from its bytes, and say how sure that identification is.
//!
//! Identification is from the bytes alone. Extensions on this material are
//! unreliable to the point of being noise — a module arrives as `.mod`, `.MOD`,
//! `mod.something`, or with no extension at all — so nothing here looks at a
//! name, and [`identify`] is not given one.
//!
//! # The signals, strongest first
//!
//! | Format | Signal | Confidence |
//! |---|---|---|
//! | ProTracker | a recognised magic at offset 1080 | [`Confidence::Certain`] |
//! | ILBM | `FORM` at 0 and `ILBM` at 8 | [`Confidence::Certain`] |
//! | ANIM | `FORM` at 0 and `ANIM` at 8 | [`Confidence::Certain`] |
//! | `.ay` | `ZXAY` at 0, `EMUL` at 4, and at least [`AY_MIN_LEN`] bytes | [`Confidence::Certain`] |
//! | PSID/RSID | `PSID` or `RSID` at 0 and at least [`SID_MIN_LEN`] bytes | [`Confidence::Certain`] |
//! | NSF | `NESM` and a 0x1A byte at 0 and at least [`NSF_MIN_LEN`] bytes | [`Confidence::Certain`] |
//! | GBS | `GBS` at 0 and at least [`GBS_MIN_LEN`] bytes | [`Confidence::Certain`] |
//! | SPC | `SNES-SPC700 Sound File Data` at 0 | [`Confidence::Certain`] |
//! | SAP | `SAP` and a line end at 0 | [`Confidence::Certain`] |
//! | Koala | load address `0x6000` **and** length 10,003 | [`Confidence::Certain`] |
//! | DEGAS Elite, compressed | a mode word with the top bit set, and a screen that unpacks | [`Confidence::Certain`] |
//! | NEOchrome | length exactly 32,128, a zero word, then a screen mode | [`Confidence::Probable`] |
//! | DEGAS | length 32,034, 32,066 or 32,128, and a screen mode | [`Confidence::Probable`] |
//! | Art Studio | load address `0x2000` **and** length 9,002..=9,009 | [`Confidence::Probable`] |
//! | SCR | length exactly 6,912, and nothing above matched | [`Confidence::Probable`] |
//!
//! **What separates the two halves of that table is whether a miss can be
//! caught.** The four certain formats carry a magic number or a checksum, so
//! bytes that are not one of them fail to match rather than matching wrongly.
//! The two probable ones have neither: a load address and a length are the
//! whole signal, and plenty of files that are not Art Studio bitmaps begin
//! `0x2000` and run to 9,009 bytes.
//!
//! That is the fact a caller needs. A wrong `Probable` does not surface as an
//! error — the decoder accepts the bytes and produces a picture that simply
//! looks wrong — so an interface built on this should say when an
//! identification is weak rather than presenting it as settled.
//!
//! The order is the substance, not an implementation detail. SCR is identified
//! by its length and nothing else, so it must be tried last: an ILBM, a
//! module or an `.ay` file that happens to run to 6,912 bytes is neither rare
//! nor contrived, and testing the weak rule first would hand back a Spectrum
//! screen for any of them.
//!
//! # Why a confidence and not a bare answer
//!
//! Five of the six rules rest on a magic number or on two independent facts
//! agreeing. The sixth rests on a file being 6,912 bytes long, which is a
//! property any 6,912 bytes have. That is genuinely weak evidence and the
//! return type says so, so an interface can present a `Probable` result
//! differently — offer it, rather than assert it — instead of every caller
//! having to remember which formats are guesses.
//!
//! # Known gap, deliberately left
//!
//! A self-extracting archive — a ZIP with an executable stub in front of it —
//! is missed by [`crate::container`]'s four-byte sniff, because a ZIP is found
//! from its tail rather than its head, while `zip::ZipArchive::new` parses one
//! happily. SFX `.exe` archives are common for this material. Catching them
//! means scanning the tail for an end-of-central-directory record, which is new
//! capability rather than a bug fix, and it belongs here beside the other
//! from-the-bytes identification rather than in the container's cheap sniff.
//! Recorded so it is a known absence rather than a silent one.

use format198x_commodore_amiga_mod::is_module;

/// A format this crate can decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Format {
    /// Sinclair ZX Spectrum screen memory dump.
    Scr,
    /// Commodore 64 Koala Painter multicolour bitmap.
    Koala,
    /// Commodore 64 Advanced Art Studio high-resolution bitmap.
    ArtStudio,
    /// Amiga IFF interleaved bitmap.
    Ilbm,
    /// ProTracker module.
    ProTracker,
    /// ZXAY/EMUL `.ay` tune: Z80 code and data for a 128K Spectrum host to
    /// run, not sample data. Identifying one needs eight bytes of magic and
    /// a file long enough to hold a header ([`AY_MIN_LEN`]) — no Z80 and no
    /// sound chip — so this variant and the rule below are not behind the
    /// `ay` feature that its player and its host are; see `player::ay`.
    Ay,
    /// Commodore SID tune container. Identification is always available;
    /// callable playback is behind the optional `sid` feature.
    Sid,
    /// NES Sound Format tune: a game's own 6502 music code. Playing one
    /// needs the `nsf` feature; identifying one does not.
    Nsf,
    /// Amiga IFF animation: an ILBM frame followed by delta frames. Played
    /// with [`crate::anim::Animation`], not decoded as a still.
    ///
    /// Last, as every new variant must be: inserting one earlier renumbers
    /// the variants after it, which breaks a caller casting with `as`.
    Anim,
    /// An Atari ST DEGAS or DEGAS Elite picture, `.pi1` to `.pc3`.
    Degas,
    /// An Atari ST NEOchrome picture, `.neo`.
    Neochrome,
    /// A YM tune: what a program sent to an Atari ST's sound chip. Playing one
    /// needs the `ym` feature. Most are packed in an LHA archive, which
    /// [`crate::container`] opens.
    Ym,
    /// Game Boy Sound System tune: a game's own music code. Playing one needs
    /// the `gbs` feature; identifying one does not.
    Gbs,
    /// A SAP tune: an Atari 8-bit program's own music code. Playing one needs
    /// the `sap` feature; identifying one does not.
    Sap,
    /// An SPC tune: a snapshot of the SNES's sound module. Playing one needs
    /// the `spc` feature; identifying one does not.
    Spc,
}

/// How much the evidence behind an identification is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// A magic number or structural signature identifies this and nothing else.
    Certain,
    /// The bytes are consistent with this format, but the evidence is weak —
    /// a length or a load address that other things also have.
    Probable,
}

/// The shortest run of bytes `player::ay::format::parse` accepts as an `.ay`
/// file: the fixed header, through `PSongsStructure` at offset 18.
///
/// Declared here and used by the parser, rather than the other way round,
/// because [`identify`] is not behind the `ay` feature and the parser is.
/// The two have to agree: a length only one of them enforces means a file can
/// identify as [`Confidence::Certain`] and then fail to parse as the `.ay`
/// parser's `NotAnAyFile`, which is a worse answer than either alone.
/// (Unlinked deliberately: a link from this module to a gated one cannot
/// resolve in a default build, and would be a rustdoc warning on every
/// consumer that never asked for a Z80.) Written once for the same reason
/// the `.ay` rule itself is not gated — see this module's note on naming a
/// format without acquiring a Z80 to do it.
pub const AY_MIN_LEN: usize = 20;

/// Shortest complete SID v1 header. Later versions carry six more bytes, but
/// their parser validates that after identification has named the container.
pub const SID_MIN_LEN: usize = 0x76;

/// An NSF header. A file this short holds no music code.
pub const NSF_MIN_LEN: usize = 0x80;

/// A GBS header. A file this short holds no music code.
pub const GBS_MIN_LEN: usize = 0x70;

/// How every version of an SPC file starts.
pub const SPC_MAGIC: &[u8] = b"SNES-SPC700 Sound File Data";

/// The first line of a SAP file's header, which is text.
pub const SAP_MAGIC: &[u8] = b"SAP\r\n";

/// Work out what `bytes` are.
///
/// Returns `None` when nothing matches, which includes an empty slice: this
/// takes arbitrary bytes by definition and never panics on any of them, because
/// a panic reaching the FFI boundary this crate is built for is undefined
/// behaviour rather than a crash.
#[must_use]
pub fn identify(bytes: &[u8]) -> Option<(Format, Confidence)> {
    // Strongest first. A magic number at a fixed offset identifies one format
    // and nothing else, so these three — this pair plus the `.ay` check right
    // below them — can never be wrong about a file that merely has a
    // coincidental length.
    if is_module(bytes) {
        return Some((Format::ProTracker, Confidence::Certain));
    }

    if is_ilbm(bytes) {
        return Some((Format::Ilbm, Confidence::Certain));
    }

    if is_form(bytes, b"ANIM") {
        return Some((Format::Anim, Confidence::Certain));
    }

    // `ZXAY` plus `EMUL`, eight bytes of magic in fixed positions, and the
    // header length the parser also insists on — the same two tests
    // `player::ay::format::parse` applies to accept the file, sharing the
    // same constant so the pair cannot drift into disagreeing.
    //
    // Not behind the `ay` feature, unlike everything that plays one. Naming
    // this file costs eight byte comparisons and a length check; nothing
    // here touches a Z80 or an AY chip. A default build that could plainly say ".ay" and instead
    // reported nothing would be the exact silent failure this module's
    // confidence system exists to avoid.
    if bytes.len() >= AY_MIN_LEN && &bytes[0..4] == b"ZXAY" && &bytes[4..8] == b"EMUL" {
        return Some((Format::Ay, Confidence::Certain));
    }

    if bytes.len() >= SID_MIN_LEN && matches!(&bytes[0..4], b"PSID" | b"RSID") {
        return Some((Format::Sid, Confidence::Certain));
    }

    if bytes.len() >= NSF_MIN_LEN && bytes.starts_with(b"NESM\x1a") {
        return Some((Format::Nsf, Confidence::Certain));
    }

    if bytes.len() >= GBS_MIN_LEN && bytes.starts_with(b"GBS") {
        return Some((Format::Gbs, Confidence::Certain));
    }

    if bytes.starts_with(SPC_MAGIC) {
        return Some((Format::Spc, Confidence::Certain));
    }

    if bytes.starts_with(SAP_MAGIC) {
        return Some((Format::Sap, Confidence::Certain));
    }

    if is_ym(bytes) {
        return Some((Format::Ym, Confidence::Certain));
    }

    // Two independent facts each. A C64 file's first two bytes are the load
    // address the KERNAL will use, which on its own is far too common to mean
    // anything — plenty of files start `00 60`. Paired with the exact length
    // the format produces, it is decisive.
    let load_address = load_address(bytes);

    if load_address == Some(format198x_commodore_c64_koala::LOAD_ADDRESS)
        && bytes.len() == format198x_commodore_c64_koala::FILE_LEN
    {
        return Some((Format::Koala, Confidence::Certain));
    }

    if let Some(found) = atari_st(bytes) {
        return Some(found);
    }

    // Art Studio's trailing seven-byte pad is optional in the wild, so the
    // length is a small range rather than a single number. Both ends come from
    // the crate that decodes it.
    //
    // `Probable`, not `Certain`, and the reason is what happens downstream
    // rather than the strength of the two signals here. `$2000` is about the
    // commonest load address on the C64, so the evidence is a very ordinary
    // address plus an eight-byte-wide length window. That would be tolerable if
    // anything later could catch a miss — but the Art Studio decoder checks
    // exactly these two facts and nothing else, so a file that is not one
    // decodes *successfully* into a wrong-looking picture. There is no second
    // check anywhere in the pipeline.
    //
    // Reporting it as `Probable` is the only place that doubt can be expressed,
    // and it lets a shell show the result with a caveat instead of asserting a
    // picture it cannot stand behind. Koala earns `Certain` on the same shape
    // of evidence because `$6000` is unusual and its length is exact.
    if load_address == Some(format198x_commodore_c64_art_studio::LOAD_ADDRESS)
        && (format198x_commodore_c64_art_studio::MIN_FILE_LEN
            ..=format198x_commodore_c64_art_studio::FILE_LEN)
            .contains(&bytes.len())
    {
        return Some((Format::ArtStudio, Confidence::Probable));
    }

    // Last, and only ever `Probable`. A SCR is a raw dump of Spectrum screen
    // memory: no header, no magic, no structure a decoder could check. Every
    // 6,912-byte file is a valid one, so the length is the whole of the
    // evidence — hence the position in this function and the confidence it
    // returns. Promoting this to `Certain` would be a lie about what was
    // measured, and would make every other rule's `Certain` worth less.
    if bytes.len() == format198x_sinclair_zx_spectrum_scr::FILE_LEN {
        return Some((Format::Scr, Confidence::Probable));
    }

    None
}

/// Whether these bytes open an EA-IFF-85 `FORM` whose type is `ILBM`.
///
/// Spelled out here rather than taken from the ILBM crate, which exports no
/// constant for either four-byte tag — the only one of the five that does not.
/// Calling `decode` instead would parse the whole image to answer a question
/// about its first twelve bytes.
/// A YM tune, or one of the related files that are refused by name when opened.
fn is_ym(bytes: &[u8]) -> bool {
    match bytes.first_chunk::<4>() {
        // YM2 and YM3 are 14 bytes a frame, and YM3b ends with four more.
        Some(b"YM2!" | b"YM3!") => bytes.len() > 4 && (bytes.len() - 4).is_multiple_of(14),
        Some(b"YM3b") => bytes.len() > 8 && (bytes.len() - 8).is_multiple_of(14),
        Some(b"YM4!" | b"YM5!" | b"YM6!" | b"MIX1" | b"YMT1" | b"YMT2") => {
            bytes[4..].starts_with(b"LeOnArD!")
        }
        _ => false,
    }
}

/// The most a compressed DEGAS picture can take: every line as it is, with its
/// control bytes, the cycles, and the padding of one 128-byte modem block.
const DEGAS_PACKED_MAX: usize = 34 + 32_000 + 800 + 32 + 128;

/// An Atari ST picture. Neither format has a magic number, so the plain ones
/// are only ever `Probable`: a length and a small number in the right place.
///
/// A compressed one is `Certain`, because it is unpacked to find out. Its 32,000
/// bytes are packed as up to 800 rows that must each end exactly on time, which
/// a file that is something else does not do.
fn atari_st(bytes: &[u8]) -> Option<(Format, Confidence)> {
    use format198x_atari_st_degas as degas;
    use format198x_atari_st_neochrome as neochrome;

    let first = u16::from_be_bytes(*bytes.first_chunk()?);
    if first & 0x8000 != 0 {
        let fits = bytes.len() <= DEGAS_PACKED_MAX && degas::decode(bytes).is_ok();
        return fits.then_some((Format::Degas, Confidence::Certain));
    }
    // Before DEGAS, because some DEGAS files are padded to this length. A padded
    // low-resolution one whose first colours are black looks the same, and
    // loses.
    if bytes.len() == neochrome::FILE_LEN && neochrome::decode(bytes).is_ok() {
        return Some((Format::Neochrome, Confidence::Probable));
    }
    const PLAIN: usize = degas::HEADER_LEN + degas::SCREEN_LEN;
    const ELITE: usize = PLAIN + degas::CYCLES_LEN;
    (matches!(bytes.len(), PLAIN | ELITE | neochrome::FILE_LEN) && degas::decode(bytes).is_ok())
        .then_some((Format::Degas, Confidence::Probable))
}

fn is_ilbm(bytes: &[u8]) -> bool {
    is_form(bytes, b"ILBM")
}

/// Whether these bytes open an EA-IFF-85 `FORM` of type `form_type`.
fn is_form(bytes: &[u8], form_type: &[u8; 4]) -> bool {
    bytes.first_chunk::<4>() == Some(b"FORM")
        && bytes.get(8..12).is_some_and(|found| found == form_type)
}

/// The C64 load address in the first two bytes, little-endian, if there are two.
fn load_address(bytes: &[u8]) -> Option<u16> {
    bytes.first_chunk::<2>().map(|two| u16::from_le_bytes(*two))
}
