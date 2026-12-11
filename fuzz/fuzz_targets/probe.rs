#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;

use libfuzzer_sys::fuzz_target;

// Identification from the bytes alone: the first thing every dropped file meets.
fuzz_target!(|data: &[u8]| {
    use play198x_core::probe;
    probe!(probe::identify(data));
});
