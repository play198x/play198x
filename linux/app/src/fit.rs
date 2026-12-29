//! How large to show a picture.

/// The largest size, in screen pixels, that fits `space` with every pixel of
/// the picture the same size. False when it has to shrink to fit.
#[must_use]
pub fn fit(picture: (u32, u32), aspect: (u32, u32), space: (f64, f64)) -> ((f64, f64), bool) {
    let width = f64::from(picture.0) * f64::from(aspect.0);
    let height = f64::from(picture.1) * f64::from(aspect.1);
    let most = (space.0 / width).min(space.1 / height).max(0.0);
    let scale = if most >= 1.0 { most.floor() } else { most };
    ((width * scale, height * scale), most >= 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_by_whole_pixels_and_shrinks_by_any_amount() {
        let screen = |space| fit((256, 192), (1, 1), space);
        assert_eq!(screen((800.0, 600.0)), ((768.0, 576.0), true));
        assert_eq!(screen((300.0, 200.0)), ((256.0, 192.0), true));
        assert_eq!(screen((128.0, 192.0)), ((128.0, 96.0), false));
    }

    #[test]
    fn keeps_the_shape_of_a_wide_pixel() {
        let koala = fit((160, 200), (2, 1), (700.0, 700.0));
        assert_eq!(koala, ((640.0, 400.0), true));
    }
}
