//! Runs the local TOSEC Amiga "Animations and Videos" collection through
//! the ANIM decoder (#58).
//!
//! Two tests share one walk of the collection:
//!
//! - **`survey_the_tosec_animation_disks`** measures the cohort. It began
//!   before any decoder existed (phase 1) and still reports the structural
//!   survey below, beside what [`Animation::open`] makes of each file.
//! - **`frames_match_ffmpeg`** decodes every file the decoder opens and
//!   compares every frame, pixel for pixel, with FFmpeg's `iff` demuxer and
//!   `iff_ilbm` decoder: an independent implementation nobody here wrote.
//!   Both are converted to RGBA and compared on red, green and blue, so
//!   FFmpeg's paletted, HAM and EHB output formats meet ours on equal terms.
//!   Alpha is reported separately: FFmpeg makes an ILBM's `masking = 2`
//!   transparent colour see-through, as for a brush, where a screen shows
//!   it as the opaque colour it is and `decode::Image` is always opaque.
//!
//! One difference from FFmpeg is known and modelled rather than excused by
//! name. FFmpeg computes an Extra Half-Brite file's half-bright colours once,
//! from the first CMAP, so they go stale when a later frame changes the
//! palette; the hardware halves the registers it holds, as this crate does.
//! In an EHB file a differing pixel is accepted only when, for one register
//! `i`, ours is half the current colour `i` and FFmpeg's is half the first
//! palette's colour `i`. Every other pixel must match, so a bug anywhere else
//! in those files still fails. `ffmpeg_keeps_stale_half_brite_colours` shows
//! FFmpeg's behaviour on a constructed file, and the full run asserts real
//! files exercise the model.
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
//!   cargo test --release -p play198x-core --test anim_corpus -- --ignored --nocapture --test-threads=1
//!
//! `PLAY198X_ANIM_CORPUS` overrides the collection's path;
//! `PLAY198X_ANIM_ONLY` keeps only archives whose names contain it; `FFMPEG`
//! names the FFmpeg binary. The FFmpeg test panics when FFmpeg is missing,
//! because a comparison that quietly skips looks the same as one that passed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::anim::{self, Verdict};
use play198x_core::anim::Animation;
use play198x_core::container::Container;

/// Where the collection is mounted on this machine.
const ARCHIVE: &str =
    "/Volumes/Data/Library/ROMs/TOSEC/Commodore/Amiga/Demos/Animations and Videos";

/// The disk the specification measured: three ANIM5 files that FFmpeg
/// decodes as 64, 36 and 21 frames.
const KNOWN_DISK: &str = "'copter Animation (19xx)(Taylor, Dave).zip";

/// CAMG `EXTRA_HALFBRITE` and `HAM` (`graphics/view.h`).
const CAMG_EXTRA_HALFBRITE: u32 = 0x80;
const CAMG_HAM: u32 = 0x800;

/// Whether a pixel that differs is FFmpeg's stale half-brite colour: for one
/// register `i`, ours is half the current colour and FFmpeg's half the
/// first palette's.
fn stale_half_brite(theirs: &[u8], ours: &[u8], first: &[[u8; 3]], current: &[[u8; 3]]) -> bool {
    let half = |c: [u8; 3]| c.map(|gun| gun >> 1);
    first
        .iter()
        .zip(current)
        .take(32)
        .any(|(&was, &now)| ours[..3] == half(now) && theirs[..3] == half(was))
}

/// A file whose every `ANHD` was written uninitialised — interleave 149,
/// bits `0x950a`, non-zero pad — which the spec reads as operation 5 store.
const UNINITIALISED: (&str, &str) = (
    "AGAtron Animation #01 (1989)(Richter, Tobias).zip",
    "anim/Lotus.anim",
);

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
    decoder: BTreeMap<String, usize>,
    decoder_opened: usize,
    known_disk_decoded: Vec<usize>,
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
            record_decoder(tally, archive, bytes);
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
    record_decoder(tally, archive, bytes);
    (true, accepted)
}

/// What [`Animation::open`] makes of the file, beside the survey's verdict.
fn record_decoder(tally: &mut Tally, archive: &str, bytes: &[u8]) {
    match Animation::open(bytes.to_vec()) {
        Ok(animation) => {
            tally.decoder_opened += 1;
            bump(&mut tally.decoder, "opened".to_owned());
            if archive == KNOWN_DISK {
                tally.known_disk_decoded.push(animation.info().frames);
            }
        }
        Err(err) => {
            let text = err.to_string();
            let reason = text.split_once(": ").map_or(text.as_str(), |(_, why)| why);
            let reason = reason
                .strip_prefix("delta frame ")
                .and_then(|rest| rest.split_once(": "))
                .map_or(reason, |(_, why)| why);
            bump(&mut tally.decoder, kind(reason));
        }
    }
}

/// Called with each file the walk reads; returns (is an ANIM, is accepted).
type Visit<'a> = dyn FnMut(&mut Tally, &str, &str, &[u8]) -> (bool, bool) + 'a;

fn survey_disk(tally: &mut Tally, archive: &str, disk: &Container, visit: &mut Visit<'_>) {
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
                let (found, accepted) = visit(tally, archive, &entry.path, &bytes);
                any |= found;
                any_accepted |= accepted;
            }
            Err(err) => bump(&mut tally.read_errors, kind(err)),
        }
    }
    tally.disks_with_anim += usize::from(any);
    tally.disks_with_accepted += usize::from(any_accepted);
}

fn survey_archive(tally: &mut Tally, path: &Path, visit: &mut Visit<'_>) {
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
                survey_disk(tally, &archive, &Container::Adf(bytes), visit);
            }
            Ok(Container::PlainBytes(name, bytes)) => {
                tally.files_read += 1;
                visit(tally, &archive, &name, &bytes);
            }
            Ok(other) => survey_disk(tally, &archive, &other, visit),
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

/// The collection's ZIPs, sorted, narrowed by `PLAY198X_ANIM_ONLY`.
fn archives() -> Vec<PathBuf> {
    let dir = std::env::var_os("PLAY198X_ANIM_CORPUS")
        .map_or_else(|| PathBuf::from(ARCHIVE), PathBuf::from);
    let only = std::env::var("PLAY198X_ANIM_ONLY").unwrap_or_default();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                && path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().contains(&only))
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no ZIPs in {}", dir.display());
    paths
}

#[test]
#[ignore = "needs the TOSEC collection mounted; run with --ignored --nocapture"]
fn survey_the_tosec_animation_disks() {
    let mut tally = Tally::default();
    for path in &archives() {
        tally.archives += 1;
        survey_archive(&mut tally, path, &mut survey_file);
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
    println!(
        "decoder opened {} of {} ANIM files",
        tally.decoder_opened, tally.anim_files
    );
    print_map("decoder outcome", &tally.decoder);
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
    tally.known_disk_decoded.sort_unstable();
    assert_eq!(
        tally.known_disk_decoded,
        [21, 36, 64],
        "the decoder opens all three"
    );
}

fn ffmpeg() -> PathBuf {
    let path = std::env::var_os("FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
    match Command::new(&path).arg("-version").output() {
        Ok(out) if out.status.success() => path,
        Ok(out) => panic!(
            "{} -version failed: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(err) => panic!(
            "cannot run {}: {err} (install ffmpeg or set FFMPEG)",
            path.display()
        ),
    }
}

/// How one file's frames compared.
#[derive(Debug, Default)]
struct Comparison {
    ours: usize,
    theirs: usize,
    matched: usize,
    /// The first differing frame and how many of its pixels differ in
    /// colour.
    first_mismatch: Option<(usize, usize)>,
    /// Pixels FFmpeg made transparent that match in colour, summed over
    /// frames.
    transparent: usize,
    /// Pixels that differ only as FFmpeg's stale half-brite colour, summed
    /// over frames.
    stale: usize,
}

/// Decode every frame of `bytes` with both decoders and compare them as they
/// stream, so neither animation is ever held whole. `None` when ours refuses.
fn compare(ffmpeg: &Path, bytes: &[u8], scratch: &Path) -> Option<Comparison> {
    let mut animation = Animation::open(bytes.to_vec()).ok()?;
    std::fs::write(scratch, bytes).unwrap();
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(scratch)
        .args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-fps_mode",
            "passthrough",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut frame = vec![0u8; animation.rgba().len()];
    let first_palette = animation.palette().to_vec();
    let camg = animation.info().camg;
    let half_brite = camg & CAMG_EXTRA_HALFBRITE != 0 && camg & CAMG_HAM == 0;
    let mut result = Comparison {
        ours: animation.info().frames,
        ..Comparison::default()
    };
    loop {
        if stdout.read_exact(&mut frame).is_err() {
            break;
        }
        if result.theirs > 0 && !animation.advance().unwrap() {
            result.theirs += 1;
            continue;
        }
        let mut differ = 0;
        for (theirs, ours) in frame
            .as_chunks::<4>()
            .0
            .iter()
            .zip(animation.rgba().as_chunks::<4>().0)
        {
            if theirs[..3] != ours[..3] {
                if half_brite && stale_half_brite(theirs, ours, &first_palette, animation.palette())
                {
                    result.stale += 1;
                } else {
                    differ += 1;
                }
            } else if theirs[3] != ours[3] {
                result.transparent += 1;
            }
        }
        if differ == 0 {
            result.matched += 1;
        } else if result.first_mismatch.is_none() {
            result.first_mismatch = Some((result.theirs, differ));
        }
        result.theirs += 1;
    }
    let _ = std::io::copy(&mut stdout, &mut std::io::sink());
    child.wait().unwrap();
    std::fs::remove_file(scratch).unwrap();
    Some(result)
}

#[derive(Default)]
struct Differential {
    compared: usize,
    frames: usize,
    identical: usize,
    mismatched: Vec<String>,
    transparent: Vec<String>,
    stale: Vec<String>,
    counts_differ: Vec<String>,
    named: BTreeMap<String, bool>,
}

#[test]
#[ignore = "needs the TOSEC collection and FFmpeg; run with --ignored --nocapture"]
fn frames_match_ffmpeg() {
    let ffmpeg = ffmpeg();
    let scratch = std::env::temp_dir().join(format!("play198x-anim-{}.anim", std::process::id()));
    let mut diff = Differential::default();
    let mut visit = |_: &mut Tally, archive: &str, entry: &str, bytes: &[u8]| {
        if !anim::is_anim(bytes) {
            return (false, false);
        }
        let Some(result) = compare(&ffmpeg, bytes, &scratch) else {
            return (true, false);
        };
        diff.compared += 1;
        diff.frames += result.ours;
        let identical =
            result.first_mismatch.is_none() && result.stale == 0 && result.ours == result.theirs;
        diff.identical += usize::from(identical);
        if let Some((frame, pixels)) = result.first_mismatch {
            diff.mismatched.push(format!(
                "{archive}\t{entry}\tframe {frame}: {pixels} pixels differ; {} of {} frames match",
                result.matched, result.theirs
            ));
        }
        if result.stale > 0 {
            diff.stale.push(format!(
                "{archive}\t{entry}\t{} pixels across all frames",
                result.stale
            ));
        }
        if result.transparent > 0 {
            diff.transparent.push(format!(
                "{archive}\t{entry}\t{} pixels across all frames",
                result.transparent
            ));
        }
        if result.ours != result.theirs {
            diff.counts_differ.push(format!(
                "{archive}\t{entry}\tours {} frames, FFmpeg {}",
                result.ours, result.theirs
            ));
        }
        if archive == KNOWN_DISK || (archive, entry) == UNINITIALISED {
            diff.named.insert(format!("{archive} / {entry}"), identical);
        }
        (true, true)
    };
    let mut tally = Tally::default();
    for path in &archives() {
        survey_archive(&mut tally, path, &mut visit);
    }

    println!("\n== FFmpeg differential");
    println!(
        "files compared {}, frames {}, identical in every frame {}",
        diff.compared, diff.frames, diff.identical
    );
    println!("pixel mismatches ({}):", diff.mismatched.len());
    for line in &diff.mismatched {
        println!("  {line}");
    }
    println!(
        "FFmpeg transparent, colour matches ({}):",
        diff.transparent.len()
    );
    for line in &diff.transparent {
        println!("  {line}");
    }
    println!(
        "FFmpeg's stale half-brite colour, all else matching ({}):",
        diff.stale.len()
    );
    for line in &diff.stale {
        println!("  {line}");
    }
    println!("frame counts differ ({}):", diff.counts_differ.len());
    for line in &diff.counts_differ {
        println!("  {line}");
    }
    println!("named files: {:?}", diff.named);

    assert!(diff.compared > 0, "nothing was compared");
    assert!(
        diff.mismatched.is_empty(),
        "differences from FFmpeg: {:#?}",
        diff.mismatched
    );
    assert!(
        diff.counts_differ.is_empty(),
        "frame counts differ: {:#?}",
        diff.counts_differ
    );
    if std::env::var_os("PLAY198X_ANIM_ONLY").is_none() {
        assert!(
            !diff.stale.is_empty(),
            "no real file exercised the half-brite palette-change model"
        );
        assert_eq!(
            diff.named.len(),
            4,
            "the three measured files and Lotus.anim: {:?}",
            diff.named
        );
    }
    assert!(
        diff.named.values().all(|&same| same),
        "a named file differs: {:?}",
        diff.named
    );
}

/// The controlled case behind the stale half-brite model: an Extra Half-Brite
/// animation whose second frame changes colour 1 and no pixels. Pixel 0 is
/// colour 1 at half brightness, pixel 1 is colour 1.
#[test]
#[ignore = "needs FFmpeg; run with --ignored --nocapture"]
fn ffmpeg_keeps_stale_half_brite_colours() {
    use common::anim::{DeltaFrame, delta};
    use format198x_commodore_amiga_ilbm::{self as ilbm, Compression, Ilbm};

    let old = [200, 100, 50];
    let new = [40, 80, 160];
    let mut palette = vec![[0, 0, 0]; 32];
    palette[1] = old;
    let first = Ilbm {
        width: 16,
        height: 1,
        n_planes: 6,
        palette,
        pixels: [vec![33, 1], vec![0; 14]].concat(),
        camg: 0x80,
        x_aspect: 10,
        y_aspect: 11,
    };
    let first = ilbm::encode(&first, Compression::None).unwrap();
    let mut cmap = vec![0u8; 32 * 3];
    cmap[3..6].copy_from_slice(&new);
    let mut recolour: DeltaFrame = delta(1, Vec::new());
    recolour.extra.push((*b"CMAP", cmap));
    let file = anim::anim(&first, &[recolour]);

    let mut ours = Animation::open(file.clone()).unwrap();
    ours.advance().unwrap();
    let half = |c: [u8; 3]| c.map(|g| g >> 1);
    assert_eq!(
        &ours.rgba()[0..3],
        half(new),
        "the hardware halves the colour it now holds"
    );
    assert_eq!(&ours.rgba()[4..7], new);

    let scratch = std::env::temp_dir().join(format!("play198x-ehb-{}.anim", std::process::id()));
    std::fs::write(&scratch, &file).unwrap();
    let out = Command::new(ffmpeg())
        .args(["-v", "error", "-i"])
        .arg(&scratch)
        .args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-fps_mode",
            "passthrough",
            "-",
        ])
        .output()
        .unwrap();
    std::fs::remove_file(&scratch).unwrap();
    let second = &out.stdout[16 * 4..];
    println!(
        "FFmpeg frame 1: pixel 0 {:?}, pixel 1 {:?}",
        &second[0..3],
        &second[4..7]
    );
    assert_eq!(&second[4..7], new, "FFmpeg applies the new colour");
    assert_eq!(
        &second[0..3],
        half(old),
        "FFmpeg's half-brite colour is the first palette's"
    );
}
