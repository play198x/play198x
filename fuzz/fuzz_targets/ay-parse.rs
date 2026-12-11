#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// The .ay container's structure and metadata, with nothing run.
fuzz_target!(|data: &[u8]| {
    drive::ay_parse(data);
});
