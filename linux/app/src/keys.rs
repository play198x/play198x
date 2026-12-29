//! Keys that work anywhere in a page.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

/// The arrows step through a page, where they would have moved the focus.
pub fn arrow(page: &impl IsA<gtk::Widget>, key: gdk::Key, act: impl Fn() + 'static) {
    add(page, gtk::ShortcutScope::Local, key, act);
}

/// Unless the widget with the focus uses it first. An archive's list would, so
/// it passes the key on with [`press_space`].
pub fn space(page: &impl IsA<gtk::Widget>, act: impl Fn() + Clone + 'static) {
    let toggle = gio::SimpleAction::new("toggle", None);
    let again = act.clone();
    toggle.connect_activate(move |_, _| again());
    let actions = gio::SimpleActionGroup::new();
    actions.add_action(&toggle);
    page.insert_action_group("page", Some(&actions));
    add(page, gtk::ShortcutScope::Managed, gdk::Key::space, act);
}

/// Do what the space bar does in `page`, if it does anything.
pub fn press_space(page: &gtk::Widget) {
    let _ = page.activate_action("page.toggle", None);
}

/// Take the space bar before `list` does.
pub fn space_from(list: &gtk::ListBox, act: impl Fn() + 'static) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::space {
            act();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    list.add_controller(keys);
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

/// So the space bar works as soon as the window opens. In an archive, the list
/// of files keeps the focus.
pub fn take_focus(widget: &impl IsA<gtk::Widget>) {
    widget.connect_map(|widget| {
        let focus = widget.root().and_then(|it| it.focus());
        if focus.is_none_or(|it| it.ancestor(gtk::ListBox::static_type()).is_none()) {
            widget.grab_focus();
        }
    });
}
