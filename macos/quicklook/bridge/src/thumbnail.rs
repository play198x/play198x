use play198x_core::{decode, probe};

const SCR_LEN: usize = 6912;
const WIDTH: u32 = 256;
const HEIGHT: u32 = 192;
const RGBA_LEN: usize = (WIDTH * HEIGHT * 4) as usize;

fn rgba(input: &[u8]) -> Option<Vec<u8>> {
    // A SCREEN$ has no signature. Do not present recognizable non-SCR data,
    // including a Windows executable with the same extension, as a screen.
    if input.len() != SCR_LEN
        || input.starts_with(b"MZ")
        || !matches!(probe::identify(input), Some((probe::Format::Scr, _)))
    {
        return None;
    }
    let image = decode::image(input, probe::Format::Scr).ok()?;
    (image.width == WIDTH && image.height == HEIGHT && image.rgba.len() == RGBA_LEN)
        .then_some(image.rgba)
}

/// Copy a still screenshot's packed RGBA8 pixels to caller-owned storage.
///
/// # Safety
/// The supplied, non-overlapping buffers must be valid for the given sizes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn play198x_scr_thumbnail(
    input: *const u8,
    input_len: usize,
    output: *mut u8,
    output_capacity: usize,
) -> usize {
    if input.is_null() || output.is_null() || input_len != SCR_LEN || output_capacity < RGBA_LEN {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(input, input_len) };
    let Some(frame) = rgba(bytes) else { return 0 };
    unsafe { std::ptr::copy_nonoverlapping(frame.as_ptr(), output, RGBA_LEN) };
    RGBA_LEN
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_screen_pixels_in_native_row_order() {
        let mut bytes = [0; SCR_LEN];
        bytes[0] = 0b1000_0000;
        bytes[6144] = 0x42; // Bright red ink, black paper.
        bytes[6144 + 23 * 32] = 0x60; // Bright green paper, bottom-left tile.
        let frame = rgba(&bytes).unwrap();
        assert_eq!(&frame[..8], &[255, 0, 0, 255, 0, 0, 0, 255]);
        let bottom_left = (191 * WIDTH * 4) as usize;
        assert_eq!(&frame[bottom_left..bottom_left + 4], &[0, 255, 0, 255]);
    }

    #[test]
    fn declines_bad_lengths_and_executable_magic() {
        assert!(rgba(&[0; SCR_LEN - 1]).is_none());
        assert!(rgba(&[0; SCR_LEN + 1]).is_none());
        let mut bytes = [0; SCR_LEN];
        bytes[..2].copy_from_slice(b"MZ");
        assert!(rgba(&bytes).is_none());
    }

    #[test]
    fn bridge_returns_exact_frame_or_no_write() {
        let bytes = [0; SCR_LEN];
        let mut frame = vec![7; RGBA_LEN];
        let len = unsafe {
            play198x_scr_thumbnail(
                bytes.as_ptr(),
                bytes.len(),
                frame.as_mut_ptr(),
                RGBA_LEN - 1,
            )
        };
        assert_eq!(len, 0);
        assert!(frame.iter().all(|&b| b == 7));
        let len = unsafe {
            play198x_scr_thumbnail(bytes.as_ptr(), bytes.len(), frame.as_mut_ptr(), RGBA_LEN)
        };
        assert_eq!(len, RGBA_LEN);
        assert_eq!(frame, rgba(&bytes).unwrap());
    }
}
