//! Checks the ANIM survey in `common::anim` against files built in code, so
//! that the corpus sweep's accepted and refused counts measure the cohort the
//! specification defines rather than the survey's own mistakes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::anim::{self, Anhd, DeltaFrame, Verdict};

fn initial() -> Vec<u8> {
    anim::initial_ilbm(17, 5, 3)
}

fn refused(frame: DeltaFrame) -> String {
    let file = anim::anim(&initial(), &[DeltaFrame::unchanged(1), frame]);
    match anim::survey(&file).unwrap().verdict() {
        Verdict::Refused(why) => why,
        Verdict::Accepted => panic!("accepted a file outside the cohort"),
    }
}

#[test]
fn the_measured_shape_is_accepted() {
    let file = anim::anim(
        &initial(),
        &[
            DeltaFrame::unchanged(4),
            DeltaFrame::unchanged(4),
            DeltaFrame::unchanged(2),
        ],
    );
    let survey = anim::survey(&file).unwrap();
    assert_eq!((survey.width, survey.height, survey.n_planes), (17, 5, 3));
    assert_eq!(survey.deltas.len(), 3);
    assert_eq!(
        survey.deltas.iter().map(|d| d.reltime).collect::<Vec<_>>(),
        [4, 4, 2]
    );
    assert_eq!(survey.verdict(), Verdict::Accepted);
}

#[test]
fn an_initial_frame_alone_is_accepted() {
    let file = anim::anim(&initial(), &[]);
    let survey = anim::survey(&file).unwrap();
    assert!(survey.deltas.is_empty());
    assert_eq!(survey.verdict(), Verdict::Accepted);
}

#[test]
fn palette_changes_and_unknown_chunks_stay_in_the_cohort() {
    let mut frame = DeltaFrame::unchanged(1);
    frame.extra.push((*b"CMAP", vec![0; 3 * 8]));
    frame.extra.push((*b"DPAN", vec![0; 8]));
    frame.extra.push((*b"ODD!", vec![1, 2, 3]));
    let file = anim::anim(&initial(), &[frame]);
    let survey = anim::survey(&file).unwrap();
    assert_eq!(survey.palette_changes, 1);
    assert_eq!(survey.delta_chunks.get("DPAN"), Some(&1));
    assert_eq!(survey.verdict(), Verdict::Accepted);
}

#[test]
fn every_other_operation_is_refused_by_number() {
    for operation in [0, 1, 2, 3, 4, 6, 7, 8, 74] {
        let mut frame = DeltaFrame::unchanged(1);
        frame.anhd.operation = operation;
        assert_eq!(refused(frame), format!("operation {operation}"));
    }
}

#[test]
fn a_non_default_interleave_is_refused() {
    for interleave in [1, 2, 3] {
        let mut frame = DeltaFrame::unchanged(1);
        frame.anhd.interleave = interleave;
        assert_eq!(refused(frame), format!("interleave {interleave}"));
    }
}

#[test]
fn xor_and_other_bits_are_refused() {
    let mut frame = DeltaFrame::unchanged(1);
    frame.anhd = Anhd {
        bits: 2,
        ..Anhd::op5(1)
    };
    assert_eq!(refused(frame), "bits 0x2");
}

#[test]
fn a_geometry_or_mode_change_is_refused() {
    let mut bmhd = vec![0u8; 20];
    bmhd[0..2].copy_from_slice(&32u16.to_be_bytes());
    bmhd[2..4].copy_from_slice(&5u16.to_be_bytes());
    bmhd[8] = 3;
    let mut frame = DeltaFrame::unchanged(1);
    frame.extra.push((*b"BMHD", bmhd));
    assert_eq!(refused(frame), "geometry or display mode changes");

    let mut frame = DeltaFrame::unchanged(1);
    frame
        .extra
        .push((*b"CAMG", 0x8000u32.to_be_bytes().to_vec()));
    assert_eq!(refused(frame), "geometry or display mode changes");
}

#[test]
fn a_repeated_identical_header_is_not_a_change() {
    let initial = initial();
    let at = initial.windows(4).position(|w| w == b"BMHD").unwrap();
    let bmhd = initial[at + 8..at + 28].to_vec();
    let mut frame = DeltaFrame::unchanged(1);
    frame.extra.push((*b"BMHD", bmhd));
    frame.extra.push((*b"CAMG", vec![0; 4]));
    let file = anim::anim(&initial, &[frame]);
    assert_eq!(anim::survey(&file).unwrap().verdict(), Verdict::Accepted);
}

#[test]
fn embedded_audio_is_refused() {
    let mut frame = DeltaFrame::unchanged(1);
    frame.extra.push((*b"SBDY", vec![0; 16]));
    assert_eq!(refused(frame), "embedded audio");
}

#[test]
fn structural_damage_is_corrupt_not_refused() {
    let initial = initial();

    let mut no_dlta = DeltaFrame::unchanged(1);
    no_dlta.dlta = None;
    let file = anim::anim(&initial, &[no_dlta]);
    assert_eq!(anim::survey(&file).unwrap_err(), "delta frame has no DLTA");

    let no_anhd = anim::form(b"ILBM", &anim::chunk(b"DLTA", &[0; 64]));
    let mut children = initial.clone();
    children.extend_from_slice(&no_anhd);
    let file = anim::form(b"ANIM", &children);
    assert_eq!(anim::survey(&file).unwrap_err(), "delta frame has no ANHD");

    let file = anim::form(b"ANIM", &anim::chunk(b"ANHD", &[0; 40]));
    assert_eq!(anim::survey(&file).unwrap_err(), "no initial FORM ILBM");

    let whole = anim::anim(&initial, &[DeltaFrame::unchanged(1)]);
    for len in 0..whole.len() {
        assert!(
            anim::survey(&whole[..len]).is_err(),
            "prefix of {len} bytes"
        );
    }
}
