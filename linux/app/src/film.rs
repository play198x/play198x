//! An animation and its controls. GTK already has an `Animation`.

use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::Instant;

use adw::prelude::*;
use gtk::{gdk, glib};
use play198x_core::anim::{Animation, DEFAULT_JIFFIES};

use crate::canvas::{Canvas, Shape};
use crate::picture::LONGEST;
use crate::{details, keys};

/// Frames a second, for each whole number of sixtieths worth offering.
const SPEEDS: [(u32, u32); 10] = [
    (60, 1),
    (30, 2),
    (20, 3),
    (15, 4),
    (12, 5),
    (10, 6),
    (6, 10),
    (5, 12),
    (2, 30),
    (1, 60),
];

struct Film {
    animation: RefCell<Animation>,
    shape: Shape,
    canvas: Canvas,
    play: gtk::Button,
    previous: gtk::Button,
    next: gtk::Button,
    slider: gtk::Scale,
    place: gtk::Label,
    is_ticking: Cell<bool>,
}

/// The animation, and its details.
pub fn page(name: &str, mut animation: Animation) -> (gtk::Widget, gtk::Widget) {
    animation.set_looping(true);
    let info = animation.info().clone();
    let shape = Shape {
        size: (info.width, info.height),
        aspect: info.pixel_aspect,
    };
    let rate = match animation.rate() {
        Some(rate) => Some(rate.get().into()),
        None if info.speed_set => None,
        None => Some(60 / DEFAULT_JIFFIES),
    };
    let speed = match (info.speed_set, rate) {
        (false, _) => "Not set by the file".to_owned(),
        (true, Some(rate)) => format!("{rate} frames a second"),
        (true, None) => "Set for each frame".to_owned(),
    };
    let mut facts = vec![("Format", "Amiga animation".to_owned())];
    facts.extend(details::shape(shape, animation.palette().len()));
    facts.push(("Frames", info.frames.to_string()));
    facts.push(("Speed", speed));
    let details = details::picture(&facts, None, animation.palette());

    let button = |icon, tip| {
        gtk::Button::builder()
            .icon_name(icon)
            .tooltip_text(tip)
            .build()
    };
    let slider = gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        0.0,
        info.frames.saturating_sub(1).max(1) as f64,
        1.0,
    );
    slider.set_hexpand(true);
    slider.set_round_digits(0);
    slider.update_property(&[gtk::accessible::Property::Label("Frame")]);
    let film = Rc::new(Film {
        animation: RefCell::new(animation),
        shape,
        canvas: Canvas::new(name),
        play: button("media-playback-start-symbolic", "Play (Space)"),
        previous: button("media-seek-backward-symbolic", "Previous frame (Left)"),
        next: button("media-seek-forward-symbolic", "Next frame (Right)"),
        slider,
        place: gtk::Label::builder()
            .css_classes(["numeric", "dim-label"])
            .build(),
        is_ticking: Cell::default(),
    });
    film.play.add_css_class("suggested-action");
    // Always as wide as the last frame's, so that the slider holds still.
    film.place
        .set_width_chars(format!("{0} of {0}", info.frames).len() as i32);
    film.place.set_xalign(1.0);
    let content = film.lay_out(info.speed_set, rate);
    film.connect(&content);
    film.show();
    (content.upcast(), details)
}

impl Film {
    fn lay_out(self: &Rc<Self>, speed_set: bool, rate: Option<u32>) -> gtk::Box {
        let position = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        position.append(&self.slider);
        position.append(&self.place);

        let repeat = gtk::ToggleButton::builder()
            .icon_name("media-playlist-repeat-symbolic")
            .tooltip_text("Play again from the start at the end")
            .active(true)
            .build();
        repeat.connect_toggled(glib::clone!(
            #[weak(rename_to = film)]
            self,
            move |repeat| film.animation.borrow_mut().set_looping(repeat.is_active())
        ));

        let own = if speed_set {
            "File’s Speed"
        } else {
            "Not Set"
        };
        let own = rate.map_or_else(|| own.to_owned(), |rate| format!("{own} ({rate} fps)"));
        let names: Vec<_> = std::iter::once(own)
            .chain(SPEEDS.iter().map(|(rate, _)| format!("{rate} fps")))
            .collect();
        let speeds =
            gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        speeds.set_tooltip_text(Some(if speed_set {
            "How fast to play"
        } else {
            "This file doesn’t say how fast it plays, so choose what looks right"
        }));
        speeds.update_property(&[gtk::accessible::Property::Label("Speed")]);
        speeds.connect_selected_notify(glib::clone!(
            #[weak(rename_to = film)]
            self,
            move |speeds| {
                let chosen = (speeds.selected() as usize).checked_sub(1);
                let jiffies = chosen.and_then(|it| NonZeroU32::new(SPEEDS.get(it)?.1));
                film.animation.borrow_mut().set_forced_jiffies(jiffies);
            }
        ));

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.append(&self.play);
        buttons.append(&self.previous);
        buttons.append(&self.next);
        buttons.append(&gtk::Box::builder().hexpand(true).build());
        buttons.append(&repeat);
        buttons.append(&speeds);

        let controls = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(12)
            .margin_end(12)
            .build();
        controls.append(&position);
        controls.append(&buttons);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&self.canvas);
        content.append(&controls);
        content
    }

    fn connect(self: &Rc<Self>, content: &gtk::Box) {
        let act = |act: fn(&Rc<Self>)| {
            let film = Rc::downgrade(self);
            move || {
                if let Some(film) = film.upgrade() {
                    act(&film);
                }
            }
        };
        let (play, back, on) = (
            act(Self::toggle),
            act(|it| it.step(-1)),
            act(|it| it.step(1)),
        );
        keys::take_focus(&self.play);
        keys::space(content, play.clone());
        keys::arrow(content, gdk::Key::Left, back.clone());
        keys::arrow(content, gdk::Key::Right, on.clone());
        self.play.connect_clicked(move |_| play());
        self.previous.connect_clicked(move |_| back());
        self.next.connect_clicked(move |_| on());
        self.slider.connect_change_value(glib::clone!(
            #[weak(rename_to = film)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _, value| {
                film.go_to(value.round().max(0.0) as usize);
                glib::Propagation::Stop
            }
        ));
        // The page lives for as long as what it is drawn in.
        let kept = self.clone();
        content.connect_destroy(move |_| kept.animation.borrow_mut().set_playing(false));
    }

    fn toggle(self: &Rc<Self>) {
        let is_playing = self.animation.borrow().is_playing();
        if is_playing {
            self.animation.borrow_mut().set_playing(false);
        } else {
            // Play from the end means play again.
            if self.animation.borrow().at_end() {
                self.go_to(0);
            }
            let can_play = self.animation.borrow().info().frames > 1;
            self.animation.borrow_mut().set_playing(can_play);
            self.tick();
        }
        self.show_controls();
    }

    /// Step one frame, pausing first.
    fn step(&self, by: isize) {
        self.animation.borrow_mut().set_playing(false);
        let frame = self.animation.borrow().frame_index();
        self.go_to(frame.saturating_add_signed(by));
    }

    fn go_to(&self, frame: usize) {
        // Opening the file checked every frame, so this can't fail for long.
        if self.animation.borrow_mut().show(frame).is_err() {
            self.animation.borrow_mut().set_playing(false);
        }
        self.show();
    }

    fn show(&self) {
        self.canvas.show(self.animation.borrow().rgba(), self.shape);
        self.show_controls();
    }

    fn show_controls(&self) {
        let animation = self.animation.borrow();
        let (frame, frames) = (animation.frame_index(), animation.info().frames);
        let (icon, tip) = if animation.is_playing() {
            ("media-playback-pause-symbolic", "Pause (Space)")
        } else {
            ("media-playback-start-symbolic", "Play (Space)")
        };
        self.play.set_icon_name(icon);
        self.play.set_tooltip_text(Some(tip));
        self.previous.set_sensitive(frame > 0);
        self.next.set_sensitive(frame + 1 < frames);
        self.slider.set_value(frame as f64);
        self.place.set_label(&format!("{} of {frames}", frame + 1));
    }

    fn tick(self: &Rc<Self>) {
        if self.is_ticking.replace(true) {
            return;
        }
        let film = Rc::downgrade(self);
        let last = Cell::new(Instant::now());
        self.canvas.add_tick_callback(move |_, _| {
            let Some(film) = film.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = Instant::now();
            let passed = now.duration_since(last.replace(now)).min(LONGEST);
            let changed = film.animation.borrow_mut().tick(passed);
            match changed {
                Ok(true) => film.show(),
                Ok(false) => {}
                Err(_) => film.animation.borrow_mut().set_playing(false),
            }
            if film.animation.borrow().is_playing() {
                return glib::ControlFlow::Continue;
            }
            film.is_ticking.set(false);
            film.show_controls();
            glib::ControlFlow::Break
        });
    }
}
