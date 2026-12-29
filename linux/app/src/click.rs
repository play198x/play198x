//! A module that clicks about once a second, for checking that the display
//! matches the sound.

/// Rows from one click to the next. A row lasts 120 ms.
pub const ROWS: u8 = 8;
/// Frames from one click to the next, at 48 kHz.
pub const FRAMES: u64 = 46_080;

/// The module, as a file.
#[must_use]
pub fn module() -> Vec<u8> {
    const LENGTH: u8 = 64; // Of the sample, in words.
    let mut bytes = b"Sync check\0\0\0\0\0\0\0\0\0\0".to_vec();
    for slot in 0..31 {
        bytes.extend([0; 22]);
        let length = if slot == 0 { LENGTH } else { 0 };
        bytes.extend([0, length, 0, 64, 0, 0, 0, 1]);
    }
    bytes.extend([1, 127]);
    bytes.extend([0; 128]);
    bytes.extend(b"M.K.");
    for row in 0..64 {
        // C-2 with sample 1, on both a left and a right channel.
        let cell = if row % ROWS == 0 {
            [0x01, 0xac, 0x10, 0]
        } else {
            [0; 4]
        };
        bytes.extend(cell);
        bytes.extend(cell);
        bytes.extend([0; 8]);
    }
    // Its first two bytes are where a sample that doesn't loop comes to rest.
    bytes.extend([0; 2]);
    bytes.extend((2..usize::from(LENGTH) * 2).map(|at| if at / 4 % 2 == 0 { 100 } else { 156 }));
    bytes
}
