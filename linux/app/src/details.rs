//! What the file says about itself, beside the tune or picture.

use std::cell::Cell;

use adw::prelude::*;
use gtk::glib;
use play198x_linux::names;
use play198x_linux::player::Player;

use crate::canvas::Shape;

pub struct Details {
    pub widget: gtk::Widget,
    length: adw::ActionRow,
    samples: gtk::ListBox,
    /// One bit for each sample last marked as sounding.
    marked: Cell<u32>,
}

impl Details {
    pub fn new(player: &Player) -> Self {
        let about = &player.about;
        let facts = adw::PreferencesGroup::builder().title("Details").build();
        let length = row("Length", "");
        facts.add(&row("Format", &about.format));
        for (title, value) in [
            ("Author", &about.author),
            (names::comment(player.format), &about.comment),
        ] {
            if !value.is_empty() {
                facts.add(&row(title, value));
            }
        }
        facts.add(&length);
        if about.songs.len() > 1 {
            facts.add(&row("Songs", &about.songs.len().to_string()));
        }
        if player.is_module() {
            facts.add(&row("Channels", &about.channels.to_string()));
            facts.add(&row("Patterns", &about.patterns.to_string()));
        }

        let (widget, content) = panel();
        content.append(&facts);
        let samples = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list", "samples"])
            .build();
        if player.is_module() {
            for (slot, name) in about.samples.iter().enumerate() {
                let label = gtk::Label::builder()
                    .label(format!("{:2} {name}", slot + 1))
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .css_classes(["monospace"])
                    .build();
                samples.append(
                    &gtk::ListBoxRow::builder()
                        .child(&label)
                        .activatable(false)
                        .build(),
                );
            }
            let group = adw::PreferencesGroup::builder().title("Samples").build();
            group.add(&samples);
            content.append(&group);
        }
        let details = Self {
            widget,
            length,
            samples,
            marked: Cell::new(0),
        };
        details.show(player);
        details
    }

    /// The length is the one thing that differs between a file's songs.
    pub fn show(&self, player: &Player) {
        self.length.set_subtitle(&match player.about.duration {
            None => "Not set by the file".to_owned(),
            Some(time) if player.about.loops => format!("{}, then loops", names::clock(time)),
            Some(time) => names::clock(time),
        });
    }

    /// Mark the samples being heard, counted from 1. Zero is none.
    pub fn mark(&self, sounding: impl Iterator<Item = u8>) {
        let sounding = sounding
            .filter_map(|sample| 1_u32.checked_shl(u32::from(sample.checked_sub(1)?)))
            .fold(0, |all, it| all | it);
        let changed = self.marked.replace(sounding) ^ sounding;
        for slot in (0..32).filter(|slot| changed >> slot & 1 == 1) {
            if let Some(row) = self.samples.row_at_index(slot) {
                if sounding >> slot & 1 == 1 {
                    row.add_css_class("sounding");
                } else {
                    row.remove_css_class("sounding");
                }
            }
        }
    }
}

/// A picture's details, with its colours below.
pub fn picture(facts: &[(&str, String)], note: Option<&str>, palette: &[[u8; 3]]) -> gtk::Widget {
    let group = adw::PreferencesGroup::builder().title("Details").build();
    for (title, value) in facts {
        group.add(&row(title, value));
    }
    let (widget, content) = panel();
    content.append(&group);
    if let Some(note) = note {
        let label = gtk::Label::builder()
            .label(note)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label", "caption"])
            .build();
        content.append(&label);
    }
    // Eight to a row puts each bright Spectrum colour under its normal one.
    let grid = gtk::Grid::builder()
        .column_spacing(4)
        .row_spacing(4)
        .column_homogeneous(true)
        .build();
    for (index, colour) in palette.iter().enumerate() {
        grid.attach(
            &swatch(index, *colour),
            index as i32 % 8,
            index as i32 / 8,
            1,
            1,
        );
    }
    let group = adw::PreferencesGroup::builder().title("Palette").build();
    group.add(&grid);
    content.append(&group);
    widget
}

/// What every kind of picture has.
pub fn shape(shape: Shape, colours: usize) -> Vec<(&'static str, String)> {
    let ((width, height), (wide, tall)) = (shape.size, shape.aspect);
    let mut facts = vec![("Size", format!("{width} × {height}"))];
    if wide != tall {
        let name = if wide > tall { "Wide" } else { "Tall" };
        facts.push(("Pixels", format!("{name} ({wide}:{tall})")));
    }
    facts.push(("Palette", format!("{colours} colours")));
    facts
}

fn swatch(index: usize, [red, green, blue]: [u8; 3]) -> gtk::DrawingArea {
    let name = format!("Colour {index}: #{red:02X}{green:02X}{blue:02X}");
    let swatch = gtk::DrawingArea::builder()
        .content_height(22)
        .hexpand(true)
        .tooltip_text(&name)
        .css_classes(["swatch"])
        .overflow(gtk::Overflow::Hidden)
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    swatch.update_property(&[gtk::accessible::Property::Label(&name)]);
    swatch.set_draw_func(move |_, cairo, _, _| {
        let [red, green, blue] = [red, green, blue].map(|it| f64::from(it) / 255.0);
        cairo.set_source_rgb(red, green, blue);
        // Cairo keeps any error to itself, and there is nothing to do about one.
        let _ = cairo.paint();
    });
    swatch
}

/// A panel that scrolls, and the box to fill it with.
fn panel() -> (gtk::Widget, gtk::Box) {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(12)
        .margin_bottom(18)
        .margin_start(12)
        .margin_end(12)
        .build();
    let widget = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    (widget.upcast(), content)
}

fn row(title: &str, value: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .title(title)
        .use_markup(false)
        .subtitle(glib::GString::from(value))
        .subtitle_selectable(true)
        .css_classes(["property"])
        .build()
}
