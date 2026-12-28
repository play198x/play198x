#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// An Atari 8-bit tune on the small Atari host: its init routine, then four
// pictures' worth. The first byte picks the song and the second the sample rate;
// the rest is the file.
fuzz_target!(|data: &[u8]| {
    let [song, rate, file @ ..] = data else {
        return;
    };
    let rate = drive::RATES[usize::from(*rate) % drive::RATES.len()];
    drive::sap_play(file, usize::from(*song), rate, 4);
});
