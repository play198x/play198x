//! Compares this crate's HAM6 and Extra Half-Brite rendering with FFmpeg's
//! `iff_ilbm` decoder, an implementation nobody here wrote.
//!
//! `decode_images.rs` checks each rule against the Hardware Reference Manual
//! pixel by pixel. That cannot catch a shared misreading of the manual; an
//! independent decoder agreeing on every pixel of a busy image can.
//!
//! The images are built in code, so no media is committed. Each holds every
//! control code and every 4-bit value in a pseudo-random order, so a swapped
//! gun, a wrong line start or a wrong half-brite shift shows up as a mismatch.
//!
//! `#[ignore]`d because it shells out to the `ffmpeg` CLI (set `FFMPEG` to
//! use another binary). **When the tool is missing the test panics** rather
//! than returning, because a test that quietly returns looks the same as one
//! that passed.
//!
//! Run with:
//!   cargo test -p play198x-core --test ilbm_modes_ffmpeg -- --ignored --nocapture

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;

use format198x_commodore_amiga_ilbm::{self as ilbm, Compression, Ilbm};
use play198x_core::decode::image;
use play198x_core::probe::Format;

const CAMG_HAM: u32 = 0x800;
const CAMG_EXTRA_HALFBRITE: u32 = 0x80;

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

/// A deterministic image of `width × height` whose pixels cover every value
/// `n_planes` bits can hold, in an order a linear congruential generator picks.
fn busy(n_planes: u8, camg: u32, entries: u8) -> Ilbm {
    let (width, height) = (48u16, 24u16);
    let mask = (1u16 << n_planes) - 1;
    let mut state = 0x1234_5678u32;
    let pixels = (0..usize::from(width) * usize::from(height))
        .map(|i| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let value = if i < usize::from(mask) + 1 {
                i as u16
            } else {
                (state >> 16) as u16
            };
            (value & mask) as u8
        })
        .collect();
    Ilbm {
        width,
        height,
        n_planes,
        palette: (0..entries)
            .map(|i| [1 + i * 3, 255 - i * 3, 64 + i * 2])
            .collect(),
        pixels,
        camg,
        x_aspect: 10,
        y_aspect: 11,
    }
}

fn ffmpeg_rgba(bytes: &[u8], name: &str) -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("play198x-{name}-{}.iff", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let out = Command::new(ffmpeg())
        .args(["-v", "error", "-i"])
        .arg(&path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(
        out.status.success(),
        "ffmpeg failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn compare(name: &str, picture: &Ilbm) {
    let bytes = ilbm::encode(picture, Compression::ByteRun1).unwrap();
    let ours = image(&bytes, Format::Ilbm).unwrap().rgba;
    let theirs = ffmpeg_rgba(&bytes, name);
    assert_eq!(theirs.len(), ours.len(), "{name}: frame size");
    let width = usize::from(picture.width);
    let mismatches: Vec<(usize, usize, &[u8; 4], &[u8; 4])> = ours
        .as_chunks::<4>()
        .0
        .iter()
        .zip(theirs.as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| (i % width, i / width, a, b))
        .collect();
    println!(
        "{name}: {} pixels, {} differ",
        ours.len() / 4,
        mismatches.len()
    );
    assert!(
        mismatches.is_empty(),
        "{name}: first mismatches (x, y, ours, ffmpeg): {:?}",
        &mismatches[..mismatches.len().min(5)]
    );
}

#[test]
#[ignore = "needs the ffmpeg CLI; run with --ignored --nocapture"]
fn ham6_matches_ffmpeg() {
    compare("ham6", &busy(6, CAMG_HAM, 16));
}

#[test]
#[ignore = "needs the ffmpeg CLI; run with --ignored --nocapture"]
fn five_plane_ham_matches_ffmpeg() {
    compare("ham5", &busy(5, CAMG_HAM, 16));
}

#[test]
#[ignore = "needs the ffmpeg CLI; run with --ignored --nocapture"]
fn extra_half_brite_matches_ffmpeg() {
    compare("ehb", &busy(6, CAMG_EXTRA_HALFBRITE, 32));
}

#[test]
#[ignore = "needs the ffmpeg CLI; run with --ignored --nocapture"]
fn plain_indexed_still_matches_ffmpeg() {
    compare("indexed5", &busy(5, 0, 32));
}
