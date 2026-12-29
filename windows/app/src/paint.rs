//! Colours and type for what the app draws itself, to match WinUI's own.

use windows_canvas::{Brush, ColorF, DrawContext, Result};
use windows_reactor::ColorScheme;
use windows_text::{TextFormat, WordWrapping};

#[derive(Clone)]
pub struct Paint {
    is_dark: bool,
    /// Every letter the same width.
    pub mono: TextFormat,
    /// Windows' own symbols.
    pub icons: TextFormat,
}

impl Paint {
    pub fn new(scheme: ColorScheme) -> Self {
        let plain =
            |family, size| TextFormat::new(family, size).with_word_wrapping(WordWrapping::NoWrap);
        Self {
            is_dark: matches!(scheme, ColorScheme::Dark),
            mono: plain("Consolas", 13.0),
            icons: plain("Segoe Fluent Icons", 13.0),
        }
    }

    pub fn ink(&self, frame: &DrawContext<'_>, alpha: f32) -> Result<Brush> {
        let level = if self.is_dark { 1.0 } else { 0.0 };
        frame.create_solid_brush(ColorF::new(level, level, level, alpha))
    }

    pub fn accent(&self, frame: &DrawContext<'_>, alpha: f32) -> Result<Brush> {
        frame.create_solid_brush(if self.is_dark {
            ColorF::new(0.38, 0.80, 1.0, alpha)
        } else {
            ColorF::new(0.0, 0.37, 0.72, alpha)
        })
    }
}
