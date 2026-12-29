//! Keys that work anywhere in a page.

use gtk::prelude::*;
use gtk::{gdk, glib};

/// The arrows step through a page, where they would have moved the focus.
pub fn arrow(page: &impl IsA<gtk::Widget>, key: gdk::Key, act: impl Fn() + 'static) {
    add(page, gtk::ShortcutScope::Local, key, act);
}

/// Unless the widget with the focus uses it first.
pub fn space(page: &impl IsA<gtk::Widget>, act: impl Fn() + 'static) {
    add(page, gtk::ShortcutScope::Managed, gdk::Key::space, act);
}

fn add(
    page: &impl IsA<gtk::Widget>,
    scope: gtk::ShortcutScope,
    key: gdk::Key,
    act: impl Fn() + 'static,
) {
    let keys = gtk::ShortcutController::new();
    keys.set_scope(scope);
    keys.add_shortcut(gtk::Shortcut::new(
        Some(gtk::KeyvalTrigger::new(key, gdk::ModifierType::empty())),
        Some(gtk::CallbackAction::new(move |_, _| {
            act();
            glib::Propagation::Stop
        })),
    ));
    page.add_controller(keys);
}

/// So the space bar works as soon as the window opens.
pub fn take_focus(widget: &impl IsA<gtk::Widget>) {
    widget.connect_map(|widget| {
        widget.grab_focus();
    });
}
