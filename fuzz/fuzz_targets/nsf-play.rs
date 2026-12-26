#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// An NES tune on the small NES host: its init routine, then four
// play calls. The first byte picks the song and the second the sample rate;
// the rest is the file.
fuzz_target!(|data: &[u8]| {
    let [song, rate, file @ ..] = data else {
        return;
    };
    let rate = drive::RATES[usize::from(*rate) % drive::RATES.len()];
    drive::nsf_play(file, usize::from(*song), rate, 4);
});
