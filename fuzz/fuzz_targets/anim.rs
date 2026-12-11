#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// Amiga ANIM: open (which applies every delta once), then play it through.
fuzz_target!(|data: &[u8]| {
    drive::animation(data);
});
