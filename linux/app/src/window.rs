//! One window for each file.

use adw::prelude::*;
use gtk::{gio, glib};
use play198x_app::open::{Opened, open as open_bytes};
use play198x_linux::player::Player;
use play198x_linux::sound::SAMPLE_RATE;

use crate::{details, tune};

/// A window that asks for a file.
pub fn empty(app: &adw::Application) {
    let button = gtk::Button::builder()
        .label("Open…")
        .action_name("win.open")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let page = adw::StatusPage::builder()
        .icon_name("folder-music-symbolic")
        .title("Open a Tune")
        .description("Music from the Amiga, Spectrum, C64, NES and more.")
        .child(&button)
        .build();
    let window = window(app);
    window.set_title(Some("Play198x"));
    window.set_content(Some(&view(&adw::HeaderBar::new(), &page)));
    window.present();
}

/// Open `file` in a window of its own, or in `reuse` if that is still empty.
pub fn open(app: &adw::Application, file: gio::File, reuse: Option<adw::ApplicationWindow>) {
    let app = app.clone();
    // So the app doesn't leave while it is still reading its only file.
    let hold = app.hold();
    glib::spawn_future_local(async move {
        let name = file.basename().map_or_else(
            || "this file".to_owned(),
            |it| it.to_string_lossy().into_owned(),
        );
        let opened = match file.load_contents_future().await {
            Ok((bytes, _)) => open_bytes(bytes.to_vec(), &name, SAMPLE_RATE),
            Err(error) => Err(error.message().to_owned()),
        };
        let window = reuse.unwrap_or_else(|| window(&app));
        window.set_title(Some(&name));
        fill(&window, &name, opened);
        window.present();
        drop(hold);
    });
}

fn fill(window: &adw::ApplicationWindow, name: &str, opened: Result<Opened, String>) {
    let header = adw::HeaderBar::new();
    header.pack_start(
        &gtk::Button::builder()
            .label("Open…")
            .action_name("win.open")
            .tooltip_text("Open another file (Ctrl+O)")
            .build(),
    );
    let message = match opened {
        Ok(Opened::Tune(song)) => {
            let player = Player::new(*song);
            // Room for every channel in one row, with the details beside them.
            let is_wide = player.about.channels > 4;
            if is_wide {
                window.set_default_size(1000, 600);
            }
            let details = details::Details::new(&player);
            let split = adw::OverlaySplitView::builder()
                .sidebar_position(gtk::PackType::End)
                .min_sidebar_width(240.0)
                .max_sidebar_width(320.0)
                .sidebar(&details.widget)
                .build();
            split.set_content(Some(&tune::page(window, name, player, details)));
            add_details_button(window, &header, &split, if is_wide { 920.0 } else { 640.0 });
            window.set_content(Some(&view(&header, &split)));
            return;
        }
        Ok(Opened::Picture { .. } | Opened::Animation(_)) => {
            "Play198x for Linux can’t show pictures yet.".to_owned()
        }
        Ok(Opened::Archive(_)) => "Play198x for Linux can’t look inside archives yet.".to_owned(),
        Err(message) => message,
    };
    let page = adw::StatusPage::builder()
        .icon_name("dialog-question-symbolic")
        .title("Can’t Open This File")
        .description(glib::markup_escape_text(&format!("{name}: {message}")))
        .build();
    window.set_content(Some(&view(&header, &page)));
}

fn add_details_button(
    window: &adw::ApplicationWindow,
    header: &adw::HeaderBar,
    split: &adw::OverlaySplitView,
    narrow: f64,
) {
    let button = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-right-symbolic")
        .tooltip_text("Details (F9)")
        .build();
    split
        .bind_property("show-sidebar", &button, "active")
        .bidirectional()
        .sync_create()
        .build();
    header.pack_end(&button);
    window.add_action(&gio::PropertyAction::new("details", split, "show-sidebar"));

    // Over the tune rather than beside it, once there isn't room for both.
    let narrow = adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        narrow,
        adw::LengthUnit::Sp,
    );
    let breakpoint = adw::Breakpoint::new(narrow);
    breakpoint.add_setter(split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);
}

fn view(header: &adw::HeaderBar, content: &impl IsA<gtk::Widget>) -> adw::ToolbarView {
    let view = adw::ToolbarView::builder().content(content).build();
    view.add_top_bar(header);
    view
}

fn window(app: &adw::Application) -> adw::ApplicationWindow {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .default_width(860)
        .default_height(600)
        .width_request(360)
        .height_request(320)
        .build();
    let open_action = gio::SimpleAction::new("open", None);
    open_action.connect_activate(glib::clone!(
        #[weak]
        app,
        #[weak]
        window,
        move |_, _| {
            glib::spawn_future_local(async move {
                let dialog = gtk::FileDialog::builder().title("Open a Tune").build();
                // The only error is that the reader changed their mind.
                if let Ok(files) = dialog.open_multiple_future(Some(&window)).await {
                    let mut reuse =
                        (window.title().as_deref() == Some("Play198x")).then_some(window);
                    for file in files.iter::<gio::File>().flatten() {
                        open(&app, file, reuse.take());
                    }
                }
            });
        }
    ));
    window.add_action(&open_action);
    window
}
