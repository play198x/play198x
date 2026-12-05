//! An original asymmetric test screen for Finder orientation and aspect checks.
use std::{error::Error, io};

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "provide an output .scr path")
    })?;
    let mut screen = [0u8; 6912];
    for row in 0..24 {
        for col in 0..32 {
            let paper = match (row < 12, col < 16) {
                (true, true) => 2,   // Red
                (true, false) => 6,  // Yellow
                (false, true) => 4,  // Green
                (false, false) => 1, // Blue
            };
            screen[6144 + row * 32 + col] = 0x40 | (paper << 3);
        }
    }
    std::fs::write(path, screen)?;
    Ok(())
}
