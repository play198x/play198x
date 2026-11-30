//! Surveys the local TOSEC Amiga "Animations and Videos" collection for
//! `FORM ANIM` files, to measure the cohort the ANIM specification accepts
//! before any decoder exists (#58, phase 1).
//!
//! Each TOSEC entry is a ZIP holding an ADF. Both open through this crate's
//! own container layer, so the sweep sees what a user dropping the same file
//! would: ZIP entries, then the disk's files, decrunched when PowerPacked.
//! Every file read is checked for the `FORM ANIM` magic and surveyed with
//! `common::anim`, whose classification `anim_survey.rs` tests.
//!
//! It reports per-file lines and aggregate counts: accepted, refused by
//! reason, corrupt by reason, and histograms of operation, geometry, plane
//! count, frame count and frame timing. Each file's delta shape — its
//! distinct operation, interleave and bits combinations, and whether the
//! `ANHD` pad bytes are non-zero — is tallied per file rather than per delta,
//! because writers that leave `ANHD` uninitialised fill interleave and bits
//! with junk that a per-delta histogram scatters across hundreds of values.
//! Archives the container layer cannot open (LhA, LZX, DMS and the like on a
//! disk) are counted by extension, so a gap in coverage is visible rather
//! than silent. Files the container lists but cannot read are counted under
//! read errors; format198x/format198x#106 explains most of them.
//!
//! `#[ignore]`d: it needs the Time Capsule mounted, which CI does not have,
//! and it reads media that is never committed to this repository.
//!
//! Run with:
//!   cargo test -p play198x-core --test anim_corpus -- --ignored --nocapture
//!
//! `PLAY198X_ANIM_CORPUS` overrides the collection's path.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::anim::{self, Verdict};
use play198x_core::container::Container;

/// Where the collection is mounted on this machine.
const ARCHIVE: &str =
    "/Volumes/Data/Library/ROMs/TOSEC/Commodore/Amiga/Demos/Animations and Videos";

/// The disk the specification measured: three ANIM5 files that FFmpeg
/// decodes as 64, 36 and 21 frames.
const KNOWN_DISK: &str = "'copter Animation (19xx)(Taylor, Dave).zip";

/// Archive formats a disk may hold that the container layer does not open.
const UNOPENED: &[&str] = &[
    "lha", "lzh", "lzx", "dms", "zip", "zoo", "arc", "pak", "run", "warp",
];

#[derive(Default)]
struct Tally {
    archives: usize,
    archive_errors: BTreeMap<String, usize>,
    disks: usize,
    disk_errors: BTreeMap<String, usize>,
    files_read: usize,
    read_errors: BTreeMap<String, usize>,
    unopened: BTreeMap<String, usize>,
    anim_files: usize,
    accepted: usize,
    refused: BTreeMap<String, usize>,
    corrupt: BTreeMap<String, usize>,
    disks_with_anim: usize,
    disks_with_accepted: usize,
    operation: BTreeMap<u8, usize>,
    shapes: BTreeMap<String, usize>,
    reltime_zero_files: usize,
    reltime_all_zero_files: usize,
    geometry: BTreeMap<String, usize>,
    planes: BTreeMap<u8, usize>,
    frames: BTreeMap<&'static str, usize>,
    reltime: BTreeMap<u32, usize>,
    palette_files: usize,
    delta_chunks: BTreeMap<String, usize>,
    accepted_deltas: usize,
    accepted_modes: BTreeMap<&'static str, usize>,
    known_disk: Vec<(String, usize)>,
}

fn bump<K: Ord>(map: &mut BTreeMap<K, usize>, key: K) {
    *map.entry(key).or_default() += 1;
}

/// An error message with its variable parts cut, so like groups with like.
fn kind(err: impl std::fmt::Display) -> String {
    let text = err.to_string();
    let cut = text.find(|c: char| c == '\'' || c == '"' || c.is_ascii_digit());
    text[..cut.unwrap_or(text.len())].trim().to_owned()
}

/// A file's delta shape: every distinct (operation, interleave class, bits
/// class, pad) combination among its deltas, joined. `junk` marks a bits
/// value too large to be a flag set, `pad` a non-zero pad byte.
fn shape(deltas: &[anim::DeltaInfo]) -> String {
    let mut parts = std::collections::BTreeSet::new();
    for delta in deltas {
        let interleave = match delta.interleave {
            0 => "il0".to_owned(),
            1 => "il1".to_owned(),
            2 => "il2".to_owned(),
            _ => "il?".to_owned(),
        };
        let bits = match delta.bits {
            0..=63 => format!("b{}", delta.bits),
            _ => "bjunk".to_owned(),
        };
        let pad = if delta.pad_nonzero { "/pad" } else { "" };
        parts.insert(format!("op{}/{interleave}/{bits}{pad}", delta.operation));
    }
    if parts.is_empty() {
        return "no deltas".to_owned();
    }
    parts.into_iter().collect::<Vec<_>>().join(" + ")
}

/// The display mode an accepted file needs, from CAMG (`graphics/view.h`
/// `HAM` 0x800, `EXTRA_HALFBRITE` 0x80) and, failing that, the plane count:
/// a 6-plane file without either bit was still shown as HAM or EHB by the
/// players of the day, depending on the program that wrote it.
fn display_mode(survey: &anim::Survey) -> &'static str {
    if survey.camg & 0x800 != 0 {
        "HAM (CAMG)"
    } else if survey.camg & 0x80 != 0 {
        "EHB (CAMG)"
    } else if survey.n_planes == 6 {
        "6 planes, no HAM/EHB bit"
    } else {
        "indexed"
    }
}

fn frame_bucket(frames: usize) -> &'static str {
    match frames {
        0..=1 => "1",
        2..=10 => "2-10",
        11..=50 => "11-50",
        51..=200 => "51-200",
        _ => "201+",
    }
}

fn survey_file(tally: &mut Tally, archive: &str, entry: &str, bytes: &[u8]) -> (bool, bool) {
    if !anim::is_anim(bytes) {
        return (false, false);
    }
    tally.anim_files += 1;
    let survey = match anim::survey(bytes) {
        Ok(survey) => survey,
        Err(why) => {
            println!("corrupt\t-\t-\t{archive}\t{entry}\t{why}");
            bump(&mut tally.corrupt, kind(why));
            return (true, false);
        }
    };
    let frames = survey.deltas.len() + 1;
    let geometry = format!("{}x{}", survey.width, survey.height);
    for delta in &survey.deltas {
        bump(&mut tally.operation, delta.operation);
        bump(&mut tally.reltime, delta.reltime);
    }
    bump(&mut tally.shapes, shape(&survey.deltas));
    let zeros = survey.deltas.iter().filter(|d| d.reltime == 0).count();
    tally.reltime_zero_files += usize::from(zeros > 0);
    tally.reltime_all_zero_files += usize::from(zeros > 0 && zeros == survey.deltas.len());
    for (id, count) in &survey.delta_chunks {
        *tally.delta_chunks.entry(id.clone()).or_default() += count;
    }
    bump(&mut tally.geometry, geometry.clone());
    bump(&mut tally.planes, survey.n_planes);
    bump(&mut tally.frames, frame_bucket(frames));
    tally.palette_files += usize::from(survey.palette_changes > 0);

    let verdict = survey.verdict();
    let accepted = verdict == Verdict::Accepted;
    let label = match &verdict {
        Verdict::Accepted => {
            tally.accepted += 1;
            tally.accepted_deltas += survey.deltas.len();
            bump(&mut tally.accepted_modes, display_mode(&survey));
            "accepted".to_owned()
        }
        Verdict::Refused(why) => {
            bump(&mut tally.refused, why.clone());
            format!("refused ({why})")
        }
    };
    println!(
        "{label}\t{frames}\t{geometry}x{}\t{archive}\t{entry}",
        survey.n_planes
    );
    if archive == KNOWN_DISK && accepted {
        tally.known_disk.push((entry.to_owned(), frames));
    }
    (true, accepted)
}

fn survey_disk(tally: &mut Tally, archive: &str, disk: &Container) {
    let entries = match disk.entries() {
        Ok(entries) => entries,
        Err(err) => {
            bump(&mut tally.disk_errors, kind(err));
            return;
        }
    };
    let (mut any, mut any_accepted) = (false, false);
    for entry in entries {
        if let Some(ext) = Path::new(&entry.path).extension().and_then(|e| e.to_str()) {
            let ext = ext.to_ascii_lowercase();
            if UNOPENED.contains(&ext.as_str()) {
                bump(&mut tally.unopened, ext);
            }
        }
        if entry.len < 12 {
            continue;
        }
        match disk.read(&entry.path) {
            Ok(bytes) => {
                tally.files_read += 1;
                let (found, accepted) = survey_file(tally, archive, &entry.path, &bytes);
                any |= found;
                any_accepted |= accepted;
            }
            Err(err) => bump(&mut tally.read_errors, kind(err)),
        }
    }
    tally.disks_with_anim += usize::from(any);
    tally.disks_with_accepted += usize::from(any_accepted);
}

fn survey_archive(tally: &mut Tally, path: &Path) {
    let archive = path.file_name().unwrap().to_string_lossy().into_owned();
    let zip = match Container::open(path) {
        Ok(zip) => zip,
        Err(err) => {
            bump(&mut tally.archive_errors, kind(err));
            return;
        }
    };
    let entries = match zip.entries() {
        Ok(entries) => entries,
        Err(err) => {
            bump(&mut tally.archive_errors, kind(err));
            return;
        }
    };
    for entry in entries {
        let bytes = match zip.read(&entry.path) {
            Ok(bytes) => bytes,
            Err(err) => {
                bump(&mut tally.archive_errors, kind(err));
                continue;
            }
        };
        match Container::from_bytes(bytes, &entry.path) {
            Ok(Container::Adf(bytes)) => {
                tally.disks += 1;
                survey_disk(tally, &archive, &Container::Adf(bytes));
            }
            Ok(Container::PlainBytes(name, bytes)) => {
                tally.files_read += 1;
                survey_file(tally, &archive, &name, &bytes);
            }
            Ok(other) => survey_disk(tally, &archive, &other),
            Err(err) => bump(&mut tally.disk_errors, kind(err)),
        }
    }
}

fn print_map<K: std::fmt::Debug>(title: &str, map: &BTreeMap<K, usize>) {
    println!("{title}:");
    for (key, count) in map {
        println!("  {key:?}: {count}");
    }
}

#[test]
#[ignore = "needs the TOSEC collection mounted; run with --ignored --nocapture"]
fn survey_the_tosec_animation_disks() {
    let dir = std::env::var_os("PLAY198X_ANIM_CORPUS")
        .map_or_else(|| PathBuf::from(ARCHIVE), PathBuf::from);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no ZIPs in {}", dir.display());

    let mut tally = Tally::default();
    for path in &paths {
        tally.archives += 1;
        survey_archive(&mut tally, path);
    }

    println!("\n== summary");
    println!(
        "archives {}, disks {}, files read {}",
        tally.archives, tally.disks, tally.files_read
    );
    println!(
        "ANIM files {}: accepted {}, refused {}, corrupt {}",
        tally.anim_files,
        tally.accepted,
        tally.refused.values().sum::<usize>(),
        tally.corrupt.values().sum::<usize>()
    );
    println!(
        "disks with any ANIM {}, with an accepted ANIM {}; accepted deltas {}; files with palette changes {}",
        tally.disks_with_anim,
        tally.disks_with_accepted,
        tally.accepted_deltas,
        tally.palette_files
    );
    print_map("accepted by display mode", &tally.accepted_modes);
    print_map("refused", &tally.refused);
    print_map("corrupt", &tally.corrupt);
    print_map("operation (per delta)", &tally.operation);
    print_map("delta shape (per file)", &tally.shapes);
    println!(
        "files with any reltime 0: {}; with every reltime 0: {}",
        tally.reltime_zero_files, tally.reltime_all_zero_files
    );
    print_map("reltime (per delta)", &tally.reltime);
    print_map("geometry (per file)", &tally.geometry);
    print_map("planes (per file)", &tally.planes);
    print_map("frames (per file)", &tally.frames);
    print_map("delta-frame chunks", &tally.delta_chunks);
    print_map("archive errors", &tally.archive_errors);
    print_map("disk errors", &tally.disk_errors);
    print_map("read errors", &tally.read_errors);
    print_map("unopened archives on disks", &tally.unopened);

    let mut known: Vec<usize> = tally.known_disk.iter().map(|(_, frames)| *frames).collect();
    known.sort_unstable();
    assert_eq!(
        known,
        [21, 36, 64],
        "the measured disk's three files: {:?}",
        tally.known_disk
    );
}
