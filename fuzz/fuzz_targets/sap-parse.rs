#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// The SAP header and its blocks, with nothing run.
fuzz_target!(|data: &[u8]| {
    drive::sap_parse(data);
});
