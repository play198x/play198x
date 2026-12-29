//! One window for each file the reader opens.

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use play198x_app::open::{Opened, open as open_bytes};
use play198x_linux::player::Player;
use play198x_linux::sound::SAMPLE_RATE;

use crate::{archive, details, film, picture, tune};

/// The title of a window with no file in it yet.
const EMPTY: &str = "Play198x";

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
    window.set_title(Some(EMPTY));
    window.set_content(Some(&view(&header(), &page)));
    window.present();
}

/// Open each file in a window of its own, starting with `window` if that is
/// still empty.
pub fn open_all(
    app: &adw::Application,
    files: impl IntoIterator<Item = gio::File>,
    window: Option<gtk::Window>,
) {
    let mut reuse = window
        .filter(|it| it.title().as_deref() == Some(EMPTY))
        .and_downcast::<adw::ApplicationWindow>();
    for file in files {
        open(app, file, reuse.take());
    }
}

/// Open `file` in a window of its own, or in `reuse` if that is still empty.
fn open(app: &adw::Application, file: gio::File, reuse: Option<adw::ApplicationWindow>) {
    let app = app.clone();
    // So the app doesn't leave while it is still reading its only file.
    let hold = app.hold();
    glib::spawn_future_local(async move {
        let name = file.basename().map_or_else(
            || "this file".to_owned(),
            |it| it.to_string_lossy().into_owned(),
        );
        if let Some(window) = &reuse {
            window.set_title(Some(&name));
        }
        let opened = match file.load_contents_future().await {
            Ok((bytes, _)) => {
                gtk::RecentManager::default().add_item(&file.uri());
                // An animation takes a moment, because every frame is checked.
                let name = name.clone();
                gio::spawn_blocking(move || open_bytes(bytes.to_vec(), &name, SAMPLE_RATE))
                    .await
                    .unwrap_or_else(|_| Err(WENT_WRONG.to_owned()))
            }
            Err(error) => Err(error.message().to_owned()),
        };
        let is_new = reuse.is_none();
        let window = reuse.unwrap_or_else(|| window(&app));
        window.set_title(Some(&name));
        fill(&window, &name, opened);
        // One that is already there may be behind another on purpose.
        if is_new {
            window.present();
        }
        drop(hold);
    });
}

/// Shown when the code that opens files panics.
pub const WENT_WRONG: &str = "Something went wrong inside Play198x.";

fn fill(window: &adw::ApplicationWindow, name: &str, opened: Result<Opened, String>) {
    clear(window);
    let header = header();
    header.pack_start(
        &gtk::Button::builder()
            .label("Open…")
            .action_name("win.open")
            .tooltip_text("Open another file (Ctrl+O)")
            .build(),
    );
    if opened.is_ok() {
        let details = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-right-symbolic")
            .tooltip_text("Details (F9)")
            .action_name("win.details")
            .build();
        header.pack_end(&details);
    }
    let content = match opened {
        Ok(Opened::Archive(archive)) => {
            // Room for the files, eight channels and the details.
            window.set_default_size(1200, 640);
            let (page, files) = archive::page(window, archive);
            let files_button = gtk::ToggleButton::builder()
                .icon_name("sidebar-show-symbolic")
                .tooltip_text("Files")
                .build();
            header.pack_start(&files_button);
            let split = adw::OverlaySplitView::builder()
                .min_sidebar_width(200.0)
                .max_sidebar_width(300.0)
                .sidebar(&files)
                .content(&page)
                .build();
            split
                .bind_property("show-sidebar", &files_button, "active")
                .bidirectional()
                .sync_create()
                .build();
            collapsing(&split, 640.0)
        }
        opened => {
            if let Ok(Opened::Tune(song)) = &opened
                && song.about.channels > MANY
            {
                window.set_default_size(1000, 600);
            }
            file(window, name, opened, true)
        }
    };
    // Or it hands the focus to its first button once the old page has gone.
    gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
    window.set_content(Some(&view(&header, &content)));
}

/// More channels than fit in a row beside the details in a narrow window.
const MANY: u8 = 4;

/// Forget what the last file added to the window.
pub fn clear(window: &adw::ApplicationWindow) {
    for action in ["details", "previous-song", "next-song"] {
        window.remove_action(action);
    }
}

/// One file, with its details beside it, or why it can't be shown.
pub fn file(
    window: &adw::ApplicationWindow,
    name: &str,
    opened: Result<Opened, String>,
    shows_details: bool,
) -> gtk::Widget {
    // The page, what goes beside it, and how much room the two need.
    let (page, beside, room) = match opened {
        Ok(Opened::Tune(song)) => {
            let player = Player::new(*song);
            let room = if player.about.channels > MANY {
                880.0
            } else {
                640.0
            };
            let details = details::Details::new(&player);
            let beside = details.widget.clone();
            (tune::page(window, name, player, details), beside, room)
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
        // Opening the archive listed what is in here instead.
        Ok(Opened::Archive(_)) => return refusal(name, "There are too many files in here."),
        Err(message) => return refusal(name, &message),
    };
    let split = adw::OverlaySplitView::builder()
        .sidebar_position(gtk::PackType::End)
        .min_sidebar_width(240.0)
        .max_sidebar_width(320.0)
        .sidebar(&beside)
        .content(&page)
        .build();
    split.set_show_sidebar(shows_details);
    window.add_action(&gio::PropertyAction::new("details", &split, "show-sidebar"));
    collapsing(&split, room)
}

/// Whether the reader has the details open beside `file`, if there was room to
/// choose.
pub fn shows_details(file: &gtk::Widget) -> Option<bool> {
    let split = split(file)?;
    (!split.is_collapsed()).then(|| split.shows_sidebar())
}

/// The page in what [`file`] returned, without its details.
pub fn page(file: &gtk::Widget) -> Option<gtk::Widget> {
    split(file)?.content()
}

fn split(file: &gtk::Widget) -> Option<adw::OverlaySplitView> {
    let bin = file.downcast_ref::<adw::BreakpointBin>()?;
    bin.child()?.downcast().ok()
}

fn refusal(name: &str, message: &str) -> gtk::Widget {
    adw::StatusPage::builder()
        .icon_name("dialog-question-symbolic")
        .title("Can’t Open This File")
        .description(glib::markup_escape_text(&format!("{name}: {message}")))
        .build()
        .upcast()
}

/// Put the sidebar over the page rather than beside it, once there isn't room
/// for both.
fn collapsing(split: &adw::OverlaySplitView, room: f64) -> gtk::Widget {
    let narrow = adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        room,
        adw::LengthUnit::Sp,
    );
    let breakpoint = adw::Breakpoint::new(narrow);
    breakpoint.add_setter(split, "collapsed", Some(&true.to_value()));
    let bin = adw::BreakpointBin::builder()
        .width_request(340)
        .height_request(260)
        .child(split)
        .build();
    bin.add_breakpoint(breakpoint);
    bin.upcast()
}

/// A header with the app's menu in it.
fn header() -> adw::HeaderBar {
    let help = gio::Menu::new();
    help.append(Some("_Keyboard Shortcuts"), Some("app.shortcuts"));
    help.append(Some("_Help"), Some("app.help"));
    help.append(Some("_About Play198x"), Some("app.about"));
    let menu = gio::Menu::new();
    menu.append(Some("_Open…"), Some("win.open"));
    let updates = gio::Menu::new();
    updates.append(Some("Check for _Updates"), Some("app.check-for-updates"));
    updates.append(
        Some("Check _Automatically"),
        Some("app.check-automatically"),
    );
    menu.append_section(None, &updates);
    menu.append_section(None, &help);
    let header = adw::HeaderBar::new();
    header.pack_end(
        &gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main Menu")
            .primary(true)
            .menu_model(&menu)
            .build(),
    );
    header
}

pub fn about(app: &adw::Application) {
    adw::AboutDialog::builder()
        .application_name("Play198x")
        .application_icon("io.github.play198x.Play198x")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("Plays and shows music, pictures and animations from 1980s and 1990s computers.")
        .website("https://play198x.github.io")
        .issue_url("https://github.com/play198x/play198x/issues")
        .license_type(gtk::License::Gpl20)
        .build()
        .present(app.active_window().as_ref());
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
                    let files: Vec<_> = files.iter().flatten().collect();
                    open_all(&app, files, Some(window.upcast()));
                }
            });
        }
    ));
    window.add_action(&open_action);

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop.connect_drop(glib::clone!(
        #[weak]
        app,
        #[weak]
        window,
        #[upgrade_or]
        false,
        move |_, files, _, _| {
            let files = files.get::<gdk::FileList>().map(|it| it.files());
            open_all(&app, files.unwrap_or_default(), Some(window.upcast()));
            true
        }
    ));
    window.add_controller(drop);
    window
}
