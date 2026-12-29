//! Play198x for Linux. So far, one window that plays one tune and shows how
//! far behind the speaker is.

mod window;

use adw::prelude::*;
use gtk::{gio, glib};

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("io.github.play198x.Play198x")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(|app| window::show(app, None));
    app.connect_open(|app, files, _| {
        for file in files {
            window::show(app, Some(file));
        }
    });
    app.run()
}
