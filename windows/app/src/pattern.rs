//! The pattern as a tracker shows it, with the row being heard in the middle.

use play198x_windows::player::Player;
use windows_canvas::{DrawContext, Rect, Result};

use crate::channels::GAP;
use crate::paint::Paint;

/// The width of the row numbers, which the channels line up with.
pub const GUTTER: f64 = 32.0;
const ROW: f32 = 18.0;
const ROWS: usize = 64;

pub fn draw(frame: &DrawContext<'_>, player: &Player, paint: &Paint) -> Result<()> {
    let (gutter, gap) = (GUTTER as f32, GAP as f32);
    let moment = player.moment();
    let row = usize::from(moment.row);
    let muted = player.muted();
    let column = (frame.width - gutter + gap) / f32::from(player.about.channels.max(1));
    let middle = ((frame.height - ROW) / 2.0).round().max(0.0);
    let reach = (middle / ROW) as usize + 1;
    let number = paint.ink(frame, 0.6)?;
    // Full and empty cells, for channels that are playing and muted.
    let inks = [
        [paint.ink(frame, 0.9)?, paint.ink(frame, 0.3)?],
        [paint.ink(frame, 0.4)?, paint.ink(frame, 0.15)?],
    ];
    let beat = paint.ink(frame, 0.05)?;
    let heard = paint.accent(frame, 0.3)?;
    for line in row.saturating_sub(reach)..=(row + reach).min(ROWS - 1) {
        let top = middle + (line as f32 - row as f32) * ROW;
        let band = Rect::from_xywh(0.0, top, frame.width, ROW);
        if line == row {
            frame.fill_rect(&band, &heard);
        } else if line.is_multiple_of(4) {
            frame.fill_rect(&band, &beat);
        }
        let place = Rect::from_xywh(8.0, top + 1.0, gutter, ROW);
        frame.draw_text(&format!("{line:02}"), &paint.mono, &place, &number);
        let cells = player.row(moment.pattern.into(), line);
        for (channel, (text, is_empty)) in cells.into_iter().enumerate() {
            let left = gutter + column * channel as f32;
            let place = Rect::from_xywh(left + 8.0, top + 1.0, column - gap - 8.0, ROW);
            let ink = &inks[(muted >> channel & 1) as usize][usize::from(is_empty)];
            frame.with_clip(&place, || {
                frame.draw_text(&text, &paint.mono, &place, ink);
            });
        }
    }
    Ok(())
}
