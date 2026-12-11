#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

// The whole path a dropped file takes: open the container, read its entries,
// identify each, then decode or play it.
fuzz_target!(|data: &[u8]| {
    use play198x_core::container::Container;
    let result = Container::from_bytes(data.to_vec(), drive::NAME);
    probe!(result.as_ref().map(drive::kind));
    let Ok(container) = result else {
        return;
    };
    for bytes in drive::container(&container).iter().take(drive::MAX_PLAYED) {
        drive::play_any(bytes);
    }
});
