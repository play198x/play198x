//! The container shapes around the format seeds: plain bytes, ZIP archives
//! written by `zip`, one small LHA archive, and Amiga disk images written by the ADF
//! crate's volume builder. PowerPacked entries are crunched here, by hand,
//! from the PP20 bitstream the decruncher reads.

use std::io::Write as _;

use format198x_commodore_amiga_adf::{FileSystem, Volume};
use play198x_core::container::Container;

use crate::{Media, Seeds, item, noise};

/// Writes the `container`, `container-open` and `pipeline` seeds.
pub fn all(seeds: &mut Seeds, media: &Media) {
    let pick = |list: &[(String, Vec<u8>)], name: &str| -> Vec<u8> {
        list.iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("no seed named {name}"))
            .1
            .clone()
    };
    let module = pick(&media.modules, "every-effect");
    let screen = pick(&media.images, "scr-pattern");
    let ilbm = pick(&media.images, "ilbm-ham6");
    let anim = pick(&media.anims, "three-deltas");
    let ay = pick(&media.ays, "three-songs");
    let sid = pick(&media.sids, "psid-three-songs");
    let nsf = pick(&media.nsfs, "nsf-banked");
    let gbs = pick(&media.gbss, "gbs-banked");
    let sap = pick(&media.saps, "sap-called");
    let spc = pick(&media.spcs, "spc-timed");
    let koala = pick(&media.images, "koala");

    let mut items = vec![
        // Plain files, one per format.
        item("plain-module", module.clone()),
        item("plain-screen", screen.clone()),
        item("plain-anim", anim.clone()),
        item("plain-ay", ay.clone()),
        item("plain-sid", sid.clone()),
        item("plain-nsf", nsf.clone()),
        item("plain-gbs", gbs.clone()),
        item("plain-sap", sap.clone()),
        item("plain-spc", spc.clone()),
        item("plain-empty", Vec::new()),
        // PowerPacked: a literal run, and one with every kind of match.
        item("pp20-module", powerpack(&module)),
        item("pp20-matches", powerpack_with_matches()),
        // ZIP: stored and deflated, with directories, nesting and a crunched
        // entry; and an archive with nothing in it.
        item(
            "zip-stored",
            zip(
                zip::CompressionMethod::Stored,
                &[
                    ("tune.mod", &module),
                    ("screen.scr", &screen),
                    ("pic.iff", &ilbm),
                ],
            ),
        ),
        item(
            "zip-deflated",
            zip(
                zip::CompressionMethod::Deflated,
                &[
                    ("music/", &[]),
                    ("music/tune.ay", &ay),
                    ("music/tune.sid", &sid),
                    ("art/walk.anim", &anim),
                    ("art/pic.koa", &koala),
                    ("music/packed.mod", &powerpack(&module)),
                ],
            ),
        ),
        item("zip-empty", zip(zip::CompressionMethod::Stored, &[])),
        item("lha-packed", LHA.to_vec()),
        // ADF: both filesystems, files in the root and a directory down.
        item(
            "adf-ofs",
            adf(
                FileSystem::Ofs,
                &[
                    ("tune.mod", &module),
                    ("mods/packed.mod", &powerpack(&module)),
                    ("pics/screen.scr", &screen),
                ],
            ),
        ),
        item(
            "adf-ffs",
            adf(
                FileSystem::Ffs,
                &[
                    ("tunes/zx/tune.ay", &ay),
                    ("tunes/c64/tune.sid", &sid),
                    ("walk.anim", &anim),
                    ("pic.iff", &ilbm),
                ],
            ),
        ),
        item("adf-empty", adf(FileSystem::Ofs, &[])),
    ];
    // Eighty files across nine directories: hash chains and several
    // directory blocks to walk.
    items.push(item("adf-many-entries", {
        let names: Vec<String> = (0..80).map(|i| format!("d{}/f{i}", i % 9)).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        adf(FileSystem::Ffs, &files)
    }));

    // A file whose header claims more than the 16 MiB entry cap: listed, but
    // refused when read.
    items.push(item("adf-oversized-file", {
        let mut img = adf(FileSystem::Ofs, &[("big.mod", &module)]);
        let block = header_block(&img, "big.mod", ST_FILE);
        img[block * 512 + 324..][..4].copy_from_slice(&0x0100_0001u32.to_be_bytes());
        fix_checksum(&mut img, block);
        img
    }));
    // A directory whose every hash slot points back at itself, so walking the
    // tree never ends unless the walk is bounded.
    items.push(item("adf-cyclic-directory", {
        let mut img = adf(FileSystem::Ofs, &[("a/tune.mod", &module)]);
        let block = header_block(&img, "a", ST_USERDIR);
        for slot in 0..72 {
            img[block * 512 + 24 + slot * 4..][..4].copy_from_slice(&(block as u32).to_be_bytes());
        }
        fix_checksum(&mut img, block);
        img
    }));

    // Accepted means the container opens. Listing or reading may still
    // refuse it, as the last two seeds are built to make it.
    let accepted = |bytes: &[u8]| Container::from_bytes(bytes.to_vec(), "fuzz.bin").is_ok();
    seeds.target("container", accepted, &items);
    seeds.target("container-open", accepted, &items);
    seeds.target("pipeline", accepted, &items);
}

/// `Tunes/a.mod`, 114 bytes of text packed with `-lh5-` under a level 1 header.
const LHA: &[u8] = &[
    0x1E, 0x6A, 0x2D, 0x6C, 0x68, 0x35, 0x2D, 0x2E, 0x00, 0x00, 0x00, 0x72, 0x00, 0x00, 0x00, 0x5C,
    0x64, 0xC7, 0x16, 0x20, 0x01, 0x05, 0x61, 0x2E, 0x6D, 0x6F, 0x64, 0x09, 0x82, 0x41, 0x09, 0x00,
    0x02, 0x54, 0x75, 0x6E, 0x65, 0x73, 0xFF, 0x00, 0x00, 0x00, 0x17, 0x42, 0x6E, 0x6D, 0x4E, 0x28,
    0x33, 0x48, 0x68, 0x81, 0x57, 0xC0, 0x41, 0x1F, 0xCC, 0x6A, 0x86, 0xD4, 0x27, 0xDC, 0x00, 0x01,
    0x3B, 0x9A, 0xA8, 0x23, 0x3F, 0xE0, 0xD7, 0xBA, 0x94, 0x1C, 0x06, 0x36, 0x1B, 0x94,
];

/// Secondary types of an AmigaDOS header block (`T_HEADER`, type 2).
const ST_USERDIR: u32 = 2;
const ST_FILE: u32 = 0xFFFF_FFFD;

/// The header block of the file or directory `name`: type 2 at offset 0, the
/// secondary type in the last longword, and a BCPL name at offset 432.
fn header_block(img: &[u8], name: &str, secondary: u32) -> usize {
    let long = |b: &[u8], at: usize| u32::from_be_bytes(b[at..at + 4].try_into().expect("long"));
    (2..1760)
        .find(|&block| {
            let b = &img[block * 512..][..512];
            let len = usize::from(b[432]);
            long(b, 0) == 2 && long(b, 508) == secondary && &b[433..433 + len] == name.as_bytes()
        })
        .unwrap_or_else(|| panic!("no header block named {name}"))
}

/// Make a block's 128 longwords sum to zero again through the checksum at
/// offset 20.
fn fix_checksum(img: &mut [u8], block: usize) {
    let b = &mut img[block * 512..][..512];
    b[20..24].fill(0);
    let sum = b.chunks_exact(4).fold(0u32, |acc, w| {
        acc.wrapping_add(u32::from_be_bytes(w.try_into().expect("long")))
    });
    b[20..24].copy_from_slice(&0u32.wrapping_sub(sum).to_be_bytes());
}

fn zip(method: zip::CompressionMethod, files: &[(&str, &[u8])]) -> Vec<u8> {
    let options = zip::write::SimpleFileOptions::default().compression_method(method);
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        if name.ends_with('/') {
            writer.add_directory(*name, options).expect("zip dir");
        } else {
            writer.start_file(*name, options).expect("zip entry");
            writer.write_all(bytes).expect("zip write");
        }
    }
    writer.finish().expect("zip finish").into_inner()
}

fn adf(fs: FileSystem, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut volume = Volume::new("Seeds", fs);
    for (path, bytes) in files {
        volume.add_file(path, bytes).expect("adf file");
    }
    volume.build().expect("adf build")
}

/// PP20 bits are read from the end of the body backwards, low bit first, and
/// reassembled most significant first; this collects them in reading order.
#[derive(Default)]
struct Bits(Vec<bool>);

impl Bits {
    fn push(&mut self, value: u32, width: u32) {
        for i in (0..width).rev() {
            self.0.push((value >> i) & 1 == 1);
        }
    }

    /// A literal run: a clear bit, the length in 2-bit chunks (3 continues),
    /// then the bytes, last first because the output fills from its end.
    fn literals(&mut self, bytes: &[u8]) {
        self.push(0, 1);
        let mut left = bytes.len() as u32 - 1;
        while left >= 3 {
            self.push(3, 2);
            left -= 3;
        }
        self.push(left, 2);
        for byte in bytes.iter().rev() {
            self.push(u32::from(*byte), 8);
        }
    }

    /// The whole stream, with leading padding bits counted in the trailer.
    fn finish(self, len: usize) -> Vec<u8> {
        let skip = (8 - self.0.len() % 8) % 8;
        let mut all = vec![false; skip];
        all.extend(self.0);
        let count = all.len() / 8;
        let mut body = vec![0u8; count];
        for (i, bit) in all.iter().enumerate() {
            if *bit {
                body[count - 1 - i / 8] |= 1 << (i % 8);
            }
        }
        let mut out = format198x_commodore_amiga_powerpacker::MAGIC.to_vec();
        out.extend_from_slice(&[9, 10, 12, 13]); // offset widths per selector
        out.extend_from_slice(&body);
        out.extend_from_slice(&[(len >> 16) as u8, (len >> 8) as u8, len as u8, skip as u8]);
        out
    }
}

/// `plain` as one literal run.
fn powerpack(plain: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.literals(plain);
    bits.finish(plain.len())
}

/// A stream using each match selector: short matches at the table's widths,
/// and the long form with both its 7-bit and full-width offsets and a
/// continued length. Checked against the decruncher, which defines the output.
fn powerpack_with_matches() -> Vec<u8> {
    let seed = noise(16, 3);
    let mut bits = Bits::default();
    let mut len = 0;
    bits.literals(&seed);
    len += seed.len();
    // Selector 0: length 2, 9-bit offset.
    bits.push(0, 2);
    bits.push(3, 9);
    len += 2;
    // A clear bit for another literal run, then selector 1: length 3, 10 bits.
    bits.literals(&[0x55, 0xAA]);
    len += 2;
    bits.push(1, 2);
    bits.push(5, 10);
    len += 3;
    // A set bit for a match with no literals: selector 2, length 4, 12 bits.
    bits.push(1, 1);
    bits.push(2, 2);
    bits.push(1, 12);
    len += 4;
    // Selector 3 with a 7-bit offset and a length of 5 + 7 + 2.
    bits.push(1, 1);
    bits.push(3, 2);
    bits.push(0, 1);
    bits.push(9, 7);
    bits.push(7, 3);
    bits.push(2, 3);
    len += 5 + 7 + 2;
    // Selector 3 with the full 13-bit offset.
    bits.push(1, 1);
    bits.push(3, 2);
    bits.push(1, 1);
    bits.push(20, 13);
    bits.push(1, 3);
    len += 5 + 1;
    let packed = bits.finish(len);
    let plain = format198x_commodore_amiga_powerpacker::decrunch(&packed)
        .expect("the hand-built stream decrunches");
    assert_eq!(plain.len(), len);
    packed
}
