//! Tells the reader about a newer version.

use adw::prelude::*;
use gtk::{gio, glib};
use play198x_linux::updates::{Launch, Memory, NoAnswer, look, now};

const PAGE: &str = "https://play198x.github.io/#linux";
const AUTOMATIC: &str = "check-automatically";

/// Add the menu's two actions.
pub fn set_up(app: &adw::Application) {
    let check = gio::SimpleAction::new("check-for-updates", None);
    check.connect_activate(glib::clone!(
        #[weak]
        app,
        move |_, _| {
            glib::spawn_future_local(async move {
                let hold = app.hold();
                let found = look().await;
                match found {
                    Ok(Some(version)) => tell(&app, &version).await,
                    Ok(None) => {
                        let version = env!("CARGO_PKG_VERSION");
                        let body = format!("Version {version} is the newest.");
                        say(&app, "Play198x Is Up to Date", &body).await;
                    }
                    Err(NoAnswer) => {
                        let body = "Check that you’re connected to the internet, then try again.";
                        say(&app, "Couldn’t Check for Updates", body).await;
                    }
                }
                drop(hold);
            });
        }
    ));
    app.add_action(&check);

    let is_automatic = Memory::open().is_automatic().to_variant();
    let automatic = gio::SimpleAction::new_stateful(AUTOMATIC, None, &is_automatic);
    automatic.connect_change_state(|action, state| {
        if let Some(state) = state {
            Memory::open().set_automatic(state.get().unwrap_or(false));
            action.set_state(state);
        }
    });
    app.add_action(&automatic);
}

/// Once the first window is up, look or ask if it's time to.
pub fn launched(app: &adw::Application) {
    let launch = Memory::open().launched(now());
    let app = app.clone();
    glib::spawn_future_local(async move {
        match launch {
            Launch::Nothing => (),
            Launch::Ask => ask(&app).await,
            Launch::Look => {
                let Ok(found) = look().await else {
                    return;
                };
                let is_news = Memory::open().found(found.as_deref(), now());
                if let Some(version) = found.filter(|_| is_news) {
                    tell(&app, &version).await;
                }
            }
        }
    });
}

async fn ask(app: &adw::Application) {
    let body = "Play198x can look for a new version once a week, and tell you when there is one. It asks our website for the newest version number, and sends nothing about you or your files.";
    let dialog = adw::AlertDialog::new(Some("Look for New Versions?"), Some(body));
    dialog.add_responses(&[("no", "_Not Now"), ("yes", "_Look Automatically")]);
    dialog.set_close_response("no");
    if show(app, dialog).await.as_deref() == Some("yes") {
        app.change_action_state(AUTOMATIC, &true.to_variant());
    }
}

async fn tell(app: &adw::Application, version: &str) {
    let body = format!(
        "You have version {}. You can download the new one from the website.",
        env!("CARGO_PKG_VERSION")
    );
    let heading = format!("Play198x {version} Is Available");
    let dialog = adw::AlertDialog::new(Some(&heading), Some(&body));
    dialog.add_responses(&[("later", "_Later"), ("open", "_Open Website")]);
    dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("open"));
    dialog.set_close_response("later");
    if show(app, dialog).await.as_deref() == Some("open") {
        let window = app.active_window();
        let _ = gtk::UriLauncher::new(PAGE)
            .launch_future(window.as_ref())
            .await;
    }
}

async fn say(app: &adw::Application, heading: &str, body: &str) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("close", "_Close");
    show(app, dialog).await;
}

/// The answer, or nothing if every window has gone.
async fn show(app: &adw::Application, dialog: adw::AlertDialog) -> Option<glib::GString> {
    // A file that is still opening has no window yet.
    for _ in 0..100 {
        if let Some(window) = app.active_window().filter(|it| it.is_visible()) {
            return Some(dialog.choose_future(Some(&window)).await);
        }
        glib::timeout_future(std::time::Duration::from_millis(100)).await;
    }
    None
}
