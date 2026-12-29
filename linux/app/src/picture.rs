//! A picture, and the colours that move in it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;
use play198x_core::decode::Image;
use play198x_core::motion::{Motion, MotionKind};

use crate::canvas::{Canvas, Shape};
use crate::{details, keys};

/// After a sleep, carry on rather than jump.
pub const LONGEST: Duration = Duration::from_millis(250);

pub struct Picture<'a> {
    pub image: &'a Image,
    pub motion: Option<Motion>,
    pub format: &'a str,
    /// The file has no signature, so `format` is a guess from its size.
    pub is_guess: bool,
}

/// The picture, and its details.
pub fn page(name: &str, picture: Picture) -> (gtk::Widget, gtk::Widget) {
    let Picture {
        image,
        motion,
        format,
        is_guess,
    } = picture;
    let shape = Shape {
        size: (image.width, image.height),
        aspect: image.pixel_aspect,
    };
    let canvas = Canvas::new(name);
    canvas.show(&image.rgba, shape);
    let ranges = motion.as_ref().map_or(0, Motion::ranges);
    let mut facts = vec![("Format", format.to_owned())];
    facts.extend(details::shape(shape, image.palette.len()));
    match ranges {
        0 => {}
        1 => facts.push(("Cycling", "1 range".to_owned())),
        _ => facts.push(("Cycling", format!("{ranges} ranges"))),
    }
    let note =
        is_guess.then_some("This kind of file doesn’t say what it is. Play198x went by its size.");
    let palette: Vec<_> = image.palette.iter().map(|&(r, g, b)| [r, g, b]).collect();
    let details = details::picture(&facts, note, &palette);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&canvas);
    if let Some(motion) = motion {
        content.append(&control(&content, &canvas, shape, motion));
    }
    (content.upcast(), details)
}

/// The button that starts and stops the colours.
fn control(content: &gtk::Box, canvas: &Canvas, shape: Shape, motion: Motion) -> gtk::Widget {
    let cycles = motion.kind() == MotionKind::Cycle;
    let (icon, label) = if cycles {
        ("view-refresh-symbolic", "Cycle Colours")
    } else {
        ("weather-storm-symbolic", "Flash")
    };
    let button = gtk::ToggleButton::builder()
        .child(
            &adw::ButtonContent::builder()
                .icon_name(icon)
                .label(label)
                .build(),
        )
        .halign(gtk::Align::Center)
        .margin_top(10)
        .margin_bottom(10)
        .build();
    let motion = Rc::new(RefCell::new(motion));
    let is_moving = Rc::new(Cell::new(false));
    let draw = {
        let (canvas, motion) = (canvas.clone(), motion.clone());
        move || canvas.show(motion.borrow().rgba(), shape)
    };
    button.connect_toggled(glib::clone!(
        #[weak]
        canvas,
        move |button| {
            button.set_tooltip_text(Some(if button.is_active() {
                "Show the picture still (Space)"
            } else {
                "Show the colours moving (Space)"
            }));
            if !button.is_active() {
                // Stopping puts the picture back as it was. The tick below
                // sees the button is up, and ends.
                if matches!(motion.borrow_mut().restart(), Ok(true)) {
                    draw();
                }
                return;
            }
            if is_moving.replace(true) {
                return;
            }
            let last = Cell::new(Instant::now());
            canvas.add_tick_callback(glib::clone!(
                #[strong]
                motion,
                #[strong]
                is_moving,
                #[strong]
                draw,
                #[weak]
                button,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move |_, _| {
                    if !button.is_active() {
                        is_moving.set(false);
                        return glib::ControlFlow::Break;
                    }
                    let now = Instant::now();
                    let passed = now.duration_since(last.replace(now)).min(LONGEST);
                    let changed = motion.borrow_mut().tick(passed);
                    if matches!(changed, Ok(true)) {
                        draw();
                    }
                    glib::ControlFlow::Continue
                }
            ));
        }
    ));
    button.set_tooltip_text(Some("Show the colours moving (Space)"));
    // A Spectrum always flashed. An Amiga picture can have cycling switched on
    // that the artist never asked for, so that waits for the reader.
    let has_animations = gtk::Settings::default().is_none_or(|it| it.is_gtk_enable_animations());
    if !cycles && has_animations {
        button.set_active(true);
    }
    keys::take_focus(&button);
    keys::space(
        content,
        glib::clone!(
            #[weak]
            button,
            move || button.set_active(!button.is_active())
        ),
    );
    button.upcast()
}
