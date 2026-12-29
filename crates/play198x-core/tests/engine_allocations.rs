//! Every `render` in this crate must allocate nothing.
//!
//! An engine that allocates inside an audio callback glitches on somebody
//! else's machine and never on yours, so this is measured rather than argued
//! from reading the code.
//!
//! Its own test binary on purpose. A counting global allocator is
//! binary-wide state, and cargo runs a binary's tests concurrently: sharing
//! one with the rest of the engine tests would count their allocations too
//! and turn an exact assertion into a flaky one.
//!
//! That is also why this binary holds **one** `#[test]`, measuring both
//! renderers in turn rather than one test each. Two `#[test]`s here would
//! run concurrently and count each other, which is the same failure from
//! the inside.
//!
//! The counter is thread-local as well as binary-local. Rust's test harness
//! has its own threads and may allocate while this test is running; a global
//! process counter occasionally charged that bookkeeping to render call 1 on
//! Linux. Tracking only the thread making the render call preserves the
//! contract — every allocation reachable from render is on that thread —
//! without measuring unrelated harness work.
#![allow(unsafe_code, clippy::unwrap_used)]

mod common;

use common::{Cell, SampleSpec, module, square};
use play198x_core::engine::Engine;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell as ThreadCell;

thread_local! {
    static TRACKING: ThreadCell<bool> = const { ThreadCell::new(false) };
    static ALLOCATIONS: ThreadCell<usize> = const { ThreadCell::new(0) };
}

fn record_allocation() {
    TRACKING.with(|tracking| {
        if tracking.get() {
            ALLOCATIONS.with(|allocations| allocations.set(allocations.get() + 1));
        }
    });
}

fn start_counting() {
    ALLOCATIONS.with(|allocations| allocations.set(0));
    TRACKING.with(|tracking| tracking.set(true));
}

fn stop_counting() -> usize {
    TRACKING.with(|tracking| tracking.set(false));
    ALLOCATIONS.with(ThreadCell::get)
}

/// The system allocator, plus a tally of every request that hands out memory.
struct Counting;

// SAFETY: every method forwards to `System` unchanged with the same layout and
// pointer it was given, and only adds a relaxed counter increment. The counter
// is not read by the allocator, so it cannot affect allocation behaviour.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Both renderers keep the contract, measured one at a time. Splitting
/// them into two `#[test]`s would let cargo run them at once against one
/// binary-wide counter — see the module doc.
#[test]
fn rendering_allocates_nothing() {
    // Prove the thread-local filter did not make the instrument blind before
    // trusting a zero from it. `black_box` keeps the allocation observable to
    // the optimiser; the value is deliberately non-zero-sized.
    start_counting();
    std::hint::black_box(vec![0u8; 64]);
    let instrument_allocations = stop_counting();
    assert_eq!(instrument_allocations, 1);

    engine_render_allocates_nothing();
    #[cfg(feature = "ay")]
    ay_render_allocates_nothing();
    #[cfg(feature = "sid")]
    sid_render_allocates_nothing();
    #[cfg(feature = "nsf")]
    nsf_render_allocates_nothing();
    #[cfg(feature = "gbs")]
    gbs_render_allocates_nothing();
    #[cfg(feature = "sap")]
    sap_render_allocates_nothing();
    #[cfg(feature = "spc")]
    spc_render_allocates_nothing();
    #[cfg(feature = "ym")]
    ym_render_allocates_nothing();
}

#[cfg(feature = "ym")]
fn ym_render_allocates_nothing() {
    use play198x_core::player::Player;
    use play198x_core::player::pump::FramePump;
    use play198x_core::player::ym::YmPlayer;

    // 70 frames a second, so that they differ in length. Each has a note, a
    // SID voice on it and a drum.
    let mut bytes = b"YM6!LeOnArD!".to_vec();
    bytes.extend([0, 0, 0, 2, 0, 0, 0, 4, 0, 1]);
    bytes.extend(2_000_000_u32.to_be_bytes());
    bytes.extend([0, 70, 0, 0, 0, 0, 0, 0]);
    bytes.extend([0, 0, 0, 4, 15, 0, 15, 0]);
    bytes.extend([0; 3]);
    let frame = [
        28, 0x11, 0, 0x60, 0, 0, 0xA0, 0x3E, 0xAF, 0, 0, 0, 0, 14, 48, 48,
    ];
    bytes.extend(frame.repeat(2));

    let mut pump = FramePump::new(YmPlayer::new(&bytes, 48_000).unwrap());
    let mut buf = vec![0f32; 48_000];
    for _ in 0..3 {
        start_counting();
        pump.render(&mut buf);
        pump.seek(700);
        assert_eq!(stop_counting(), 0, "a YM render must not allocate");
    }
    assert!(buf.iter().any(|sample| sample.abs() > 0.05));
}

#[cfg(feature = "spc")]
fn spc_render_allocates_nothing() {
    use play198x_core::player::Player;
    use play198x_core::player::pump::FramePump;
    use play198x_core::player::spc::SpcPlayer;

    // BRA to itself at $0200, while the first voice plays a square wave.
    let mut bytes = vec![0u8; 0x1_0200];
    bytes[..27].copy_from_slice(b"SNES-SPC700 Sound File Data");
    bytes[0x26] = 0x02;
    bytes[0x300..0x302].copy_from_slice(&[0x2f, 0xfe]);
    bytes[0x1100..0x1104].copy_from_slice(&[0x00, 0x11, 0x00, 0x11]);
    bytes[0x1200..0x1209].copy_from_slice(&[0xb3, 0x77, 0x77, 0x77, 0x77, 0x99, 0x99, 0x99, 0x99]);
    for (register, value) in [
        (0x00, 0x40),
        (0x03, 0x04),
        (0x07, 0x7f),
        (0x0c, 0x7f),
        (0x4c, 0x01),
        (0x5d, 0x10),
        (0x6c, 0x20),
    ] {
        bytes[0x1_0100 + register] = value;
    }

    let mut pump = FramePump::new(SpcPlayer::new(&bytes, 48_000).unwrap());
    let mut buf = vec![0f32; 48_000];
    for _ in 0..3 {
        start_counting();
        pump.render(&mut buf);
        assert_eq!(stop_counting(), 0, "an SPC render must not allocate");
    }
    assert!(buf.iter().any(|sample| sample.abs() > 0.02));
}

#[cfg(feature = "sap")]
fn sap_render_allocates_nothing() {
    use play198x_core::player::Player;
    use play198x_core::player::pump::FramePump;
    use play198x_core::player::sap::SapPlayer;

    // init: RTS. play: LDA #$A8; STA $D201; STA $D211; RTS.
    let mut bytes = b"SAP\r\nSTEREO\r\nTYPE B\r\nINIT 2000\r\nPLAYER 2001\r\n".to_vec();
    bytes.extend([0xff, 0xff, 0x00, 0x20, 0x09, 0x20]);
    bytes.extend([0x60, 0xa9, 0xa8, 0x8d, 0x01, 0xd2, 0x8d, 0x11, 0xd2, 0x60]);

    let mut pump = FramePump::new(SapPlayer::new(&bytes, 0, 48_000).unwrap());
    let mut buf = vec![0f32; 48_000];
    for _ in 0..3 {
        start_counting();
        pump.render(&mut buf);
        assert_eq!(stop_counting(), 0, "a SAP render must not allocate");
    }
    assert!(buf.iter().any(|sample| sample.abs() > 0.02));
}

#[cfg(feature = "gbs")]
fn gbs_render_allocates_nothing() {
    use play198x_core::player::Player;
    use play198x_core::player::gbs::GbsPlayer;
    use play198x_core::player::pump::FramePump;

    // init: RET. play: start a note on the first pulse, then RET.
    let mut bytes = vec![0u8; 0x70];
    bytes[..6].copy_from_slice(b"GBS\x01\x01\x01");
    bytes[6..14].copy_from_slice(&[0x00, 0x40, 0x00, 0x40, 0x01, 0x40, 0xfe, 0xff]);
    bytes.extend([0xc9, 0x3e, 0xf0, 0xe0, 0x12, 0x3e, 0x87, 0xe0, 0x14, 0xc9]);

    let mut pump = FramePump::new(GbsPlayer::new(&bytes, 0, 48_000).unwrap());
    let mut buf = vec![0f32; 48_000];
    for _ in 0..3 {
        start_counting();
        pump.render(&mut buf);
        assert_eq!(stop_counting(), 0, "a GBS render must not allocate");
    }
    assert!(buf.iter().any(|sample| sample.abs() > 0.02));
}

#[cfg(feature = "nsf")]
fn nsf_render_allocates_nothing() {
    use play198x_core::player::Player;
    use play198x_core::player::nsf::NsfPlayer;
    use play198x_core::player::pump::{FramePump, FrameSource};

    // init: RTS. play: hold a note on the first pulse, then RTS.
    let code = [
        0x60, 0xa9, 0xbf, 0x8d, 0x00, 0x40, 0xa9, 0xfd, 0x8d, 0x02, 0x40, 0xa9, 0x00, 0x8d, 0x03,
        0x40, 0x60,
    ];
    let mut bytes = vec![0u8; 0x80];
    bytes[..8].copy_from_slice(b"NESM\x1a\x01\x01\x01");
    bytes[8..14].copy_from_slice(&[0x00, 0x80, 0x00, 0x80, 0x01, 0x80]);
    // The longest wait between calls that the header can ask for.
    bytes[0x6e..0x70].copy_from_slice(&[0xff, 0xff]);
    bytes.extend_from_slice(&code);

    let mut pump = FramePump::new(NsfPlayer::new(&bytes, 0, 48_000).unwrap());
    let mut buf = vec![0f32; 48_000];
    for _ in 0..3 {
        start_counting();
        pump.render(&mut buf);
        assert_eq!(stop_counting(), 0, "an NSF render must not allocate");
    }
    assert!(pump.source().samples_per_frame() > 3_000);
    assert!(buf.iter().any(|sample| sample.abs() > 0.05));
}

#[cfg(feature = "sid")]
fn sid_render_allocates_nothing() {
    use play198x_core::player::Player;
    use play198x_core::player::pump::{FramePump, FrameSource};
    use play198x_core::player::sid::SidPlayer;

    // Callable PSID: init returns; play writes a saw voice then returns.
    let code = [
        0x60, // RTS
        0xa9, 0x00, 0x8d, 0x00, 0xd4, // frequency low
        0xa9, 0x10, 0x8d, 0x01, 0xd4, // frequency high
        0xa9, 0x21, 0x8d, 0x04, 0xd4, // saw + gate
        0xa9, 0xf0, 0x8d, 0x05, 0xd4, // attack/decay
        0xa9, 0xf0, 0x8d, 0x06, 0xd4, // sustain/release
        0xa9, 0x0f, 0x8d, 0x18, 0xd4, // volume
        0x60, // RTS
    ];
    let mut bytes = vec![0u8; 0x7c];
    bytes[0..4].copy_from_slice(b"PSID");
    bytes[4..6].copy_from_slice(&2u16.to_be_bytes());
    bytes[6..8].copy_from_slice(&0x7cu16.to_be_bytes());
    bytes[8..10].copy_from_slice(&0x1000u16.to_be_bytes());
    bytes[10..12].copy_from_slice(&0x1000u16.to_be_bytes());
    bytes[12..14].copy_from_slice(&0x1001u16.to_be_bytes());
    bytes[14..16].copy_from_slice(&1u16.to_be_bytes());
    bytes[16..18].copy_from_slice(&1u16.to_be_bytes());
    bytes.extend_from_slice(&code);

    // The slowest timer there is, so the longest frame, from the first render.
    let mut slow = bytes.clone();
    slow[0x15] = 1;
    slow[0x0b] = 0x20;
    slow.extend([
        0xa9, 0xff, 0x8d, 0x04, 0xdc, 0x8d, 0x05, 0xdc, 0x60, // $DC04/5 = $FFFF
    ]);
    let mut pump = FramePump::new(SidPlayer::new(&slow, 0, 48_000).unwrap());
    let mut buf = vec![0f32; 48_000];
    start_counting();
    pump.render(&mut buf);
    assert_eq!(stop_counting(), 0, "the pump and the slowest tune");
    assert!(pump.source().samples_per_frame() > 3_000);

    let mut player = SidPlayer::new(&bytes, 0, 44_100).unwrap();
    let mut buf = vec![0f32; 44_100 / 50 * 2];
    for call in 1..=3 {
        start_counting();
        player.frame().unwrap();
        let frames = player.render_frame(&mut buf);
        let allocations = stop_counting();
        assert_eq!(frames, 44_100 / 50);
        assert_eq!(
            allocations, 0,
            "sid render call {call} made {allocations} allocations; it must make none"
        );
    }
}

fn engine_render_allocates_nothing() {
    let source = module(
        &[SampleSpec {
            data: square(32, 1, 100),
            volume: 64,
            repeat_start_words: 0,
            repeat_length_words: 16,
        }],
        &[vec![Cell {
            row: 0,
            channel: 0,
            sample: 1,
            period: 428,
            ..Cell::default()
        }]],
        &[0],
        1,
    );
    let mut engine = Engine::new(source, 44_100);
    let mut buf = vec![0f32; 44_100 * 2];

    // The first call is measured too. Anything lazily built on first render is
    // exactly the bug this test is for: it would allocate once, on the audio
    // thread, in the worst possible place.
    let checkpoint = engine.seeker().at(1_000);
    for call in 1..=3 {
        start_counting();
        engine.jump(&checkpoint);
        let frames = engine.render(&mut buf);
        let allocations = stop_counting();
        assert_eq!(frames, 44_100);
        assert_eq!(
            allocations, 0,
            "render call {call} made {} allocations; it must make none",
            allocations
        );
    }
}

/// `AyPlayer` keeps the same contract as `Engine`, and for the same reason:
/// both end up in an audio callback. `AyPlayer::render` returns a frame
/// count and reuses a buffer sized once at construction rather than building
/// one per call — 50 allocations a second, on the audio thread, otherwise.
///
/// `frame()` is measured alongside it. It runs the CPU rather than the
/// mixer, but it runs in the same callback, so an allocation there costs
/// exactly as much.
#[cfg(feature = "ay")]
fn ay_render_allocates_nothing() {
    use play198x_core::player::ay::AyPlayer;

    // An init that returns immediately and an interrupt that programs one
    // AY channel, so the chip has real work to render rather than silence.
    let mut code = vec![0u8; 0x80];
    code[0x00] = 0xC9; // RET
    let mut at = 0x10;
    for (reg, val) in [(0u8, 0x00u8), (1, 0x01), (7, 0x3E), (8, 0x0F)] {
        code[at..at + 12].copy_from_slice(&[
            0x01, 0xFD, 0xFF, 0x3E, reg, 0xED, 0x79, 0x01, 0xFD, 0xBF, 0x3E, val,
        ]);
        code[at + 12] = 0xED;
        code[at + 13] = 0x79;
        at += 14;
    }
    code[at] = 0xC9; // RET

    let bytes = common::build_ay(0x8000, 0x8010, 0x8000, &code);
    let mut player = AyPlayer::new(&bytes, 0, 44_100).unwrap();
    let mut buf = vec![0f32; 44_100 / 50 * 2];

    // The first call is measured too: anything built lazily on first render
    // allocates once, on the audio thread, in the worst possible place.
    for call in 1..=3 {
        start_counting();
        player.frame();
        let frames = player.render_frame(&mut buf);
        let allocations = stop_counting();
        assert_eq!(frames, 44_100 / 50);
        assert_eq!(
            allocations, 0,
            "ay render call {call} made {} allocations; it must make none",
            allocations
        );
    }
}
