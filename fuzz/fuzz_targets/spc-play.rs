#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// An SNES tune on the small sound-module host: four fiftieths of a second. The
// first byte picks the sample rate; the rest is the file.
fuzz_target!(|data: &[u8]| {
    let [rate, file @ ..] = data else {
        return;
    };
    let rate = drive::RATES[usize::from(*rate) % drive::RATES.len()];
    drive::spc_play(file, rate, 4);
});
