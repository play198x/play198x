//! The pattern as a tracker shows it, with the row being heard in the middle.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, gdk};
use play198x_linux::player::Player;

/// The width of the row numbers, which the channel strips line up with.
pub const GUTTER: i32 = 30;
/// Between one channel's strip and the next.
pub const GAP: i32 = 6;
const ROW: f64 = 17.0;
const ROWS: usize = 64;
const TEXT: f64 = 12.0;

/// What the grid shows: pattern, row, and the channels left out.
type Place = (usize, usize, u32);

pub struct Pattern {
    pub widget: gtk::DrawingArea,
    place: Rc<Cell<Place>>,
}

impl Pattern {
    pub fn new(player: &Rc<RefCell<Rc<Player>>>, accent: gtk::Widget) -> Self {
        let widget = gtk::DrawingArea::builder()
            .vexpand(true)
            .content_height(120)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        widget.update_property(&[gtk::accessible::Property::Label("Pattern")]);
        let place = Rc::new(Cell::new((0, 0, 0)));
        let (shown, player) = (place.clone(), player.clone());
        widget.set_draw_func(move |area, cairo, width, height| {
            let size = (f64::from(width), f64::from(height));
            // Cairo keeps any error to itself, and there is nothing to do about one.
            let _ = draw(
                cairo,
                size,
                &player.borrow(),
                shown.get(),
                area.color(),
                accent.color(),
            );
        });
        Self { widget, place }
    }

    pub fn show(&self, pattern: u8, row: u8, muted: u32) {
        let place = (pattern.into(), row.into(), muted);
        if self.place.replace(place) != place {
            self.widget.queue_draw();
        }
    }
}

fn draw(
    cairo: &cairo::Context,
    (width, height): (f64, f64),
    player: &Player,
    (pattern, row, muted): Place,
    ink: gdk::RGBA,
    accent: gdk::RGBA,
) -> Result<(), cairo::Error> {
    let paint = |colour: gdk::RGBA, alpha: f64| {
        let [red, green, blue] = [colour.red(), colour.green(), colour.blue()].map(f64::from);
        cairo.set_source_rgba(red, green, blue, alpha);
    };
    let channels = f64::from(player.about.channels.max(1));
    let column = (width - f64::from(GUTTER) + f64::from(GAP)) / channels;
    let middle = ((height - ROW) / 2.0).round();
    let reach = (middle / ROW) as usize + 1;
    cairo.select_font_face(
        "monospace",
        cairo::FontSlant::Normal,
        cairo::FontWeight::Normal,
    );
    cairo.set_font_size(TEXT);
    for line in row.saturating_sub(reach)..=(row + reach).min(ROWS - 1) {
        let top = middle + (line as f64 - row as f64) * ROW;
        if line == row {
            paint(accent, 0.3);
        } else if line % 4 == 0 {
            paint(ink, 0.06);
        } else {
            paint(ink, 0.0);
        }
        cairo.rectangle(0.0, top, width, ROW);
        cairo.fill()?;
        let baseline = top + ROW - 5.0;
        paint(ink, 0.6);
        cairo.move_to(6.0, baseline);
        cairo.show_text(&format!("{line:02}"))?;
        for (channel, (text, is_empty)) in player.row(pattern, line).into_iter().enumerate() {
            let left = f64::from(GUTTER) + column * channel as f64;
            let faint = if muted >> channel & 1 == 1 { 0.4 } else { 1.0 };
            paint(ink, faint * if is_empty { 0.3 } else { 1.0 });
            cairo.save()?;
            cairo.rectangle(left, top, column - f64::from(GAP), ROW);
            cairo.clip();
            cairo.move_to(left + 6.0, baseline);
            cairo.show_text(&text)?;
            cairo.restore()?;
        }
    }
    Ok(())
}
