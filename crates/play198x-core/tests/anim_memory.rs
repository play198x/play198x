//! How much memory an ANIM takes, and that no file can make it take more.
//!
//! The spec bounds the working set: two planar frame buffers, one chunky
//! frame and one RGBA frame, and never the whole animation. This measures the
//! peak of live heap bytes while an animation opens and plays through, at an
//! ordinary 320×256 and at the [`MAX_PIXELS`] limit, and checks it against
//! that sum.
//!
//! It then mutates a small file at every offset — single bytes set to
//! boundary values, and 32-bit fields set to sizes and pointers at and past
//! the edges — and checks that every result is refused or plays, never
//! panics, and never peaks above the working set at the limit. A hostile
//! size field is exactly how an unbounded allocation would get in.
//!
//! Its own test binary with one `#[test]`, for the reason
//! `engine_allocations.rs` gives: the counting allocator is binary-wide, and
//! a second test would run concurrently and be counted too. Counting is also
//! per thread, so the harness's own allocations are not charged here.

#![allow(unsafe_code, clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use common::anim::{self, DeltaFrame, Op, delta, dlta};
use format198x_commodore_amiga_ilbm::{self as ilbm, Compression, Ilbm};
use play198x_core::anim::{Animation, MAX_PIXELS};

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
}

fn track(change: isize) {
    TRACKING.with(|tracking| {
        if tracking.get() {
            LIVE.with(|live| {
                let now = live.get() + change;
                live.set(now);
                PEAK.with(|peak| peak.set(peak.get().max(now)));
            });
        }
    });
}

/// Peak live bytes allocated on this thread while `f` runs, counting from
/// zero when it starts.
fn peak_during(f: impl FnOnce()) -> usize {
    LIVE.with(|live| live.set(0));
    PEAK.with(|peak| peak.set(0));
    TRACKING.with(|tracking| tracking.set(true));
    f();
    TRACKING.with(|tracking| tracking.set(false));
    usize::try_from(PEAK.with(Cell::get)).unwrap_or(0)
}

/// The system allocator, plus a running total of live bytes on this thread.
struct Tracking;

// SAFETY: every method forwards to `System` unchanged with the same layout and
// pointer it was given, and only adjusts a thread-local counter that the
// allocator never reads.
unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        track(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        track(layout.size() as isize);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        track(new_size as isize - layout.size() as isize);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        track(-(layout.size() as isize));
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Tracking = Tracking;

/// The working set the spec allows: two planar buffers, a chunky frame and
/// an RGBA frame, plus the one planar frame `restart` decodes before copying
/// it into the buffers.
fn working_set(width: usize, height: usize, n_planes: usize) -> usize {
    let planar = width.div_ceil(16) * 2 * height * n_planes;
    3 * planar + width * height + width * height * 4
}

/// Room for the frame list, the palette and small temporaries.
const SLACK: usize = 64 * 1024;

fn animation(width: u16, height: u16, n_planes: u8, deltas: usize) -> Vec<u8> {
    let entries = 1usize << n_planes;
    let first = Ilbm {
        width,
        height,
        n_planes,
        palette: (0..entries).map(|i| [i as u8, 0, 0]).collect(),
        pixels: (0..usize::from(width) * usize::from(height))
            .map(|i| (i % entries) as u8)
            .collect(),
        camg: 0,
        x_aspect: 10,
        y_aspect: 11,
    };
    let first = ilbm::encode(&first, Compression::ByteRun1).unwrap();
    let columns = usize::from(width).div_ceil(16) * 2;
    let frames: Vec<DeltaFrame> = (0..deltas)
        .map(|i| {
            let plane = vec![vec![Op::Same(2, i as u8)]; columns];
            delta(2, dlta(&vec![Some(plane); usize::from(n_planes)]))
        })
        .collect();
    anim::anim(&first, &frames)
}

fn play_through(file: Vec<u8>) {
    if let Ok(mut a) = Animation::open(file) {
        a.set_playing(true);
        while a.advance().unwrap_or(false) {}
        let _ = a.restart();
        let _ = a.tick(std::time::Duration::from_secs(3600));
    }
}

/// A small file with two planes, a palette change and three deltas: every
/// kind of field the mutations below have to reach.
fn fuzz_base() -> Vec<u8> {
    let first = Ilbm {
        width: 17,
        height: 3,
        n_planes: 2,
        palette: vec![[0, 0, 0], [255, 255, 255], [1, 1, 1], [2, 2, 2]],
        pixels: vec![1; 17 * 3],
        camg: 0,
        x_aspect: 10,
        y_aspect: 11,
    };
    let first = ilbm::encode(&first, Compression::ByteRun1).unwrap();
    let mut recolour = delta(
        3,
        dlta(&[
            None,
            Some(vec![
                vec![Op::Uniq(vec![1, 2, 3])],
                vec![],
                vec![Op::Skip(2)],
                vec![],
            ]),
        ]),
    );
    recolour.extra.push((*b"CMAP", vec![9; 6]));
    anim::anim(
        &first,
        &[
            delta(
                2,
                dlta(&[
                    Some(vec![
                        vec![Op::Same(2, 0xAA)],
                        vec![Op::Uniq(vec![1, 2])],
                        vec![Op::Skip(1)],
                        vec![],
                    ]),
                    None,
                ]),
            ),
            recolour,
            delta(0, Vec::new()),
        ],
    )
}

#[test]
fn the_working_set_is_bounded_and_no_file_can_grow_it() {
    let cases = [(320u16, 256u16, 5u8, 30usize), (1024, 1024, 8, 3)];
    for (width, height, n_planes, deltas) in cases {
        let file = animation(width, height, n_planes, deltas);
        let peak = peak_during(|| play_through(file));
        let allowed = working_set(width.into(), height.into(), n_planes.into());
        println!(
            "{width}x{height}x{n_planes}, {deltas} deltas: peak {peak} bytes ({:.2} MiB); working set {allowed}",
            peak as f64 / 1_048_576.0
        );
        assert!(
            peak >= allowed,
            "the measurement must see the frame buffers: {peak} < {allowed}"
        );
        assert!(
            peak <= allowed + SLACK,
            "{peak} bytes is more than the working set {allowed} allows"
        );
    }

    let limit = working_set(1024, 1024, 8) + SLACK;
    assert_eq!(1024 * 1024, MAX_PIXELS as usize);
    let base = fuzz_base();
    let mut opened = 0usize;
    let mut cases = 0usize;
    let mut worst = 0usize;
    for at in 0..base.len() {
        let mut variants: Vec<Vec<u8>> = [0x00u8, 0x01, 0x02, 0x7F, 0x80, 0xFE, 0xFF]
            .iter()
            .map(|&value| {
                let mut file = base.clone();
                file[at] = value;
                file
            })
            .collect();
        if at + 4 <= base.len() {
            let len = base.len() as u32;
            for value in [
                0,
                1,
                64,
                len - 1,
                len,
                len + 1,
                0x0001_0000,
                0x7FFF_FFFF,
                u32::MAX,
            ] {
                let mut file = base.clone();
                file[at..at + 4].copy_from_slice(&value.to_be_bytes());
                variants.push(file);
            }
        }
        for file in variants {
            cases += 1;
            opened += usize::from(Animation::open(file.clone()).is_ok());
            let peak = peak_during(|| play_through(file));
            worst = worst.max(peak);
            assert!(
                peak <= limit,
                "mutation at offset {at} peaked at {peak} bytes"
            );
        }
    }
    println!(
        "fuzz: {cases} mutations of a {}-byte file, {opened} opened, worst peak {worst} bytes",
        base.len()
    );
    assert!(
        opened > 0 && opened < cases,
        "the mutations must reach both outcomes"
    );
}
