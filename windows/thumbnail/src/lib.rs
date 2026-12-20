//! Bounded ILBM adapter for Explorer. No file paths or player sessions.
use play198x_core::{decode, probe::Format};

const MAX_INPUT: usize = 8 * 1024 * 1024;
const MAX_SIDE: u32 = 512;

fn render(bytes: &[u8], side: u32, output: &mut [u8]) -> Option<(u32, u32)> {
    if bytes.len() > MAX_INPUT
        || !bytes.starts_with(b"FORM")
        || bytes.get(8..12)? != b"ILBM"
        || side == 0
    {
        return None;
    }
    // The ILBM decoder also caps each source dimension at 4096.
    let image = decode::image(bytes, Format::Ilbm).ok()?;
    let (ax, ay) = image.pixel_aspect;
    let w = image.width.checked_mul(ax)?;
    let h = image.height.checked_mul(ay)?;
    let longest = w.max(h);
    let limit = side.min(MAX_SIDE).min(longest);
    let scale = |n: u32| ((n * limit + longest / 2) / longest).max(1);
    let (width, height) = (scale(w), scale(h));
    let dest = output.get_mut(..(width * height * 4) as usize)?;
    for y in 0..height {
        for x in 0..width {
            let sx = x * image.width / width;
            let sy = y * image.height / height;
            let src = ((sy * image.width + sx) * 4) as usize;
            let [r, g, b, a] = image.rgba[src..src + 4] else {
                return None;
            };
            let i = ((y * width + x) * 4) as usize;
            dest[i..i + 4].copy_from_slice(&[b, g, r, a]);
        }
    }
    Some((width, height))
}

/// Return packed dimensions (width in the high word), or zero on refusal.
///
/// # Safety
/// Input and output must be disjoint, valid for their declared lengths and
/// remain live for the call. Output must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn play198x_ilbm(
    input: *const u8,
    len: usize,
    side: u32,
    output: *mut u8,
    capacity: usize,
) -> u32 {
    if input.is_null()
        || output.is_null()
        || len > MAX_INPUT
        || capacity > (MAX_SIDE * MAX_SIDE * 4) as usize
    {
        return 0;
    }
    std::panic::catch_unwind(|| {
        let bytes = unsafe { std::slice::from_raw_parts(input, len) };
        let dest = unsafe { std::slice::from_raw_parts_mut(output, capacity) };
        render(bytes, side, dest).map_or(0, |(w, h)| (w << 16) | h)
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &[u8] = include_bytes!("../test.ilbm");

    #[test]
    fn original_image_is_top_down_bgra_and_fits_request() {
        let mut pixels = vec![0; 16 * 8 * 4];
        assert_eq!(render(SAMPLE, 256, &mut pixels), Some((16, 8)));
        assert_eq!(&pixels[..4], &[0, 0, 255, 255]);
        assert_eq!(&pixels[4 * 15..4 * 16], &[255, 0, 0, 255]);
        assert_eq!(render(SAMPLE, 4, &mut pixels), Some((4, 2)));
        assert_eq!(render(SAMPLE, 1, &mut pixels), Some((1, 1)));
    }

    #[test]
    fn refuses_bad_signatures_truncation_and_invalid_bounds() {
        let mut buf = [0; 512];
        for bytes in [
            b"FORM....ANIM".as_slice(),
            &[0; 6912],
            &SAMPLE[..20],
            &vec![0; MAX_INPUT + 1],
        ] {
            assert_eq!(render(bytes, 8, &mut buf), None);
        }
        assert_eq!(render(SAMPLE, 0, &mut buf), None);
        assert_eq!(render(SAMPLE, 16, &mut buf[..511]), None);
        assert_eq!(buf, [0; 512]);
    }
}
