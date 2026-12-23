//! The ANIM decoder against files built in code.
//!
//! Each fixture is small enough that the expected picture can be stated
//! pixel by pixel from the ANIM specification's operation-5 rules, rather
//! than computed by a second decoder. FFmpeg's agreement on real files is the
//! job of the differential sweep in phase 3 of #58.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::Write;
use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use common::anim::{self, Anhd, DeltaFrame, Op, delta, dlta};
use format198x_commodore_amiga_ilbm::{self as ilbm, Compression, Ilbm};
use play198x_core::anim::{Animation, DEFAULT_JIFFIES, MAX_PIXELS};
use play198x_core::container::Container;
use play198x_core::decode;
use play198x_core::probe::{self, Confidence, Format};

const BLACK: [u8; 3] = [0, 0, 0];
const WHITE: [u8; 3] = [255, 255, 255];
const JIFFY: Duration = Duration::from_nanos(16_666_667);

/// An initial frame: `width × height`, every pixel 0, with `palette`.
fn blank(width: u16, height: u16, n_planes: u8, palette: Vec<[u8; 3]>, camg: u32) -> Vec<u8> {
    let image = Ilbm {
        width,
        height,
        n_planes,
        palette,
        pixels: vec![0; usize::from(width) * usize::from(height)],
        camg,
        x_aspect: 10,
        y_aspect: 11,
    };
    ilbm::encode(&image, Compression::ByteRun1).unwrap()
}

/// A one-plane 16×4 black frame with a black-and-white palette.
fn mono() -> Vec<u8> {
    blank(16, 4, 1, vec![BLACK, WHITE], 0)
}

/// The colour of pixel (x, y) on screen.
fn at(animation: &Animation, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * animation.info().width + x) * 4) as usize;
    let rgba = animation.rgba();
    assert_eq!(rgba[i + 3], 0xFF);
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// Every pixel on screen, as 0 (black) or 1 (white), row by row.
fn mono_rows(animation: &Animation) -> Vec<String> {
    (0..animation.info().height)
        .map(|y| {
            (0..animation.info().width)
                .map(|x| {
                    if at(animation, x, y) == WHITE {
                        '1'
                    } else {
                        '0'
                    }
                })
                .collect()
        })
        .collect()
}

/// Plane 0 of a one-plane, two-column picture: `ops` in column 0, column 1
/// untouched.
fn column0(ops: Vec<Op>) -> Vec<u8> {
    dlta(&[Some(vec![ops, vec![]])])
}

fn open(file: Vec<u8>) -> Animation {
    Animation::open(file).unwrap()
}

fn refusal(file: Vec<u8>) -> String {
    match Animation::open(file) {
        Ok(_) => panic!("opened a file it should refuse"),
        Err(play198x_core::Error::Decode { format, what }) => {
            assert_eq!(format, Format::Anim);
            what
        }
        Err(other) => panic!("expected a Decode error, got {other:?}"),
    }
}

// --- Operation 5's three ops ---

#[test]
fn a_same_op_writes_one_value_down_the_column() {
    let mut a = open(anim::anim(
        &mono(),
        &[delta(1, column0(vec![Op::Same(2, 0xF0)]))],
    ));
    assert!(a.advance().unwrap());
    assert_eq!(
        mono_rows(&a),
        [
            "1111000000000000",
            "1111000000000000",
            "0000000000000000",
            "0000000000000000"
        ]
    );
}

#[test]
fn a_uniq_op_writes_its_bytes_one_row_each() {
    let mut a = open(anim::anim(
        &mono(),
        &[delta(1, column0(vec![Op::Uniq(vec![0x80, 0x40, 0x20])]))],
    ));
    a.advance().unwrap();
    assert_eq!(
        mono_rows(&a),
        [
            "1000000000000000",
            "0100000000000000",
            "0010000000000000",
            "0000000000000000"
        ]
    );
}

#[test]
fn a_skip_op_moves_down_without_writing() {
    let mut a = open(anim::anim(
        &mono(),
        &[delta(
            1,
            column0(vec![
                Op::Skip(1),
                Op::Uniq(vec![0x01]),
                Op::Skip(1),
                Op::Same(1, 0x81),
            ]),
        )],
    ));
    a.advance().unwrap();
    assert_eq!(
        mono_rows(&a),
        [
            "0000000000000000",
            "0000000100000000",
            "0000000000000000",
            "1000000100000000"
        ]
    );
}

#[test]
fn columns_run_left_to_right_one_byte_wide() {
    let both = dlta(&[Some(vec![vec![Op::Same(1, 0x0F)], vec![Op::Same(1, 0xF0)]])]);
    let mut a = open(anim::anim(&mono(), &[delta(1, both)]));
    a.advance().unwrap();
    assert_eq!(mono_rows(&a)[0], "0000111111110000");
}

#[test]
fn a_zero_plane_pointer_leaves_that_plane_alone() {
    // Two planes: 0 → black, 1 → red, 2 → green, 3 → white.
    let palette = vec![BLACK, [255, 0, 0], [0, 255, 0], WHITE];
    let first = blank(16, 1, 2, palette, 0);
    let set_both = dlta(&[
        Some(vec![vec![Op::Same(1, 0xFF)], vec![]]),
        Some(vec![vec![Op::Same(1, 0xFF)], vec![]]),
    ]);
    let clear_plane0 = dlta(&[Some(vec![vec![Op::Same(1, 0x00)], vec![]]), None]);
    // Frame 2 applies to frame 0's buffer, so it shows only plane 0 cleared
    // there; frame 3 applies to frame 1's, so plane 1 survives as green.
    let mut a = open(anim::anim(
        &first,
        &[
            delta(1, set_both),
            delta(1, dlta(&[None, None])),
            delta(1, clear_plane0),
        ],
    ));
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), WHITE);
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), BLACK);
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), [0, 255, 0]);
}

#[test]
fn the_word_padding_column_is_written_but_never_shown() {
    // 17 pixels wide: three bytes of picture and one of padding per row.
    let first = blank(17, 1, 1, vec![BLACK, WHITE], 0);
    let ops = dlta(&[Some(vec![
        vec![],
        vec![],
        vec![Op::Same(1, 0xFF)],
        vec![Op::Same(1, 0xFF)],
    ])]);
    let mut a = open(anim::anim(&first, &[delta(1, ops)]));
    a.advance().unwrap();
    assert_eq!(a.rgba().len(), 17 * 4);
    assert_eq!(at(&a, 16, 0), WHITE);
    assert_eq!(at(&a, 15, 0), BLACK);
}

// --- Two buffers, two frames back ---

#[test]
fn each_delta_applies_to_the_frame_two_back() {
    let left = column0(vec![Op::Same(1, 0x80)]);
    let right = dlta(&[Some(vec![vec![], vec![Op::Same(1, 0x01)]])]);
    let nothing = dlta(&[None]);
    let mut a = open(anim::anim(
        &mono(),
        &[delta(1, left), delta(1, right), delta(1, nothing)],
    ));
    assert_eq!(mono_rows(&a)[0], "0000000000000000");
    a.advance().unwrap();
    assert_eq!(mono_rows(&a)[0], "1000000000000000");
    a.advance().unwrap();
    assert_eq!(
        mono_rows(&a)[0],
        "0000000000000001",
        "frame 2 builds on frame 0"
    );
    a.advance().unwrap();
    assert_eq!(
        mono_rows(&a)[0],
        "1000000000000000",
        "frame 3 is frame 1 again"
    );
    assert!(a.at_end());
    assert!(!a.advance().unwrap(), "the stream stops on the last frame");
    assert_eq!(a.frame_index(), 3);
}

#[test]
fn restart_returns_to_the_first_frame_and_its_palette() {
    let mut recolour = delta(1, column0(vec![Op::Same(1, 0xFF)]));
    recolour
        .extra
        .push((*b"CMAP", [BLACK, [255, 0, 0]].concat()));
    let mut a = open(anim::anim(&mono(), &[recolour, delta(1, dlta(&[None]))]));
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), [255, 0, 0]);
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 1), BLACK);
    assert_eq!(a.palette()[1], [255, 0, 0], "a palette change persists");
    a.restart().unwrap();
    assert_eq!(a.frame_index(), 0);
    assert_eq!(a.palette()[1], WHITE);
    assert_eq!(mono_rows(&a)[0], "0000000000000000");
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), [255, 0, 0]);
}

#[test]
fn an_empty_dlta_changes_no_pixels_while_its_cmap_cycles_the_palette() {
    // How a palette-cycling animation on Commodore's own Desktop Video Master
    // disk is written: frame after frame of new CMAP and a zero-length DLTA.
    let mut a = open(anim::anim(
        &mono(),
        &[delta(1, column0(vec![Op::Same(1, 0xFF)])), {
            let mut cycle = delta(1, Vec::new());
            cycle.extra.push((*b"CMAP", [BLACK, [0, 0, 255]].concat()));
            cycle
        }],
    ));
    a.advance().unwrap();
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), BLACK, "frame 2 is frame 0 again, two back");
    assert_eq!(a.palette()[1], [0, 0, 255]);

    let mut partial = column0(vec![]);
    partial.truncate(3);
    assert!(refusal(anim::anim(&mono(), &[delta(1, partial)])).contains("too short"));
}

#[test]
fn a_short_cmap_changes_only_the_entries_it_carries() {
    let palette = vec![BLACK, WHITE, [1, 2, 3], [4, 5, 6]];
    let first = blank(16, 1, 2, palette, 0);
    let mut change = delta(1, dlta(&[None, None]));
    change
        .extra
        .push((*b"CMAP", [[9, 9, 9], [8, 8, 8]].concat()));
    let mut a = open(anim::anim(&first, &[change]));
    a.advance().unwrap();
    assert_eq!(a.palette(), [[9, 9, 9], [8, 8, 8], [1, 2, 3], [4, 5, 6]]);
}

// --- Timing ---

#[test]
fn show_goes_to_any_frame_as_if_played_there() {
    let deltas: Vec<_> = (0..6u8)
        .map(|n| DeltaFrame {
            extra: vec![(*b"CMAP", vec![n, 0, 0, 255, n, 0])],
            ..delta(1, column0(vec![Op::Skip(n % 3 + 1), Op::Same(1, 1 << n)]))
        })
        .collect();
    let file = anim::anim(&mono(), &deltas);
    let mut played = open(file.clone());
    let mut frames = vec![played.rgba().to_vec()];
    while played.advance().unwrap() {
        frames.push(played.rgba().to_vec());
    }
    assert_eq!(frames.len(), 7);
    let mut shown = open(file);
    for frame in [5, 2, 3, 3, 6, 0, 1, 99] {
        shown.show(frame).unwrap();
        let frame = frame.min(6);
        assert_eq!(shown.frame_index(), frame);
        assert!(shown.rgba() == frames[frame], "frame {frame}");
    }
    assert!(!shown.is_playing());
}

#[test]
fn looping_holds_the_last_frame_then_starts_again() {
    let file = anim::anim(
        &mono(),
        &[DeltaFrame::unchanged(6), DeltaFrame::unchanged(12)],
    );
    let mut animation = open(file);
    animation.set_looping(true);
    animation.set_playing(true);
    // Held for 6, 12 and 12 jiffies, so 0.5 s all round.
    let mut seen = Vec::new();
    for _ in 0..11 {
        seen.push(animation.frame_index());
        animation.tick(Duration::from_millis(100)).unwrap();
    }
    assert_eq!(seen, [0, 1, 1, 2, 2, 0, 1, 1, 2, 2, 0]);
    assert!(animation.is_playing());

    let mut still = open(anim::anim(&mono(), &[]));
    still.set_looping(true);
    still.set_playing(true);
    assert!(!still.tick(Duration::from_secs(9)).unwrap());
    assert!(!still.is_playing(), "one frame has nothing to loop");
}

#[test]
fn each_frame_is_held_for_the_next_frames_reltime() {
    let a = open(anim::anim(
        &mono(),
        &[delta(4, dlta(&[None])), delta(2, dlta(&[None]))],
    ));
    assert!(a.info().speed_set);
    assert_eq!(a.frame_jiffies(), 4);
    let mut a = a;
    a.advance().unwrap();
    assert_eq!(a.frame_jiffies(), 2);
    a.advance().unwrap();
    assert_eq!(
        a.frame_jiffies(),
        2,
        "the last frame keeps the final interval"
    );
}

#[test]
fn tick_shows_frames_as_they_fall_due_and_stops_at_the_end() {
    let mut a = open(anim::anim(
        &mono(),
        &[delta(4, dlta(&[None])), delta(2, dlta(&[None]))],
    ));
    assert!(!a.is_playing(), "an animation opens paused");
    assert!(!a.tick(JIFFY * 100).unwrap());
    assert_eq!(a.frame_index(), 0);

    a.set_playing(true);
    assert!(!a.tick(JIFFY * 3).unwrap());
    assert!(a.tick(JIFFY).unwrap());
    assert_eq!(a.frame_index(), 1);
    assert!(!a.tick(JIFFY).unwrap());
    assert!(a.tick(JIFFY).unwrap());
    assert_eq!(a.frame_index(), 2);
    assert!(!a.is_playing(), "playback stops on the last frame");
}

#[test]
fn one_long_tick_catches_up_every_frame_due() {
    let deltas: Vec<DeltaFrame> = (0..5).map(|_| delta(2, dlta(&[None]))).collect();
    let mut a = open(anim::anim(&mono(), &deltas));
    a.set_playing(true);
    assert!(a.tick(JIFFY * 7).unwrap());
    assert_eq!(a.frame_index(), 3);
}

#[test]
fn sixty_jiffy_ticks_add_up_exactly_to_one_second() {
    // A jiffy is not a whole number of nanoseconds; time must not drift.
    let deltas: Vec<DeltaFrame> = (0..2).map(|_| delta(60, dlta(&[None]))).collect();
    let mut a = open(anim::anim(&mono(), &deltas));
    a.set_playing(true);
    for _ in 0..999 {
        a.tick(Duration::from_millis(1)).unwrap();
    }
    assert_eq!(a.frame_index(), 0);
    a.tick(Duration::from_millis(1)).unwrap();
    assert_eq!(a.frame_index(), 1);
}

#[test]
fn reltime_zero_everywhere_means_the_file_sets_no_speed() {
    let mut a = open(anim::anim(
        &mono(),
        &[delta(0, dlta(&[None])), delta(0, dlta(&[None]))],
    ));
    assert!(!a.info().speed_set);
    assert_eq!(a.frame_jiffies(), DEFAULT_JIFFIES);
    a.set_forced_jiffies(NonZeroU32::new(3));
    assert_eq!(a.frame_jiffies(), 3);
    a.set_playing(true);
    assert!(!a.tick(JIFFY * 2).unwrap());
    assert!(a.tick(JIFFY).unwrap());
    a.set_forced_jiffies(None);
    assert_eq!(a.frame_jiffies(), DEFAULT_JIFFIES);
}

/// Three frames as Deluxe Paint writes them: every `reltime` is 1, and `dpan`
/// says what it likes.
fn deluxe_paint(dpan: &[u8]) -> Animation {
    let mut initial = mono();
    initial.extend(anim::chunk(b"DPAN", dpan));
    let size = u32::try_from(initial.len() - 8).unwrap();
    initial[4..8].copy_from_slice(&size.to_be_bytes());
    let deltas = [delta(1, dlta(&[None])), delta(1, dlta(&[None]))];
    open(anim::anim(&initial, &deltas))
}

#[test]
fn deluxe_paints_rate_replaces_its_reltimes() {
    // Version 3, two frames, 25 a second: not a whole number of jiffies.
    let mut a = deluxe_paint(&[0, 3, 0, 2, 25, 0, 0, 0]);
    assert!(a.info().speed_set);
    assert_eq!(a.rate().map(NonZeroU8::get), Some(25));
    assert_eq!(a.frame_jiffies(), 2);
    a.set_playing(true);
    assert!(!a.tick(Duration::from_millis(39)).unwrap());
    assert!(a.tick(Duration::from_millis(1)).unwrap());
    a.set_forced_jiffies(NonZeroU32::new(6));
    assert!(!a.tick(Duration::from_millis(99)).unwrap(), "forced wins");
    assert!(a.tick(Duration::from_millis(1)).unwrap());
}

#[test]
fn deluxe_paint_without_a_rate_sets_no_speed() {
    for dpan in [&[0, 3, 0, 2, 0, 0, 0, 0][..], &[0, 3], &[]] {
        let a = deluxe_paint(dpan);
        assert!(!a.info().speed_set, "{dpan:?}");
        assert_eq!((a.rate(), a.frame_jiffies()), (None, DEFAULT_JIFFIES));
    }
}

#[test]
fn one_zero_among_set_reltimes_still_sets_the_speed() {
    let a = open(anim::anim(
        &mono(),
        &[delta(0, dlta(&[None])), delta(5, dlta(&[None]))],
    ));
    assert!(a.info().speed_set);
    assert_eq!(a.frame_jiffies(), 1);
}

// --- The uninitialised-header rule ---

fn junk_header(pad_junk: bool) -> Vec<u8> {
    let frame = DeltaFrame {
        anhd: Anhd {
            interleave: 149,
            bits: 0x950A,
            pad_junk,
            ..Anhd::op5(1)
        },
        extra: Vec::new(),
        dlta: Some(column0(vec![Op::Same(1, 0xFF)])),
    };
    anim::anim(&mono(), &[frame])
}

#[test]
fn junk_interleave_and_bits_beside_junk_pad_bytes_decode_as_store() {
    let mut a = open(junk_header(true));
    a.advance().unwrap();
    assert_eq!(mono_rows(&a)[0], "1111111100000000");
}

#[test]
fn the_same_fields_with_clean_pad_bytes_are_refused() {
    let what = refusal(junk_header(false));
    assert!(what.contains("interleave 149"), "{what}");
}

// --- Display modes go through the shared conversion ---

#[test]
fn a_ham6_animation_holds_and_modifies_across_deltas() {
    let palette: Vec<[u8; 3]> = (0..16u8).map(|i| [i * 16, 0, 0]).collect();
    let first = blank(16, 1, 6, palette, 0x800);
    // Pixel 1 gets control 01 (planes 5,6 = 1,0): modify blue to 0xF.
    let blue = dlta(&[
        Some(vec![vec![Op::Same(1, 0x40)], vec![]]),
        Some(vec![vec![Op::Same(1, 0x40)], vec![]]),
        Some(vec![vec![Op::Same(1, 0x40)], vec![]]),
        Some(vec![vec![Op::Same(1, 0x40)], vec![]]),
        Some(vec![vec![Op::Same(1, 0x40)], vec![]]),
        None,
    ]);
    let mut a = open(anim::anim(&first, &[delta(1, blue)]));
    assert_eq!(at(&a, 1, 0), [0, 0, 0]);
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), [0, 0, 0]);
    assert_eq!(at(&a, 1, 0), [0, 0, 0xFF]);
    assert_eq!(at(&a, 2, 0), [0, 0, 0]);
}

#[test]
fn an_ehb_animation_halves_through_the_shared_conversion() {
    let palette: Vec<[u8; 3]> = (0..32u8).map(|i| [i * 8, 200, 100]).collect();
    let first = blank(16, 1, 6, palette, 0x80);
    let half_of_zero = dlta(&[
        None,
        None,
        None,
        None,
        None,
        Some(vec![vec![Op::Same(1, 0x80)], vec![]]),
    ]);
    let mut a = open(anim::anim(&first, &[delta(1, half_of_zero)]));
    a.advance().unwrap();
    assert_eq!(at(&a, 0, 0), [0, 100, 50]);
    assert_eq!(at(&a, 1, 0), [0, 200, 100]);
}

#[test]
fn ham8_is_refused_when_opened() {
    let first = blank(16, 1, 8, vec![BLACK; 64], 0x800);
    let what = refusal(anim::anim(&first, &[]));
    assert!(what.contains("8 planes"), "{what}");
}

// --- Everything outside the cohort is refused by name ---

fn refused_frame(frame: DeltaFrame) -> String {
    refusal(anim::anim(&mono(), &[delta(1, dlta(&[None])), frame]))
}

#[test]
fn other_operations_are_refused_by_number() {
    for operation in [0, 1, 2, 3, 4, 6, 7, 8, 74] {
        let mut frame = delta(1, dlta(&[None]));
        frame.anhd.operation = operation;
        let what = refused_frame(frame);
        assert!(what.contains(&format!("operation {operation}")), "{what}");
        assert!(what.contains("delta frame 2"), "{what}");
    }
}

#[test]
fn a_clean_non_default_interleave_or_bits_is_refused() {
    let mut frame = delta(1, dlta(&[None]));
    frame.anhd.interleave = 1;
    assert!(refused_frame(frame).contains("interleave 1"));
    let mut frame = delta(1, dlta(&[None]));
    frame.anhd.bits = 2;
    assert!(refused_frame(frame).contains("bits 0x2"));
}

#[test]
fn a_geometry_or_mode_change_is_refused() {
    let mut bmhd = vec![0u8; 20];
    bmhd[0..2].copy_from_slice(&32u16.to_be_bytes());
    bmhd[2..4].copy_from_slice(&4u16.to_be_bytes());
    bmhd[8] = 1;
    let mut frame = delta(1, dlta(&[None]));
    frame.extra.push((*b"BMHD", bmhd));
    assert!(refused_frame(frame).contains("geometry"));

    let mut frame = delta(1, dlta(&[None]));
    frame
        .extra
        .push((*b"CAMG", 0x8000u32.to_be_bytes().to_vec()));
    assert!(refused_frame(frame).contains("display mode"));
}

#[test]
fn a_repeated_identical_header_is_not_a_change() {
    let first = mono();
    let at = first.windows(4).position(|w| w == b"BMHD").unwrap();
    let mut frame = delta(1, dlta(&[None]));
    frame
        .extra
        .push((*b"BMHD", first[at + 8..at + 28].to_vec()));
    frame.extra.push((*b"CAMG", vec![0; 4]));
    open(anim::anim(&first, &[frame]));
}

#[test]
fn embedded_audio_is_refused() {
    let mut frame = delta(1, dlta(&[None]));
    frame.extra.push((*b"SBDY", vec![0; 8]));
    assert!(refused_frame(frame).contains("audio"));

    let mut children = mono();
    children.extend_from_slice(&anim::form(b"8SVX", &anim::chunk(b"VHDR", &[0; 20])));
    assert!(refusal(anim::form(b"ANIM", &children)).contains("8SVX"));

    let mut children = mono();
    children.extend_from_slice(&anim::chunk(b"SBDY", &[0; 8]));
    assert!(refusal(anim::form(b"ANIM", &children)).contains("SBDY"));
}

#[test]
fn a_nested_form_that_is_not_ilbm_is_refused() {
    let mut children = mono();
    children.extend_from_slice(&anim::form(b"PICT", &[]));
    assert!(refusal(anim::form(b"ANIM", &children)).contains("PICT"));
}

#[test]
fn a_frame_over_the_pixel_limit_is_refused_before_it_is_allocated() {
    // 1025 × 1024 is one row over the limit; the BMHD is enough to refuse it.
    let mut first = blank(16, 1, 1, vec![BLACK, WHITE], 0);
    let at = first.windows(4).position(|w| w == b"BMHD").unwrap();
    first[at + 8..at + 10].copy_from_slice(&1025u16.to_be_bytes());
    first[at + 10..at + 12].copy_from_slice(&1024u16.to_be_bytes());
    let what = refusal(anim::anim(&first, &[]));
    assert!(what.contains(&MAX_PIXELS.to_string()), "{what}");
}

#[test]
fn a_second_larger_bmhd_cannot_slip_past_the_limit() {
    // The ILBM decoder uses the last BMHD before BODY, so every one counts.
    let first = blank(16, 1, 1, vec![BLACK, WHITE], 0);
    let at = first.windows(4).position(|w| w == b"BMHD").unwrap();
    let mut big = first[at..at + 28].to_vec();
    big[8..10].copy_from_slice(&4096u16.to_be_bytes());
    big[10..12].copy_from_slice(&4096u16.to_be_bytes());
    let mut children = first[12..at + 28].to_vec();
    children.extend_from_slice(&big);
    children.extend_from_slice(&first[at + 28..]);
    let frame = anim::form(b"ILBM", &children);
    let what = refusal(anim::anim(&frame, &[]));
    assert!(what.contains("4096x4096"), "{what}");
}

#[test]
fn the_largest_allowed_frame_opens() {
    let first = blank(1024, 1024, 1, vec![BLACK, WHITE], 0);
    let a = open(anim::anim(&first, &[]));
    assert_eq!(a.rgba().len(), 1024 * 1024 * 4);
}

// --- Malformed structure ---

#[test]
fn structural_damage_is_refused_with_what_is_wrong() {
    assert!(refusal(anim::form(b"ANIM", &[])).contains("no initial FORM ILBM"));

    let mut no_dlta = delta(1, dlta(&[None]));
    no_dlta.dlta = None;
    assert!(refusal(anim::anim(&mono(), &[no_dlta])).contains("no DLTA"));

    let mut children = mono();
    children.extend_from_slice(&anim::form(b"ILBM", &anim::chunk(b"DLTA", &[0; 64])));
    assert!(refusal(anim::form(b"ANIM", &children)).contains("no ANHD"));
}

#[test]
fn a_delta_that_reaches_outside_its_data_or_the_picture_is_refused() {
    // A plane pointer past the end of the DLTA.
    let mut outside = dlta(&[None]);
    outside[0..4].copy_from_slice(&1000u32.to_be_bytes());
    assert!(refusal(anim::anim(&mono(), &[delta(1, outside)])).contains("outside the DLTA"));

    // Op data that stops short.
    let mut short = column0(vec![Op::Uniq(vec![1, 2, 3])]);
    short.truncate(short.len() - 2);
    assert!(refusal(anim::anim(&mono(), &[delta(1, short)])).contains("runs past the DLTA"));

    // Five rows written into a four-row picture.
    let deep = column0(vec![Op::Same(5, 0xFF)]);
    assert!(refusal(anim::anim(&mono(), &[delta(1, deep)])).contains("below the picture"));

    // A skip past the bottom is harmless until something is written there.
    let skip_then_write = column0(vec![Op::Skip(4), Op::Same(1, 0xFF)]);
    assert!(
        refusal(anim::anim(&mono(), &[delta(1, skip_then_write)])).contains("below the picture")
    );
    open(anim::anim(&mono(), &[delta(1, column0(vec![Op::Skip(9)]))]));
}

#[test]
fn damage_in_the_last_delta_is_refused_when_opened() {
    let mut deltas: Vec<DeltaFrame> = (0..10).map(|_| delta(1, dlta(&[None]))).collect();
    deltas.push(delta(1, column0(vec![Op::Same(9, 0xFF)])));
    let what = refusal(anim::anim(&mono(), &deltas));
    assert!(what.contains("delta frame 11"), "{what}");
}

#[test]
fn every_truncation_and_every_byte_flip_is_an_error_or_a_file_never_a_panic() {
    let file = anim::anim(
        &blank(17, 3, 2, vec![BLACK, WHITE, [1, 1, 1], [2, 2, 2]], 0),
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
            delta(
                3,
                dlta(&[
                    None,
                    Some(vec![
                        vec![],
                        vec![Op::Same(3, 0x55)],
                        vec![],
                        vec![Op::Uniq(vec![9])],
                    ]),
                ]),
            ),
        ],
    );
    open(file.clone());
    for len in 0..file.len() {
        assert!(
            Animation::open(file[..len].to_vec()).is_err(),
            "prefix of {len} bytes"
        );
    }
    for at in 0..file.len() {
        for flip in [0x01, 0x80, 0xFF] {
            let mut mutated = file.clone();
            mutated[at] ^= flip;
            if let Ok(mut a) = Animation::open(mutated) {
                while a.advance().unwrap_or(false) {}
                a.restart().unwrap();
            }
        }
    }
}

// --- Identification and the container path ---

#[test]
fn probe_names_an_anim_with_certainty_and_decode_points_at_this_module() {
    let file = anim::anim(&mono(), &[]);
    assert_eq!(
        probe::identify(&file),
        Some((Format::Anim, Confidence::Certain))
    );
    match decode::image(&file, Format::Anim) {
        Err(play198x_core::Error::Decode { what, .. }) => {
            assert!(what.contains("anim::Animation"), "{what}")
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(
        probe::identify(&mono()),
        Some((Format::Ilbm, Confidence::Certain))
    );
}

#[test]
fn an_anim_inside_a_zip_opens_through_the_container() {
    let file = anim::anim(&mono(), &[delta(1, column0(vec![Op::Same(1, 0xFF)]))]);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer.start_file("anims/test.anim", options).unwrap();
    writer.write_all(&file).unwrap();
    let archive = writer.finish().unwrap().into_inner();

    let container = Container::from_bytes(archive, "anims.zip").unwrap();
    let bytes = container.read("anims/test.anim").unwrap();
    assert_eq!(
        probe::identify(&bytes).map(|(format, _)| format),
        Some(Format::Anim)
    );
    let mut a = Animation::open(bytes).unwrap();
    a.advance().unwrap();
    assert_eq!(mono_rows(&a)[0], "1111111100000000");
}

#[test]
fn info_reports_geometry_aspect_and_frame_count() {
    let first = blank(32, 8, 3, vec![BLACK; 8], 0x8000);
    let a = open(anim::anim(
        &first,
        &[delta(1, dlta(&[None])), delta(1, dlta(&[None]))],
    ));
    let info = a.info();
    assert_eq!(
        (info.width, info.height, info.n_planes, info.frames),
        (32, 8, 3, 3)
    );
    assert_eq!(info.camg, 0x8000);
    let still = decode::image(&first, Format::Ilbm).unwrap();
    assert_eq!(
        info.pixel_aspect, still.pixel_aspect,
        "the same convention as a still"
    );
}
