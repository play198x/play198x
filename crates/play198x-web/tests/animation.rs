//! The `Animation` boundary: metadata, frames, timing, restart, the end of
//! the stream, refusals, and memory across repeated open-and-drop cycles.
//!
//! The ANIM files are built here by hand — an uncompressed initial ILBM and
//! operation-5 deltas — so the test needs no encoder and commits no media.
//! The decoder's own correctness is `play198x-core`'s to prove; this checks
//! that it crosses the boundary intact.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use play198x_web::{Animation, decode_image, probe};
use wasm_bindgen_test::wasm_bindgen_test;

fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn form(kind: &[u8; 4], children: &[u8]) -> Vec<u8> {
    let mut payload = kind.to_vec();
    payload.extend_from_slice(children);
    chunk(b"FORM", &payload)
}

/// A one-plane, all-black initial frame with a black-and-white palette.
fn initial(width: u16, height: u16) -> Vec<u8> {
    let mut bmhd = Vec::new();
    bmhd.extend_from_slice(&width.to_be_bytes());
    bmhd.extend_from_slice(&height.to_be_bytes());
    bmhd.extend_from_slice(&[0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 10, 11]);
    bmhd.extend_from_slice(&width.to_be_bytes());
    bmhd.extend_from_slice(&height.to_be_bytes());
    let row_bytes = usize::from(width).div_ceil(16) * 2;
    let mut children = chunk(b"BMHD", &bmhd);
    children.extend_from_slice(&chunk(b"CMAP", &[0, 0, 0, 255, 255, 255]));
    children.extend_from_slice(&chunk(b"BODY", &vec![0; row_bytes * usize::from(height)]));
    form(b"ILBM", &children)
}

/// An operation-5 delta writing `value` into the top row of byte column 0,
/// held for the previous frame's `reltime`.
fn delta(reltime: u32, value: u8, columns: usize, cmap: Option<&[u8]>) -> Vec<u8> {
    let mut anhd = [0u8; 40];
    anhd[0] = 5;
    anhd[14..18].copy_from_slice(&reltime.to_be_bytes());
    let mut dlta = vec![0u8; 64];
    dlta[0..4].copy_from_slice(&64u32.to_be_bytes());
    dlta.extend_from_slice(&[1, 0, 1, value]);
    dlta.extend(std::iter::repeat_n(0, columns - 1));
    let mut children = chunk(b"ANHD", &anhd);
    if let Some(cmap) = cmap {
        children.extend_from_slice(&chunk(b"CMAP", cmap));
    }
    children.extend_from_slice(&chunk(b"DLTA", &dlta));
    form(b"ILBM", &children)
}

/// 16×2: frame 1 whitens the top-left byte, frame 2 builds on frame 0 again.
fn small(reltime: u32) -> Vec<u8> {
    let mut children = initial(16, 2);
    children.extend_from_slice(&delta(reltime, 0xFF, 2, None));
    children.extend_from_slice(&delta(reltime, 0x00, 2, None));
    form(b"ANIM", &children)
}

fn top_left(animation: &Animation) -> [u8; 4] {
    animation.rgba()[0..4].try_into().unwrap()
}

const BLACK: [u8; 4] = [0, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
/// A jiffy in milliseconds, a hair over so rounding never lands short.
const JIFFY_MS: f64 = 1000.0 / 60.0 + 1e-6;

#[wasm_bindgen_test]
fn an_anim_probes_by_name_and_is_not_a_picture() {
    let file = small(1);
    let probed = probe(&file).unwrap();
    assert_eq!(probed.format(), "anim");
    assert_eq!(probed.confidence(), "certain");
    let message = format!("{:?}", decode_image(&file, "anim").unwrap_err());
    assert!(
        message.contains("anim::Animation"),
        "points at the right type: {message}"
    );
}

/// The error an `Animation` refusal carries, as text.
fn refusal(bytes: Vec<u8>) -> String {
    match Animation::new(bytes) {
        Ok(_) => panic!("opened a file it should refuse"),
        Err(err) => format!("{err:?}"),
    }
}

#[wasm_bindgen_test]
fn metadata_crosses_whole() {
    let a = Animation::new(small(4)).unwrap();
    assert_eq!((a.width(), a.height(), a.frame_count()), (16, 2, 3));
    assert!(a.speed_set());
    assert_eq!(a.frame_index(), 0);
    assert!(!a.playing());
    assert!(!a.at_end());
    assert_eq!(a.frame_jiffies(), 4);
    assert_eq!(a.palette(), [0, 0, 0, 255, 255, 255]);
    let still = decode_image(&initial(16, 2), "ilbm").unwrap();
    assert_eq!(
        (a.pixel_aspect_w(), a.pixel_aspect_h()),
        (still.pixel_aspect_w(), still.pixel_aspect_h()),
        "the same pixel shape as the still frame"
    );
}

#[wasm_bindgen_test]
fn frames_advance_two_back_and_stop_at_the_end() {
    let mut a = Animation::new(small(1)).unwrap();
    assert_eq!(a.rgba_len(), 16 * 2 * 4);
    assert_eq!(top_left(&a), BLACK);
    assert!(a.advance().unwrap());
    assert_eq!(top_left(&a), WHITE);
    assert!(a.advance().unwrap());
    assert_eq!(top_left(&a), BLACK, "frame 2 builds on frame 0");
    assert!(a.at_end());
    assert!(!a.advance().unwrap());
    assert_eq!(a.frame_index(), 2);
}

#[wasm_bindgen_test]
fn the_frame_buffer_never_moves() {
    // A shell builds one view over wasm memory; the buffer it points at must
    // stay put across frames and restarts.
    let mut a = Animation::new(small(1)).unwrap();
    let ptr = a.rgba_ptr();
    a.advance().unwrap();
    assert_eq!(a.rgba_ptr(), ptr);
    a.advance().unwrap();
    a.restart().unwrap();
    assert_eq!(a.rgba_ptr(), ptr);
    assert_eq!(a.rgba_len(), 16 * 2 * 4);
}

#[wasm_bindgen_test]
fn tick_shows_frames_as_they_fall_due() {
    let mut a = Animation::new(small(2)).unwrap();
    assert!(!a.tick(10_000.0).unwrap(), "paused until told to play");
    a.set_playing(true);
    assert!(!a.tick(JIFFY_MS).unwrap());
    assert!(a.tick(JIFFY_MS).unwrap());
    assert_eq!(a.frame_index(), 1);
    assert!(a.tick(JIFFY_MS * 10.0).unwrap());
    assert!(a.at_end());
    assert!(!a.playing(), "playback stops on the last frame");
}

#[wasm_bindgen_test]
fn impossible_times_count_as_no_time() {
    let mut a = Animation::new(small(1)).unwrap();
    a.set_playing(true);
    for elapsed in [-5.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
        assert!(!a.tick(elapsed).unwrap(), "{elapsed}");
    }
    assert_eq!(a.frame_index(), 0);
}

#[wasm_bindgen_test]
fn a_forced_speed_replaces_the_files_own() {
    let mut a = Animation::new(small(0)).unwrap();
    assert!(!a.speed_set());
    assert_eq!(a.frame_jiffies(), 1);
    a.set_forced_jiffies(Some(3));
    assert_eq!(a.forced_jiffies(), Some(3));
    assert_eq!(a.frame_jiffies(), 3);
    a.set_forced_jiffies(Some(0));
    assert_eq!(a.forced_jiffies(), None, "0 goes back to the file's timing");
    a.set_forced_jiffies(Some(5));
    a.set_forced_jiffies(None);
    assert_eq!(a.forced_jiffies(), None);
}

#[wasm_bindgen_test]
fn restart_loops_back_with_the_first_palette() {
    let mut children = initial(16, 1);
    children.extend_from_slice(&delta(1, 0xFF, 2, Some(&[0, 0, 0, 0, 0, 255])));
    let mut a = Animation::new(form(b"ANIM", &children)).unwrap();
    a.set_playing(true);
    a.advance().unwrap();
    assert_eq!(top_left(&a), [0, 0, 255, 255]);
    assert!(a.at_end());
    a.restart().unwrap();
    assert_eq!(a.frame_index(), 0);
    assert_eq!(a.palette(), [0, 0, 0, 255, 255, 255]);
    assert!(a.playing(), "restart leaves playing as it was");
}

#[wasm_bindgen_test]
fn refusals_are_errors_not_panics() {
    let file = small(1);
    for len in [0, 4, 12, 40, file.len() - 1] {
        let message = refusal(file[..len].to_vec());
        assert!(
            message.contains("decoder rejected the bytes"),
            "prefix of {len}: {message}"
        );
    }
    assert!(refusal(initial(16, 2)).contains("not a FORM ANIM"));

    let mut other_operation = initial(16, 2);
    let mut op3 = delta(1, 0xFF, 2, None);
    let at = op3.windows(4).position(|w| w == b"ANHD").unwrap();
    op3[at + 8] = 3;
    other_operation.extend_from_slice(&op3);
    let message = refusal(form(b"ANIM", &other_operation));
    assert!(
        message.contains("operation 3"),
        "names the operation: {message}"
    );
}

#[wasm_bindgen_test]
fn the_input_limit_is_published_and_enforced() {
    assert_eq!(Animation::max_input_bytes(), 16 * 1024 * 1024);
    let mut huge = small(1);
    huge.resize(Animation::max_input_bytes() + 1, 0);
    assert!(refusal(huge).contains("16777216-byte limit"));
}

// Wasm memory pages exist only on wasm32; natively there is nothing to count.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test]
fn opening_and_dropping_again_and_again_does_not_grow_memory() {
    // 320×256, the commonest size in the TOSEC sweep: a working set of about
    // half a MiB, so a leak per cycle would show within a few cycles.
    let mut children = initial(320, 256);
    for value in 0..20u8 {
        children.extend_from_slice(&delta(1, value, 40, None));
    }
    let file = form(b"ANIM", &children);
    let cycle = |file: &[u8]| {
        let mut a = Animation::new(file.to_vec()).unwrap();
        a.set_playing(true);
        while a.advance().unwrap() {}
        a.restart().unwrap();
        let _ = a.rgba();
    };
    cycle(&file);
    let settled = core::arch::wasm32::memory_size(0);
    for _ in 0..50 {
        cycle(&file);
    }
    assert_eq!(
        core::arch::wasm32::memory_size(0),
        settled,
        "wasm memory grew across cycles"
    );
}
