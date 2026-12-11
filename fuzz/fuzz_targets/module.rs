#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// ProTracker: decode, metadata (which times the whole song) and the engine.
fuzz_target!(|data: &[u8]| {
    drive::module(data);
});
