#![no_main]

#[macro_use]
#[path = "../common.rs"]
mod common;
#[path = "../drive.rs"]
mod drive;

use libfuzzer_sys::fuzz_target;

use std::path::PathBuf;
use std::sync::OnceLock;

/// One file per fuzzing process, rewritten on every run.
fn path() -> &'static PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("play198x-fuzz-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join(drive::NAME)
    })
}

// The same container walk as `container`, from a path, as the desktop
// thumbnailers open a file: sniffed from its first bytes and its length, and
// read lazily when it is plain.
fuzz_target!(|data: &[u8]| {
    use play198x_core::container::Container;
    if std::fs::write(path(), data).is_err() {
        return;
    }
    let result = Container::open(path());
    probe!(result.as_ref().map(drive::kind));
    if let Ok(container) = result {
        drive::container(&container);
    }
});
