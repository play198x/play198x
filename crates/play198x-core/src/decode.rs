//! Turn identified bytes into something an interface can show or play.
//!
//! The Format198x crates stay index-only, because a palette belongs to
//! `mediaspec198x` and a dependency-free format crate cannot reach it. The
//! conversion to RGBA therefore happens here, where the palette is in hand.
//!
//! # Where each machine's colours come from
//!
//! | Format | Palette | Pixel aspect |
//! |---|---|---|
//! | SCR | `mediaspec198x`, Spectrum default interpretation | Spectrum `standard` mode |
//! | Koala | `mediaspec198x`, C64 default interpretation | C64 `multicolour-bitmap` mode |
//! | Art Studio | `mediaspec198x`, C64 default interpretation | C64 `hires-bitmap` mode |
//! | ILBM | the file's own CMAP chunk, through HAM6 or Extra Half-Brite when CAMG names one | Amiga OCS lores/hires mode, per CAMG, with lines half as tall when interlaced |
//! | DEGAS, NEOchrome | the file's own palette words, as `atari_st` reads them | low resolution 1:1, medium 1:2, high 1:1 |
//!
//! **No palette constant appears in this module**, and none should. The
//! Amiga is the one machine with no default table to look up, and that is not
//! a gap: OCS colour registers hold four bits per gun, so the machine's
//! palette model is a parametric gamut rather than a fixed table, and an ILBM
//! carries the twelve-bit values it actually used in its CMAP chunk. The
//! answer to "what is the Amiga's default palette" is that there isn't one.
//!
//! Pixel aspects come from the same spec for the same reason. They are
//! mode-relative — the width-to-height shape of one mode pixel against the
//! machine's own single-width pixel — so a C64 multicolour pixel is 2:1 and an
//! Amiga hires pixel is 1:2. A shell scales by the ratio and gets a picture
//! the right shape on every machine, which is the whole point of taking one
//! convention from one place rather than inventing a second here.

use crate::{Error, probe::Format};
use format198x_commodore_amiga_ilbm::CAMG_LACE;
use mediaspec198x::{MachineGraphics, NamedPalette, ScreenMode};

/// A decoded picture, ready to upload as a texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in mode pixels.
    pub width: u32,
    /// Height in mode pixels.
    pub height: u32,
    /// Row-major RGBA8, `width * height * 4` bytes. Alpha is always opaque:
    /// none of these formats has a transparency channel.
    pub rgba: Vec<u8>,
    /// Width : height of one mode pixel, relative to the machine's own
    /// single-width pixel. Non-square pixels are the norm on this hardware, so
    /// a shell that ignores this draws a C64 multicolour picture at half its
    /// real width. Both components are non-zero.
    pub pixel_aspect: (u32, u32),
    /// The colours the picture was drawn from, in hardware index order —
    /// `mediaspec198x`'s table for the fixed-palette machines, the file's own
    /// CMAP for an ILBM.
    ///
    /// Kept because it cannot be recovered from [`rgba`](Self::rgba)
    /// afterwards: a picture that never uses colour 5 loses it, and the index
    /// order goes with it. `metadata::image_meta` reports this, and a shell
    /// that offers a palette view or a recolour needs it; deriving it from the
    /// pixels instead would be a different, smaller fact wearing the same name.
    pub palette: Vec<(u8, u8, u8)>,
    /// What the bytes were identified as.
    pub format: Format,
}

/// Decode `bytes`, which the caller has already identified as `format`, into
/// RGBA.
///
/// Passing the wrong `format` is not undefined behaviour, only an error: the
/// decoder for that format rejects the bytes and says so.
///
/// # Errors
///
/// [`Error::Decode`] naming `format` and carrying the decoder's own message,
/// whenever the bytes are not a picture that format's decoder accepts, or the
/// spec data the conversion needs is missing.
pub fn image(bytes: &[u8], format: Format) -> Result<Image, Error> {
    match format {
        Format::Scr => spectrum_screen(bytes),
        Format::Koala => koala(bytes),
        Format::ArtStudio => art_studio(bytes),
        Format::Ilbm => ilbm(bytes),
        Format::Degas | Format::Neochrome => atari_st(bytes, format),
        // An animation is a sequence of frames with its own clock, so it is
        // played rather than decoded as one picture.
        Format::Anim => Err(Error::Decode {
            format,
            what: "an ANIM is a sequence of frames, not one picture; use `anim::Animation`"
                .to_owned(),
        }),
        // A module is played, not displayed. Routed here rather than left to a
        // catch-all so that adding a picture format to `Format` is a compile
        // error in this match instead of a silent "not an image".
        Format::ProTracker => Err(Error::Decode {
            format,
            what: "a ProTracker module is music, not a picture; use `decode::module`".to_owned(),
        }),
        // An `.ay` tune is Z80 code and data run on a virtual 128K Spectrum,
        // not a picture — same reasoning as ProTracker above. `Format::Ay` is
        // named here unconditionally even though playing one needs the `ay`
        // feature, because refusing correctly does not: this arm exists in
        // every build so identifying an `.ay` a build cannot play still gets
        // an honest answer instead of one this match forgot to write.
        Format::Ay => Err(Error::Decode {
            format,
            what: "an .ay tune is code for a Z80 to run, not a picture; use `player::ay`"
                .to_owned(),
        }),
        Format::Sid => Err(Error::Decode {
            format,
            what: "a SID tune is 6502 code and chip data, not a picture; use `player::sid`"
                .to_owned(),
        }),
        Format::Ym => Err(Error::Decode {
            format,
            what: "a YM tune is sound chip data, not a picture; use `player::ym`".to_owned(),
        }),
        Format::Gbs => Err(Error::Decode {
            format,
            what: "a GBS tune is Game Boy code and chip data, not a picture; use `player::gbs`"
                .to_owned(),
        }),
        Format::Spc => Err(Error::Decode {
            format,
            what: "an SPC tune is SPC700 code and samples, not a picture; use `player::spc`"
                .to_owned(),
        }),
        Format::Sap => Err(Error::Decode {
            format,
            what: "a SAP tune is 6502 code and chip data, not a picture; use `player::sap`"
                .to_owned(),
        }),
        Format::Nsf => Err(Error::Decode {
            format,
            what: "an NSF tune is 6502 code and chip data, not a picture; use `player::nsf`"
                .to_owned(),
        }),
    }
}

/// Decode a ProTracker module.
///
/// Separate from [`image`] because the result is played rather than displayed,
/// and the engine consumes it directly.
///
/// # Errors
///
/// [`Error::Decode`] naming [`Format::ProTracker`] and carrying the decoder's
/// own message. This is the **expected** outcome for a `6CHN`, `8CHN` or
/// `FLT8` module: [`crate::probe::identify`] reports those as ProTracker with
/// certainty, because that is what they are, while this crate's decoder handles
/// four channels only. Identifying a file honestly and then failing to decode
/// it is a truthful pair of answers, not an inconsistency to paper over.
pub fn module(bytes: &[u8]) -> Result<format198x_commodore_amiga_mod::Module, Error> {
    format198x_commodore_amiga_mod::decode(bytes).map_err(|err| Error::Decode {
        format: Format::ProTracker,
        what: err.to_string(),
    })
}

/// Look a machine up in the spec, or say which one is missing.
fn machine(id: &'static str, format: Format) -> Result<&'static MachineGraphics, Error> {
    mediaspec198x::machine(id).ok_or_else(|| Error::Decode {
        format,
        what: format!("the media spec describes no machine `{id}`"),
    })
}

/// A machine's screen mode by name, or say which one is missing.
fn mode(
    machine: &'static MachineGraphics,
    name: &'static str,
    format: Format,
) -> Result<&'static ScreenMode, Error> {
    machine.mode(name).ok_or_else(|| Error::Decode {
        format,
        what: format!("the media spec gives `{}` no `{name}` mode", machine.id),
    })
}

/// A machine's pinned default palette interpretation, or say it has none.
///
/// Only ever called for the fixed-palette machines. A gamut machine legitimately
/// answers `None` here, which is why the Amiga path never asks.
fn default_palette(
    machine: &'static MachineGraphics,
    format: Format,
) -> Result<&'static NamedPalette, Error> {
    machine.default_palette().ok_or_else(|| Error::Decode {
        format,
        what: format!("the media spec pins `{}` no default palette", machine.id),
    })
}

/// The mode-relative pixel shape, widened for the public type.
fn pixel_aspect(mode: &ScreenMode) -> (u32, u32) {
    (
        u32::from(mode.pixel_aspect.horizontal),
        u32::from(mode.pixel_aspect.vertical),
    )
}

/// A spec palette as plain triples, for [`Image::palette`].
///
/// The public type says `(u8, u8, u8)` rather than `mediaspec198x::Rgb` so that
/// the ILBM path, whose colours come from a file and never touch the spec, can
/// report in the same terms as the machines that do.
fn triples(palette: &NamedPalette) -> Vec<(u8, u8, u8)> {
    palette.colours.iter().map(|c| (c.r, c.g, c.b)).collect()
}

/// Append one hardware colour index's RGBA to `rgba`.
///
/// Indexing `colours` directly would be a panic on a palette shorter than the
/// indices a format can produce — reachable, because the two come from
/// different crates, and undefined behaviour at the FFI boundary this crate is
/// built for. So it is a lookup that can fail and says what failed.
fn push_indexed(
    rgba: &mut Vec<u8>,
    palette: &NamedPalette,
    index: u8,
    format: Format,
) -> Result<(), Error> {
    let colour = palette
        .colours
        .get(usize::from(index))
        .ok_or_else(|| Error::Decode {
            format,
            what: format!(
                "colour index {index} is past the {} entries of palette `{}`",
                palette.colours.len(),
                palette.name
            ),
        })?;
    rgba.extend_from_slice(&[colour.r, colour.g, colour.b, 0xFF]);
    Ok(())
}

/// Say that a decoder produced no pixel where the geometry says there is one.
///
/// Every one of these lookups is in-range by the geometry the same crate
/// reports, so this message means the format crate and its own constants have
/// disagreed — worth naming rather than silently painting black.
fn missing_pixel(x: usize, y: usize, format: Format) -> Error {
    Error::Decode {
        format,
        what: format!("the decoder has no pixel at ({x}, {y}) inside its own dimensions"),
    }
}

/// A Spectrum screen: one bit per pixel, with INK and PAPER per 8×8 cell.
fn spectrum_screen(bytes: &[u8]) -> Result<Image, Error> {
    spectrum_screen_at(bytes, false)
}

/// The same, with INK and PAPER swapped in every FLASH cell when `swapped`.
pub(crate) fn spectrum_screen_at(bytes: &[u8], swapped: bool) -> Result<Image, Error> {
    const FORMAT: Format = Format::Scr;

    let screen =
        format198x_sinclair_zx_spectrum_scr::decode(bytes).map_err(|err| Error::Decode {
            format: FORMAT,
            what: err.to_string(),
        })?;

    let machine = machine("sinclair-zx-spectrum", FORMAT)?;
    let mode = mode(machine, "standard", FORMAT)?;
    let palette = default_palette(machine, FORMAT)?;

    let width = usize::from(mode.paper_width);
    let height = usize::from(mode.paper_height);
    let mut rgba = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        for x in 0..width {
            let attribute = *screen
                .attributes
                .get((y / 8) * format198x_sinclair_zx_spectrum_scr::COLUMNS + x / 8)
                .ok_or_else(|| missing_pixel(x, y, FORMAT))?;

            // `FBPPPIII`. BRIGHT selects the palette's upper half for INK and
            // PAPER together — never one and not the other — which is why it
            // is applied to whichever of the two this pixel took, rather than
            // being folded into either colour. FLASH swaps INK and PAPER as
            // time passes, so a still picture shows the unswapped state and
            // `motion` asks for the other.
            let bright = (attribute >> 6) & 1;
            let set = screen
                .pixel(x, y)
                .ok_or_else(|| missing_pixel(x, y, FORMAT))?;
            let colour = if set != (swapped && attribute & 0x80 != 0) {
                attribute & 0b111
            } else {
                (attribute >> 3) & 0b111
            };

            push_indexed(&mut rgba, palette, (bright << 3) | colour, FORMAT)?;
        }
    }

    Ok(Image {
        width: u32::from(mode.paper_width),
        height: u32::from(mode.paper_height),
        rgba,
        pixel_aspect: pixel_aspect(mode),
        palette: triples(palette),
        format: FORMAT,
    })
}

/// A C64 multicolour bitmap: double-wide pixels, four colours per cell, one of
/// them shared by the whole screen.
fn koala(bytes: &[u8]) -> Result<Image, Error> {
    const FORMAT: Format = Format::Koala;

    let picture = format198x_commodore_c64_koala::decode(bytes).map_err(|err| Error::Decode {
        format: FORMAT,
        what: err.to_string(),
    })?;

    let machine = machine("commodore-c64", FORMAT)?;
    let mode = mode(machine, "multicolour-bitmap", FORMAT)?;
    let palette = default_palette(machine, FORMAT)?;

    from_indices(mode, palette, FORMAT, |x, y| picture.color_index(x, y))
}

/// A C64 high-resolution bitmap: two freely chosen colours per 8×8 cell.
fn art_studio(bytes: &[u8]) -> Result<Image, Error> {
    const FORMAT: Format = Format::ArtStudio;

    let picture =
        format198x_commodore_c64_art_studio::decode(bytes).map_err(|err| Error::Decode {
            format: FORMAT,
            what: err.to_string(),
        })?;

    let machine = machine("commodore-c64", FORMAT)?;
    let mode = mode(machine, "hires-bitmap", FORMAT)?;
    let palette = default_palette(machine, FORMAT)?;

    from_indices(mode, palette, FORMAT, |x, y| picture.color_index(x, y))
}

/// Walk a mode's paper, asking `index_at` for each pixel's hardware colour.
///
/// The two C64 formats differ only in their geometry and in how they resolve a
/// cell, both of which their own crates already answer, so the walk itself is
/// stated once.
fn from_indices(
    mode: &ScreenMode,
    palette: &NamedPalette,
    format: Format,
    index_at: impl Fn(usize, usize) -> Option<u8>,
) -> Result<Image, Error> {
    let width = usize::from(mode.paper_width);
    let height = usize::from(mode.paper_height);
    let mut rgba = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        for x in 0..width {
            let index = index_at(x, y).ok_or_else(|| missing_pixel(x, y, format))?;
            push_indexed(&mut rgba, palette, index, format)?;
        }
    }

    Ok(Image {
        width: u32::from(mode.paper_width),
        height: u32::from(mode.paper_height),
        rgba,
        pixel_aspect: pixel_aspect(mode),
        palette: triples(palette),
        format,
    })
}

/// An Amiga ILBM, which carries its own palette.
///
/// The one path with no `mediaspec198x` palette lookup, and the reason the
/// Amiga's `default_interpretation` being `None` is an answer rather than a
/// gap: the file says what its colours were.
/// Decode an Atari ST picture. The palette is what the screen mode can show at
/// once, so medium resolution reports four of the file's 16 colours.
fn atari_st(bytes: &[u8], format: Format) -> Result<Image, Error> {
    let picture = crate::atari_st::picture(bytes, format)?;
    let mut rgba = Vec::new();
    amiga_rgba(
        &picture.pixels,
        usize::from(picture.width),
        picture.planes,
        &picture.palette,
        0,
        format,
        &mut rgba,
    )?;
    let shown = picture.palette.iter().take(1 << picture.planes);
    Ok(Image {
        width: u32::from(picture.width),
        height: u32::from(picture.height),
        rgba,
        pixel_aspect: picture.pixel_aspect,
        palette: shown.map(|&[r, g, b]| (r, g, b)).collect(),
        format,
    })
}

fn ilbm(bytes: &[u8]) -> Result<Image, Error> {
    const FORMAT: Format = Format::Ilbm;

    let picture = format198x_commodore_amiga_ilbm::decode(bytes).map_err(|err| Error::Decode {
        format: FORMAT,
        what: err.to_string(),
    })?;

    let mut rgba = Vec::new();
    amiga_rgba(
        &picture.pixels,
        usize::from(picture.width),
        picture.n_planes,
        &picture.palette,
        picture.camg,
        FORMAT,
        &mut rgba,
    )?;

    Ok(Image {
        width: u32::from(picture.width),
        height: u32::from(picture.height),
        rgba,
        pixel_aspect: amiga_pixel_aspect(picture.camg, FORMAT)?,
        palette: picture.palette.iter().map(|&[r, g, b]| (r, g, b)).collect(),
        format: FORMAT,
    })
}

/// CAMG viewmode bit for hold-and-modify, `HAM` in `graphics/view.h`
/// (Amiga ROM Kernel Reference Manual: Libraries and Devices, 1986).
pub(crate) const CAMG_HAM: u32 = 0x800;
/// CAMG viewmode bit for Extra Half-Brite, `EXTRA_HALFBRITE` in the same
/// header.
pub(crate) const CAMG_EXTRA_HALFBRITE: u32 = 0x80;

/// Convert Amiga chunky pixel indices to RGBA8 in `rgba`, which is cleared
/// first so a caller converting frame after frame reuses one buffer.
///
/// The CAMG viewmode word chooses the display mode:
///
/// - **Hold-and-modify** (`HAM`), from the Amiga Hardware Reference Manual
///   (1989), "Hold-and-modify mode": planes 6 and 5 select what each pixel
///   does. `00` takes colour register 0–15 from planes 4–1; `01`, `10` and
///   `11` copy the pixel to the left and replace its blue, red or green with
///   the four bits from planes 4–1. With five planes, plane 6 reads as 0. The
///   manual treats the screen as "a modification of" `COLOR0`, so each line
///   starts from palette entry 0. A modified 4-bit gun `v` becomes the 8-bit
///   `v * 17`, the same scaling as `0xN` → `0xNN`. HAM needs five or six planes;
///   8-plane HAM (an AGA mode) is refused.
/// - **Extra Half-Brite** (`EXTRA_HALFBRITE`), from COMPUTE!'s *Inside Amiga
///   Graphics* (1986): the low five bits select register 0–31, and a set sixth
///   bit shifts that register's red, green and blue one place right. The CMAP
///   holds 8-bit guns, so each is halved as `c >> 1`.
/// - Otherwise each index names a CMAP entry directly.
///
/// An index with no CMAP entry is an error naming it, as everywhere else here.
pub(crate) fn amiga_rgba(
    pixels: &[u8],
    width: usize,
    n_planes: u8,
    palette: &[[u8; 3]],
    camg: u32,
    format: Format,
    rgba: &mut Vec<u8>,
) -> Result<(), Error> {
    // A CMAP short of the planes' index range is the file's own
    // inconsistency, and there is nothing here to fall back on: this
    // machine has no fixed table, and inventing one would be exactly
    // the palette constant this module must not contain. So it is an
    // error that names the index, not a pixel quietly painted black.
    let entry = |index: u8| {
        palette
            .get(usize::from(index))
            .copied()
            .ok_or_else(|| Error::Decode {
                format,
                what: format!(
                    "pixel index {index} has no CMAP entry; the file's palette holds {}",
                    palette.len()
                ),
            })
    };

    rgba.clear();
    rgba.reserve(pixels.len() * 4);

    if camg & CAMG_HAM != 0 {
        if !(5..=6).contains(&n_planes) {
            return Err(Error::Decode {
                format,
                what: format!(
                    "hold-and-modify with {n_planes} planes is not supported; HAM6 uses 5 or 6"
                ),
            });
        }
        for row in pixels.chunks(width.max(1)) {
            let mut colour = entry(0)?;
            for &pixel in row {
                let value = pixel & 0x0F;
                let gun = (value << 4) | value;
                match (pixel >> 4) & 0b11 {
                    0b00 => colour = entry(value)?,
                    0b01 => colour[2] = gun,
                    0b10 => colour[0] = gun,
                    _ => colour[1] = gun,
                }
                rgba.extend_from_slice(&[colour[0], colour[1], colour[2], 0xFF]);
            }
        }
        return Ok(());
    }

    let half_brite = camg & CAMG_EXTRA_HALFBRITE != 0;
    for &pixel in pixels {
        let colour = if half_brite && pixel & 0x20 != 0 {
            entry(pixel & 0x1F)?.map(|gun| gun >> 1)
        } else {
            entry(pixel)?
        };
        rgba.extend_from_slice(&[colour[0], colour[1], colour[2], 0xFF]);
    }
    Ok(())
}

/// The pixel aspect of the Amiga screen mode a CAMG viewmode word names.
///
/// The BMHD's own `xAspect`/`yAspect` are **not** used, for two reasons. They
/// are a display aspect (10:11 for lores PAL) rather than the mode-relative
/// shape every other format here reports, so mixing them in would put two
/// conventions in one field; and they are routinely written as zero, which is
/// not a ratio at all. The CAMG hires bit is the fact that actually decides the
/// pixel's shape.
///
/// PAL against NTSC is a question about how many lines are visible, not about
/// pixel shape — the spec gives the two the same aspect — and an ILBM states
/// its own height, so the choice below cannot change the answer.
///
/// Interlace fits twice as many lines into the same screen height, so each
/// pixel is half as tall. The spec has no interlaced modes to look up, so that
/// halving happens here.
pub(crate) fn amiga_pixel_aspect(camg: u32, format: Format) -> Result<(u32, u32), Error> {
    let (width, height) = amiga_mode(camg, format).map(pixel_aspect)?;
    Ok(if camg & CAMG_LACE == 0 {
        (width, height)
    } else if height % 2 == 0 {
        (width, height / 2)
    } else {
        (width * 2, height)
    })
}

fn amiga_mode(camg: u32, format: Format) -> Result<&'static ScreenMode, Error> {
    let machine = machine("commodore-amiga-ocs", format)?;
    let hires = camg & format198x_commodore_amiga_ilbm::CAMG_HIRES != 0;
    mode(
        machine,
        if hires { "hires-pal" } else { "lores-pal" },
        format,
    )
}
