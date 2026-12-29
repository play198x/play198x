//! One channel's wave, note and sample. Click it to mute the channel.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use play198x_app::tune::Moment;
use play198x_linux::player::Player;
use play198x_linux::{names, notes};

/// What a menu choice does to a channel.
type Act = fn(&Player, usize);

/// Frames across a wave: 16 ms.
const WAVE: usize = 768;

pub struct Strip {
    pub widget: gtk::ToggleButton,
    pub wave: gtk::DrawingArea,
    note: gtk::Label,
    sample: gtk::Label,
    speaker: gtk::Image,
    channel: usize,
}

impl Strip {
    /// `changed` is called after a click has muted or unmuted anything.
    pub fn new(
        player: &Rc<RefCell<Rc<Player>>>,
        channel: usize,
        changed: impl Fn() + Clone + 'static,
    ) -> Self {
        let (name, is_module) = {
            let player = player.borrow();
            (
                names::channel(player.format, player.about.channels, channel),
                player.is_module(),
            )
        };
        let mono = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .css_classes(["monospace"])
                .build()
        };
        let title = mono(&name);
        title.add_css_class("dim-label");
        // Always as wide as a note, so that the layout holds still.
        let note = mono("");
        note.set_width_chars(3);
        note.set_hexpand(true);
        let speaker = gtk::Image::from_icon_name("audio-volume-high-symbolic");
        speaker.add_css_class("dim-label");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.append(&title);
        top.append(&note);
        top.append(&speaker);

        let wave = gtk::DrawingArea::builder()
            .vexpand(true)
            .content_height(32)
            .css_classes(["accent"])
            .build();
        let source = player.clone();
        wave.set_draw_func(move |area, cairo, width, height| {
            let mut samples = [0; WAVE * 2];
            source.borrow().wave(channel, &mut samples);
            let colour = area.color();
            cairo.set_source_color(&colour);
            cairo.set_line_width(1.0);
            let start = start(&samples);
            let (width, height) = (f64::from(width), f64::from(height));
            for (index, sample) in samples[start..start + WAVE].iter().enumerate() {
                cairo.line_to(
                    width * index as f64 / (WAVE - 1) as f64,
                    height / 2.0 * (1.0 - f64::from(*sample) / 128.0),
                );
            }
            // Cairo keeps any error to itself, and there is nothing to do about one.
            let _ = cairo.stroke();
        });

        let sample = mono("");
        sample.set_ellipsize(gtk::pango::EllipsizeMode::End);
        sample.add_css_class("dim-label");
        sample.set_visible(is_module);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
        content.append(&top);
        content.append(&wave);
        content.append(&sample);
        let spoken = names::spoken(&name);
        let widget = gtk::ToggleButton::builder()
            .child(&content)
            .tooltip_text(format!(
                "Click to mute {spoken}. Ctrl-click to play it alone."
            ))
            .css_classes(["strip"])
            .build();
        widget.update_property(&[gtk::accessible::Property::Label(&format!("Mute {spoken}"))]);

        widget.connect_clicked(glib::clone!(
            #[strong]
            player,
            #[strong]
            changed,
            move |button| {
                let keyboard = button
                    .display()
                    .default_seat()
                    .and_then(|seat| seat.keyboard());
                let keys = keyboard.map_or(gdk::ModifierType::empty(), |it| it.modifier_state());
                if keys.contains(gdk::ModifierType::CONTROL_MASK) {
                    player.borrow().toggle_solo(channel);
                } else {
                    player.borrow().toggle_mute(channel);
                }
                changed();
            }
        ));
        add_menu(&widget, player, channel, changed);
        Self {
            widget,
            wave,
            note,
            sample,
            speaker,
            channel,
        }
    }

    pub fn show(&self, player: &Player, moment: &Moment) {
        let is_muted = player.muted() >> self.channel & 1 == 1;
        self.widget.set_active(is_muted);
        self.speaker.set_icon_name(Some(if is_muted {
            "audio-volume-muted-symbolic"
        } else {
            "audio-volume-high-symbolic"
        }));
        let (sample, note) = moment
            .channels
            .get(self.channel)
            .copied()
            .unwrap_or_default();
        if !player.is_module() {
            self.note.set_label(&notes::midi(note));
        } else if let Some(slot) = sample.checked_sub(1) {
            let name = player
                .about
                .samples
                .get(usize::from(slot))
                .map_or("", String::as_str);
            self.note.set_label(&notes::tracker(note));
            self.sample.set_label(&format!("{sample} {name}"));
        } else {
            self.note.set_label("");
            self.sample.set_label("");
        }
        self.wave.queue_draw();
    }
}

/// Where the wave rises through zero, which holds it still.
fn start(samples: &[i8]) -> usize {
    let last = samples.len().saturating_sub(WAVE);
    let mut pairs = samples.windows(2).take(last);
    pairs
        .position(|pair| pair[0] < 0 && pair[1] >= 0)
        .unwrap_or(last)
}

fn add_menu(
    widget: &gtk::ToggleButton,
    player: &Rc<RefCell<Rc<Player>>>,
    channel: usize,
    changed: impl Fn() + Clone + 'static,
) {
    let menu = gio::Menu::new();
    let actions = gio::SimpleActionGroup::new();
    let choices: [(&str, &str, Act); 3] = [
        ("mute", "Mute or Unmute", Player::toggle_mute),
        ("solo", "Play Only This Channel", Player::toggle_solo),
        ("all", "Play All Channels", |player, _| player.mute(0)),
    ];
    for (name, label, act) in choices {
        menu.append(Some(label), Some(&format!("channel.{name}")));
        let action = gio::SimpleAction::new(name, None);
        let (player, changed) = (player.clone(), changed.clone());
        action.connect_activate(move |_, _| {
            act(&player.borrow(), channel);
            changed();
        });
        actions.add_action(&action);
    }
    widget.insert_action_group("channel", Some(&actions));
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_has_arrow(false);
    popover.set_parent(widget);
    widget.connect_destroy(glib::clone!(
        #[weak]
        popover,
        move |_| popover.unparent()
    ));
    let keys = gtk::ShortcutController::new();
    keys.add_shortcut(gtk::Shortcut::new(
        Some(gtk::AlternativeTrigger::new(
            gtk::KeyvalTrigger::new(gdk::Key::F10, gdk::ModifierType::SHIFT_MASK),
            gtk::KeyvalTrigger::new(gdk::Key::Menu, gdk::ModifierType::empty()),
        )),
        Some(gtk::CallbackAction::new(glib::clone!(
            #[weak]
            popover,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                popover.set_pointing_to(None);
                popover.popup();
                glib::Propagation::Stop
            }
        ))),
    ));
    widget.add_controller(keys);
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    click.connect_pressed(move |_, _, x, y| {
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        popover.popup();
    });
    widget.add_controller(click);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_starts_where_it_rises() {
        let mut samples = [5_i8; WAVE * 2];
        samples[10] = -5;
        assert_eq!(start(&samples), 10);
        assert_eq!(start(&[0; WAVE * 2]), WAVE, "silence shows the newest");
    }
}
