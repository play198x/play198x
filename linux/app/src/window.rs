//! One window for each file.

use adw::prelude::*;
use gtk::{gio, glib};
use play198x_app::open::{Opened, open as open_bytes};
use play198x_linux::player::Player;
use play198x_linux::sound::SAMPLE_RATE;

use crate::{details, film, picture, tune};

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
        .title("Open a File")
        .description(
            "Music, pictures and animations from the Amiga, Spectrum, C64, Atari ST and more.",
        )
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
            Ok((bytes, _)) => {
                // An animation takes a moment, because every frame is checked.
                let name = name.clone();
                gio::spawn_blocking(move || open_bytes(bytes.to_vec(), &name, SAMPLE_RATE))
                    .await
                    .unwrap_or_else(|_| Err("Something went wrong inside Play198x.".to_owned()))
            }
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
    // The page, what goes beside it, and how much room the two need.
    let (page, beside, room) = match opened {
        Ok(Opened::Tune(song)) => {
            let player = Player::new(*song);
            // Room for every channel in one row, with the details beside them.
            let is_wide = player.about.channels > 4;
            if is_wide {
                window.set_default_size(1000, 600);
            }
            let details = details::Details::new(&player);
            let beside = details.widget.clone();
            let page = tune::page(window, name, player, details);
            (page, beside, if is_wide { 920.0 } else { 640.0 })
        }
        Ok(Opened::Picture {
            image,
            motion,
            format,
            probable,
        }) => {
            let format = format.to_string_lossy();
            let picture = picture::Picture {
                image: &image,
                motion,
                format: &format,
                is_guess: probable,
            };
            let (page, beside) = picture::page(name, picture);
            (page, beside, 800.0)
        }
        Ok(Opened::Animation(animation)) => {
            let (page, beside) = film::page(name, *animation);
            (page, beside, 800.0)
        }
        Ok(Opened::Archive(_)) => {
            let message = "Play198x for Linux can’t look inside archives yet.";
            return refuse(window, &header, name, message);
        }
        Err(message) => return refuse(window, &header, name, &message),
    };
    let split = adw::OverlaySplitView::builder()
        .sidebar_position(gtk::PackType::End)
        .min_sidebar_width(240.0)
        .max_sidebar_width(320.0)
        .sidebar(&beside)
        .content(&page)
        .build();
    add_details_button(window, &header, &split, room);
    window.set_content(Some(&view(&header, &split)));
}

fn refuse(window: &adw::ApplicationWindow, header: &adw::HeaderBar, name: &str, message: &str) {
    let page = adw::StatusPage::builder()
        .icon_name("dialog-question-symbolic")
        .title("Can’t Open This File")
        .description(glib::markup_escape_text(&format!("{name}: {message}")))
        .build();
    window.set_content(Some(&view(header, &page)));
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
        // Room for a 320-pixel picture at twice its size, beside its details.
        .default_width(900)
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
                let dialog = gtk::FileDialog::builder().title("Open a File").build();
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
