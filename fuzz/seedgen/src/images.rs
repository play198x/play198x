//! Still images: Spectrum SCREEN$, Koala Painter, Art Studio and IFF ILBM,
//! built with the Format198x writers.

use format198x_commodore_amiga_ilbm as ilbm;
use format198x_commodore_c64_art_studio as art_studio;
use format198x_commodore_c64_koala as koala;
use format198x_sinclair_zx_spectrum_scr as scr;
use play198x_core::decode;
use play198x_core::probe::Format;

use crate::{Seeds, item, noise};

const IMAGE_FORMATS: [Format; 6] = [
    Format::Scr,
    Format::Koala,
    Format::ArtStudio,
    Format::Ilbm,
    Format::Degas,
    Format::Neochrome,
];

/// Writes the `image` seeds and returns them.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let mut items = Vec::new();

    // SCREEN$: any 6,912 bytes are one, so a written pattern and noise.
    let mut screen = scr::Screen::blank();
    for (i, byte) in screen.bitmap.iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(29);
    }
    for (i, attribute) in screen.attributes.iter_mut().enumerate() {
        *attribute = i as u8; // every ink, paper, BRIGHT and FLASH
    }
    items.push(item("scr-pattern", scr::encode(&screen).expect("scr")));
    items.push(item("scr-noise", noise(scr::FILE_LEN, 1)));

    // Koala: every colour in every slot.
    let mut picture = koala::Koala::blank();
    for (i, byte) in picture.bitmap.iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(53);
    }
    for (i, byte) in picture.screen_ram.iter_mut().enumerate() {
        *byte = i as u8;
    }
    for (i, byte) in picture.color_ram.iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(7);
    }
    picture.background = 0x0B;
    items.push(item("koala", koala::encode(&picture).expect("koala")));

    // Art Studio, at every length its decoder accepts: the trailing pad is
    // optional and may be cut anywhere.
    let mut picture = art_studio::ArtStudio::blank();
    for (i, byte) in picture.bitmap.iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(11);
    }
    for (i, byte) in picture.screen_ram.iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(17);
    }
    let full = art_studio::encode(&picture).expect("art studio");
    for len in art_studio::MIN_FILE_LEN..=art_studio::FILE_LEN {
        let mut bytes = full.clone();
        bytes.resize(len, 0);
        items.push(item(&format!("art-studio-{len}"), bytes));
    }

    // ILBM: every plane count, both compressions, an odd width, and the
    // display modes the RGBA conversion treats differently.
    for planes in 1..=8u8 {
        for (compression, tag) in [
            (ilbm::Compression::None, "raw"),
            (ilbm::Compression::ByteRun1, "byterun1"),
        ] {
            let bytes = encode_ilbm(13, 5, planes, 0, palette(planes), compression);
            items.push(item(&format!("ilbm-{planes}-planes-{tag}"), bytes));
        }
    }
    items.push(item(
        "ilbm-hires",
        encode_ilbm(
            32,
            4,
            2,
            ilbm::CAMG_HIRES | ilbm::CAMG_LACE,
            palette(2),
            ilbm::Compression::ByteRun1,
        ),
    ));
    items.push(item(
        "ilbm-ham6",
        encode_ilbm(16, 4, 6, 0x800, palette(4), ilbm::Compression::ByteRun1),
    ));
    items.push(item(
        "ilbm-ham5",
        encode_ilbm(16, 4, 5, 0x800, palette(4), ilbm::Compression::None),
    ));
    items.push(item(
        "ilbm-extra-half-brite",
        encode_ilbm(16, 4, 6, 0x80, palette(5), ilbm::Compression::ByteRun1),
    ));
    items.push(item("ilbm-masked", masked_ilbm()));

    // Atari ST. Nothing writes these, so they are laid out here.
    let screen = noise(32_000, 2);
    let words = |words: &[u16]| -> Vec<u8> { words.iter().flat_map(|w| w.to_be_bytes()).collect() };
    let colours: Vec<u16> = (0..16).map(|i| i * 0x111).collect();
    let cycles = [1, 0, 0, 0, 14, 1, 1, 1, 2, 1, 1, 1, 120, 0, 0, 0];
    for mode in 0..3 {
        let head = [words(&[mode]), words(&colours)].concat();
        let elite = [head.clone(), screen.clone(), words(&cycles)].concat();
        items.push(item(&format!("degas-{mode}"), elite[..32_034].to_vec()));
        items.push(item(&format!("degas-elite-{mode}"), elite));
        // Forty bytes alike, as many times as the mode has rows of them.
        let packed = [
            words(&[mode | 0x8000]),
            words(&colours),
            [217, 0x5A].repeat(800),
        ];
        let packed = [packed.concat(), words(&cycles)].concat();
        items.push(item(&format!("degas-packed-{mode}"), packed));
        let mut neo = [words(&[0, mode]), words(&colours)].concat();
        neo.resize(48, 0);
        neo.extend(words(&[0x801E, 0x80FB]));
        neo.resize(128, 0);
        neo.extend(&screen);
        items.push(item(&format!("neochrome-{mode}"), neo));
    }

    seeds.target(
        "image",
        |bytes| {
            IMAGE_FORMATS
                .iter()
                .any(|&format| decode::image(bytes, format).is_ok())
        },
        &items,
    );
    items
}

/// A grey ramp with one entry per index `planes` bits can name.
fn palette(planes: u8) -> Vec<[u8; 3]> {
    let count = 1usize << planes;
    (0..count)
        .map(|i| {
            let level = (i * 255 / (count - 1).max(1)) as u8;
            [level, level.wrapping_mul(3), 255 - level]
        })
        .collect()
}

/// An ILBM whose pixels use every index the palette has.
fn encode_ilbm(
    width: u16,
    height: u16,
    n_planes: u8,
    camg: u32,
    palette: Vec<[u8; 3]>,
    compression: ilbm::Compression,
) -> Vec<u8> {
    // HAM and Extra Half-Brite give the top planes' bits their own meaning,
    // so their pixels use every value the planes hold; otherwise every index
    // the palette has.
    let span = if camg & (0x800 | 0x80) != 0 {
        1 << n_planes
    } else {
        palette.len().min(1 << n_planes)
    };
    let pixels = (0..usize::from(width) * usize::from(height))
        .map(|i| ((i * 7) % span) as u8)
        .collect();
    let image = ilbm::Ilbm {
        width,
        height,
        n_planes,
        palette,
        pixels,
        camg,
        x_aspect: 10,
        y_aspect: 11,
    };
    ilbm::encode(&image, compression).expect("ilbm")
}

/// A one-plane ILBM with a mask plane (`masking = 1`) after each row, built by
/// hand from the EA IFF 85 BMHD layout: the writer does not produce masks.
fn masked_ilbm() -> Vec<u8> {
    let (width, height) = (16u16, 2u16);
    let mut bmhd = Vec::new();
    bmhd.extend_from_slice(&width.to_be_bytes());
    bmhd.extend_from_slice(&height.to_be_bytes());
    bmhd.extend_from_slice(&[0, 0, 0, 0]); // x, y
    bmhd.extend_from_slice(&[1, 1, 0, 0]); // planes, masking, compression, pad
    bmhd.extend_from_slice(&[0, 0, 10, 11]); // transparent colour, aspect
    bmhd.extend_from_slice(&width.to_be_bytes());
    bmhd.extend_from_slice(&height.to_be_bytes());
    let mut body = Vec::new();
    for row in 0..height {
        body.extend_from_slice(&[0xF0 ^ row as u8, 0x0F]); // the plane
        body.extend_from_slice(&[0xFF, 0xFF]); // its mask
    }
    let mut form = b"ILBM".to_vec();
    form.extend(chunk(b"BMHD", &bmhd));
    form.extend(chunk(b"CMAP", &[0, 0, 0, 255, 255, 255]));
    form.extend(chunk(b"BODY", &body));
    chunk(b"FORM", &form)
}

/// One IFF chunk, padded to an even length.
pub fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}
