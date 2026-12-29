//! Shows a picture as large as fits, with its pixels sharp and even.

use std::cell::{Cell, RefCell};

use play198x_app::look::{Shape, fit};
use windows_canvas::{AlphaMode, Bitmap, DrawContext, Rect, Result};

/// The most pixels a side to hand to the graphics card, which refuses more
/// than twice this.
const LARGEST: u32 = 8192;

/// Direct2D would blur a picture as it grows, so this grows it first.
pub struct Screen {
    pub shape: Shape,
    grown: RefCell<Option<(Bitmap, (u32, u32))>>,
    is_stale: Cell<bool>,
}

impl Screen {
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            grown: RefCell::default(),
            is_stale: Cell::default(),
        }
    }

    /// The picture has changed since it was last drawn.
    pub fn changed(&self) {
        self.is_stale.set(true);
    }

    /// Draw `rgba`, four bytes a pixel in rows from the top.
    pub fn draw(&self, frame: &DrawContext<'_>, rgba: &[u8]) -> Result<()> {
        // Work in the screen's own pixels, or edges blur.
        let scale = f64::from(frame.scale());
        let space = (
            (f64::from(frame.width) * scale).round(),
            (f64::from(frame.height) * scale).round(),
        );
        let Shape { size, aspect } = self.shape;
        let ((width, height), is_exact) = fit(size, aspect, space);
        if width < 1.0 || height < 1.0 {
            return Ok(());
        }
        let target = if is_exact {
            (width as u32, height as u32)
        } else {
            // Shrinking is where Direct2D's blending helps.
            (size.0.min(LARGEST), size.1.min(LARGEST))
        };
        let mut grown = self.grown.borrow_mut();
        let is_current = grown.as_ref().is_some_and(|(_, size)| *size == target);
        if self.is_stale.take() || frame.device_changed() || !is_current {
            let pixels = resize(rgba, size, target);
            let bitmap =
                frame.create_bitmap_with_alpha(&pixels, target.0, target.1, AlphaMode::Ignore)?;
            *grown = Some((bitmap, target));
        }
        if let Some((bitmap, _)) = &*grown {
            let place = Rect::from_xywh(
                (((space.0 - width) / 2.0).floor() / scale) as f32,
                (((space.1 - height) / 2.0).floor() / scale) as f32,
                (width / scale) as f32,
                (height / scale) as f32,
            );
            frame.draw_bitmap(bitmap, &place, 1.0);
        }
        Ok(())
    }
}

/// Repeat or skip whole pixels of `rgba` to make `to`, as Direct2D's BGRA.
fn resize(rgba: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let place = |at: u32, from: u32, to: u32| {
        (u64::from(at) * u64::from(from) / u64::from(to.max(1))) as usize
    };
    let columns: Vec<_> = (0..to.0).map(|x| place(x, from.0, to.0)).collect();
    let row_bytes = to.0 as usize * 4;
    let mut out: Vec<u8> = Vec::with_capacity(row_bytes * to.1 as usize);
    let mut last = None;
    for y in 0..to.1 {
        let row = place(y, from.1, to.1);
        if last.replace(row) == Some(row) {
            out.extend_from_within(out.len() - row_bytes..);
            continue;
        }
        let (pixels, _) = rgba[row * from.0 as usize * 4..].as_chunks::<4>();
        for &column in &columns {
            let [red, green, blue, alpha] = pixels[column];
            out.extend_from_slice(&[blue, green, red, alpha]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::resize;

    #[test]
    fn repeats_and_skips_whole_pixels() {
        let two = [1, 2, 3, 255, 4, 5, 6, 255];
        let grown = resize(&two, (2, 1), (4, 2));
        let row = [3, 2, 1, 255, 3, 2, 1, 255, 6, 5, 4, 255, 6, 5, 4, 255];
        assert_eq!(grown, [row, row].concat());
        assert_eq!(resize(&two, (2, 1), (1, 1)), [3, 2, 1, 255]);
    }
}
