#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// An SPC file and its tags, with nothing run.
fuzz_target!(|data: &[u8]| {
    drive::spc_parse(data);
});
