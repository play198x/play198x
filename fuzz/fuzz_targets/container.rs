#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// Bytes already in memory, as the browser hands them over: a plain file, a ZIP
// or an Amiga disk image, listed and read back, PowerPacked entries decrunched.
fuzz_target!(|data: &[u8]| {
    use play198x_core::container::Container;
    let result = Container::from_bytes(data.to_vec(), drive::NAME);
    probe!(result.as_ref().map(drive::kind));
    if let Ok(container) = result {
        drive::container(&container);
    }
});
