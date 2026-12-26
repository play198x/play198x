#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// A YM tune: read, described and played for four frames, with a seek half way.
// The first byte picks where to seek and the second the sample rate; the rest
// is the file.
fuzz_target!(|data: &[u8]| {
    let [place, rate, file @ ..] = data else {
        return;
    };
    let rate = drive::RATES[usize::from(*rate) % drive::RATES.len()];
    drive::ym_play(file, u64::from(*place) * 100, rate, 4);
});
