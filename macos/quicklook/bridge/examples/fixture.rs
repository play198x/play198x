//! Generate an original test disk for the Finder smoke test.
use format198x_commodore_amiga_adf::{FileSystem, Volume};
use std::{error::Error, io};

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "provide an output .adf path")
    })?;
    let mut volume = Volume::new("Preview Demo", FileSystem::Ofs);
    volume.add_dir("Docs")?;
    volume.add_file("Docs/Read Me", b"An original Play198x test file.\n")?;
    std::fs::write(path, volume.build()?)?;
    Ok(())
}
