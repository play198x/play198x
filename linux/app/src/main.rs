//! Play198x for Linux.

mod archive;
mod canvas;
mod details;
mod film;
mod help;
mod keys;
mod media;
mod news;
mod pattern;
mod picture;
mod strip;
mod tune;
mod window;

use std::cell::Cell;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

type Act = fn(&adw::Application);

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("io.github.play198x.Play198x")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_startup(|app| {
        let style = gtk::CssProvider::new();
        style.load_from_string(include_str!("style.css"));
        if let Some(display) = gdk::Display::default() {
            let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
            gtk::style_context_add_provider_for_display(&display, &style, priority);
        }
        app.set_accels_for_action("win.open", &["<Control>o"]);
        let actions: [(&str, Act); 4] = [
            ("help", |app| help::show(app, None)),
            ("shortcuts", |app| help::show(app, Some(help::SHORTCUTS))),
            ("about", window::about),
            ("quit", |app| app.quit()),
        ];
        for (name, act) in actions {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak]
                app,
                move |_, _| act(&app)
            ));
            app.add_action(&action);
        }
        news::set_up(app);
        app.set_accels_for_action("app.help", &["F1"]);
        app.set_accels_for_action("app.shortcuts", &["<Control>question"]);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.set_accels_for_action("window.close", &["<Control>w"]);
        app.set_accels_for_action("win.details", &["F9"]);
        app.set_accels_for_action("win.previous-song", &["<Control>Left"]);
        app.set_accels_for_action("win.next-song", &["<Control>Right"]);
    });
    app.connect_activate(|app| {
        window::empty(app);
    });
    app.connect_open(|app, files, _| {
        window::open_all(app, files.iter().cloned(), app.active_window());
    });
    // Only the first copy gets here. Later ones hand it their files.
    let is_first = Cell::new(true);
    app.connect_window_added(move |app, _| {
        if is_first.take() {
            news::launched(app);
        }
    });
    app.run()
}
