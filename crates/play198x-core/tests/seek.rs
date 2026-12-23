//! Seeking, muting and reading the channels apart.
#![allow(clippy::unwrap_used)]

mod common;

use common::{Cell, SampleSpec, module};
use play198x_core::engine::{Engine, note};
use std::time::Duration;

const RATE: u32 = 48_000;

/// Two patterns using what a naive seek gets wrong: a tempo and a speed set
/// once at the start, volume and pitch slides, vibrato, a looped note held
/// across a pattern, a sample that runs out, a pattern loop and a delay.
fn song() -> Engine {
    let ramp = |len: usize| (0..len).map(|i| (i * 7) as u8).collect();
    let samples = [
        SampleSpec {
            data: ramp(64),
            volume: 64,
            repeat_start_words: 4,
            repeat_length_words: 20,
        },
        SampleSpec {
            data: ramp(9_000),
            volume: 50,
            repeat_start_words: 0,
            repeat_length_words: 1,
        },
    ];
    let cell = |row, channel, sample, period, effect, param| Cell {
        row,
        channel,
        sample,
        period,
        effect,
        param,
    };
    let first = vec![
        cell(0, 0, 1, 428, 0x0F, 0x04),
        cell(0, 1, 2, 214, 0x0F, 0x90),
        cell(4, 0, 0, 0, 0x01, 0x02),
        cell(8, 2, 1, 339, 0x04, 0x46),
        cell(9, 2, 0, 0, 0x04, 0x00),
        cell(12, 1, 2, 160, 0x0A, 0x03),
        cell(16, 3, 0, 0, 0x0E, 0x60),
        cell(19, 3, 1, 254, 0x0E, 0x62),
        cell(30, 0, 0, 0, 0x0E, 0xE2),
    ];
    let second = vec![
        cell(2, 1, 2, 320, 0x03, 0x05),
        cell(40, 0, 0, 0, 0x0D, 0x00),
    ];
    Engine::new(module(&samples, &[first, second], &[0, 1], 2), RATE)
}

fn render(engine: &mut Engine, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    engine.render(&mut out);
    out
}

#[test]
fn a_seek_lands_where_playing_would_have() {
    let length = song().timing().duration.as_secs_f64() * f64::from(RATE);
    // Past the end too: the song carries on round.
    for step in 0..24_u32 {
        let frames = (length * 1.4 * f64::from(step) / 24.0) as usize + 7;
        let mut played = song();
        render(&mut played, frames);
        let mut sought = song();
        render(&mut sought, 12_345);
        let checkpoint = sought.seeker().at(frames as u64);
        sought.jump(&checkpoint);

        assert_eq!(checkpoint.elapsed_frames(), frames as u64);
        assert_eq!(checkpoint.position(), played.position(), "at {frames}");
        assert_eq!(checkpoint.channels(), played.channels(), "at {frames}");
        assert_eq!(sought.elapsed_frames(), played.elapsed_frames());
        // Rounding can pick a neighbouring sample byte where two meet, so
        // allow a stray frame. Anything out of step differs in most of them.
        let (played, sought) = (render(&mut played, 4_800), render(&mut sought, 4_800));
        let differ = played.iter().zip(&sought).filter(|(a, b)| a != b).count();
        assert!(differ < 48, "{differ} of 9600 samples differ at {frames}");
    }
}

#[test]
fn the_tap_hands_over_what_is_mixed_and_a_mute_leaves_it_out() {
    let mut engine = song();
    let frames = 48_000;
    let mut out = vec![0.0; frames * 2];
    let mut voices = Vec::new();
    engine.render_with(&mut out, |frame| voices.push(frame));
    assert_eq!(voices.len(), frames);
    // Amiga panning: channels 1 and 4 left, 2 and 3 right, at half gain.
    for (mixed, [a, b, c, d]) in out.as_chunks::<2>().0.iter().zip(&voices) {
        assert_eq!(*mixed, [(a + d) * 0.5, (b + c) * 0.5]);
    }
    assert_eq!(out, render(&mut song(), frames), "the tap changes nothing");

    let mut muted = song();
    muted.set_muted(0, true);
    muted.set_muted(99, true);
    let mut still_there = Vec::new();
    let mut quieter = vec![0.0; frames * 2];
    muted.render_with(&mut quieter, |frame| still_there.push(frame));
    assert_eq!(still_there, voices, "a display still sees a muted channel");
    for (mixed, [_, b, c, d]) in quieter.as_chunks::<2>().0.iter().zip(&voices) {
        assert_eq!(*mixed, [d * 0.5, (b + c) * 0.5]);
    }
    // Muting outlasts a seek.
    let start = muted.seeker().at(0);
    muted.jump(&start);
    assert_eq!(render(&mut muted, frames), quieter);
}

#[test]
fn channels_name_the_sample_and_note_while_they_sound() {
    let mut engine = song();
    assert_eq!(engine.channels(), [None; 4]);
    render(&mut engine, 100);
    let [first, second, third, fourth] = engine.channels();
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!((first.sample, first.note, first.volume), (0, 12, 64));
    assert_eq!((second.sample, second.note, second.volume), (1, 24, 50));
    assert_eq!((third, fourth), (None, None));
}

#[test]
fn a_period_names_its_note() {
    assert_eq!(note(0), None);
    assert_eq!(note(856), Some(0));
    assert_eq!(note(428), Some(12));
    assert_eq!(note(425), Some(13), "off the table, ProTracker plays C#2");
    assert_eq!(note(113), Some(35));
    assert_eq!(note(1), Some(35));
}

#[test]
fn time_played_folds_back_into_the_song() {
    let seconds = Duration::from_secs_f64;
    let mut timing = song().timing();
    timing.duration = seconds(10.0);
    timing.loop_start = None;
    for (elapsed, expected) in [
        (0.0, 0.0),
        (9.5, 9.5),
        (10.0, 10.0),
        (10.0005, 10.0),
        (13.0, 3.0),
        (33.0, 3.0),
    ] {
        assert_eq!(
            timing.within(seconds(elapsed)),
            seconds(expected),
            "{elapsed}"
        );
    }
    timing.loop_start = Some(seconds(4.0));
    for (elapsed, expected) in [(9.0, 9.0), (11.0, 5.0), (17.0, 5.0)] {
        assert_eq!(
            timing.within(seconds(elapsed)),
            seconds(expected),
            "{elapsed}"
        );
    }
    timing.duration = Duration::ZERO;
    timing.loop_start = None;
    assert_eq!(timing.within(seconds(3.0)), Duration::ZERO);
}
