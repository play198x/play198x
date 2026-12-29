//! Writes deterministic, synthetic seed inputs for the fuzz targets into
//! `fuzz/seeds/<target>/`. Every seed is built by a Format198x writer or by
//! hand from the format's published layout, never copied from real media, and
//! every seed is checked against the target's own reader: the run fails if one
//! is rejected.

mod anim;
mod ay;
mod containers;
mod gbs;
mod images;
mod modules;
mod nsf;
mod sap;
mod sid;
mod spc;
mod ym;

use std::fs;
use std::path::PathBuf;

/// Collects seeds for one target at a time and writes them out.
pub struct Seeds {
    root: PathBuf,
    pub total: usize,
    pub count: usize,
}

impl Seeds {
    /// Write `items` under `target`, requiring `reader` to accept every one.
    pub fn target<F>(&mut self, target: &str, reader: F, items: &[(String, Vec<u8>)])
    where
        F: Fn(&[u8]) -> bool,
    {
        let dir = self.root.join(target);
        fs::create_dir_all(&dir).expect("create seed dir");
        assert!(!items.is_empty(), "{target}: no seeds");
        for (name, bytes) in items {
            assert!(
                reader(bytes),
                "{target}/{name}: the reader rejected this seed"
            );
            let path = dir.join(name);
            assert!(!path.exists(), "{target}/{name}: two seeds share a name");
            fs::write(path, bytes).expect("write seed");
            self.total += bytes.len();
            self.count += 1;
        }
    }
}

/// The files every format-level target starts from: one list per format,
/// shared by the targets that read that format and by the containers.
pub struct Media {
    pub images: Vec<(String, Vec<u8>)>,
    pub modules: Vec<(String, Vec<u8>)>,
    pub anims: Vec<(String, Vec<u8>)>,
    pub ays: Vec<(String, Vec<u8>)>,
    pub sids: Vec<(String, Vec<u8>)>,
    pub nsfs: Vec<(String, Vec<u8>)>,
    pub gbss: Vec<(String, Vec<u8>)>,
    pub saps: Vec<(String, Vec<u8>)>,
    pub spcs: Vec<(String, Vec<u8>)>,
    pub yms: Vec<(String, Vec<u8>)>,
}

impl Media {
    /// Every file, of every format.
    pub fn all(&self) -> impl Iterator<Item = &(String, Vec<u8>)> {
        self.images
            .iter()
            .chain(&self.modules)
            .chain(&self.anims)
            .chain(&self.ays)
            .chain(&self.sids)
            .chain(&self.nsfs)
            .chain(&self.gbss)
            .chain(&self.saps)
            .chain(&self.spcs)
            .chain(&self.yms)
    }
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../seeds");
    let _ = fs::remove_dir_all(&root);
    let mut seeds = Seeds {
        root,
        total: 0,
        count: 0,
    };
    let media = Media {
        images: images::all(&mut seeds),
        modules: modules::all(&mut seeds),
        anims: anim::all(&mut seeds),
        ays: ay::all(&mut seeds),
        sids: sid::all(&mut seeds),
        nsfs: nsf::all(&mut seeds),
        gbss: gbs::all(&mut seeds),
        saps: sap::all(&mut seeds),
        spcs: spc::all(&mut seeds),
        yms: ym::all(&mut seeds),
    };
    probe(&mut seeds, &media);
    containers::all(&mut seeds, &media);
    println!("{} seeds, {} bytes", seeds.count, seeds.total);
}

/// `probe` starts from one file of every format, each identified, plus a file
/// at every exact length a length-only rule accepts.
fn probe(seeds: &mut Seeds, media: &Media) {
    let mut items: Vec<_> = media.all().cloned().collect();
    // The `.ay` rule needs only the magic and the header length.
    let mut ay = b"ZXAYEMUL".to_vec();
    ay.resize(play198x_core::probe::AY_MIN_LEN, 0);
    items.push(("ay-shortest-header".into(), ay));
    // And SID only the magic and a v1 header's length.
    for magic in [b"PSID", b"RSID"] {
        let mut sid = magic.to_vec();
        sid.resize(play198x_core::probe::SID_MIN_LEN, 0);
        items.push((
            format!("{}-shortest-header", String::from_utf8_lossy(magic)),
            sid,
        ));
    }
    let mut nsf = b"NESM\x1a".to_vec();
    nsf.resize(play198x_core::probe::NSF_MIN_LEN, 0);
    items.push(("nsf-shortest-header".into(), nsf));
    let mut gbs = b"GBS\x01".to_vec();
    gbs.resize(play198x_core::probe::GBS_MIN_LEN, 0);
    items.push(("gbs-shortest-header".into(), gbs));
    items.push((
        "sap-first-line".into(),
        play198x_core::probe::SAP_MAGIC.to_vec(),
    ));
    items.push((
        "spc-first-line".into(),
        play198x_core::probe::SPC_MAGIC.to_vec(),
    ));
    // An ANIM is named from its first twelve bytes.
    items.push(("anim-header-only".into(), b"FORM\0\0\0\x04ANIM".to_vec()));
    seeds.target(
        "probe",
        |bytes| play198x_core::probe::identify(bytes).is_some(),
        &items,
    );
}

/// Deterministic filler so seeds are reproducible and not all zeros.
pub fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// A named seed.
pub fn item(name: &str, bytes: Vec<u8>) -> (String, Vec<u8>) {
    (name.to_owned(), bytes)
}
