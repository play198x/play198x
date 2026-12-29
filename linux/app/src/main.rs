//! Play198x for Linux.

mod archive;
mod canvas;
mod details;
mod film;
mod keys;
mod pattern;
mod picture;
mod strip;
mod tune;
mod window;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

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
        app.set_accels_for_action("window.close", &["<Control>w"]);
        app.set_accels_for_action("win.details", &["F9"]);
        app.set_accels_for_action("win.previous-song", &["<Control>Left"]);
        app.set_accels_for_action("win.next-song", &["<Control>Right"]);
    });
    app.connect_activate(|app| {
        window::empty(app);
    });
    app.connect_open(|app, files, _| {
        for file in files {
            window::open(app, file.clone(), None);
        }
    });
    app.run()
}
