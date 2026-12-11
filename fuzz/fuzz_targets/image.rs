#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// Every still-image decoder, and the refusals of the formats that are not
// pictures, over the same bytes.
fuzz_target!(|data: &[u8]| {
    for format in drive::FORMATS {
        drive::image(data, format);
    }
});
