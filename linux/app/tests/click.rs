//! The sync check is only as good as the timing of its clicks.
#![allow(clippy::unwrap_used)]

use play198x_app::open::{Opened, open};
use play198x_app::tune::Transport;
use play198x_linux::click;
use play198x_linux::sound::SAMPLE_RATE;

#[test]
fn clicks_come_exactly_where_the_measurement_expects() {
    let Ok(Opened::Tune(mut song)) = open(click::module(), "click.mod", SAMPLE_RATE) else {
        panic!("the sync check didn't open as a tune");
    };
    let transport = Transport::new(&song, SAMPLE_RATE);
    transport.set_playing(true);
    let mut out = vec![0.0_f32; click::FRAMES as usize * 2 * 9 + 200];
    transport.render(&mut song.source, &mut out);

    let mut quiet = u64::MAX / 2;
    let mut clicks = Vec::new();
    for (frame, pair) in out.as_chunks::<2>().0.iter().enumerate() {
        if pair.iter().all(|it| it.abs() < 0.01) {
            quiet += 1;
            continue;
        }
        if quiet > u64::from(SAMPLE_RATE) / 4 {
            clicks.push(frame as u64);
        }
        quiet = 0;
    }
    assert_eq!(clicks.len(), 10);
    for (index, frame) in clicks.iter().enumerate() {
        let late = frame - index as u64 * click::FRAMES;
        assert!(late < 48, "click {index} was {late} frames late");
    }
}
