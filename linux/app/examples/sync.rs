//! Checks by eye and ear that the display matches the sound.
//!
//! It clicks about once a second and flashes with each click. Move the number
//! until they match: the further it is from zero, the more the delay this
//! computer reports is out.
//!
//! cargo run --release --example sync [-- <a module to use instead>]
#![allow(clippy::unwrap_used)]

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{gio, glib};
use play198x_app::open::{Opened, open};
use play198x_app::song::Source;
use play198x_app::tune::{Moment, Transport};
use play198x_linux::click;
use play198x_linux::sound::{Reading, SAMPLE_RATE, Sound};

fn main() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("io.github.play198x.SyncCheck")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(|app| show(app, None));
    app.connect_open(|app, files, _| show(app, files.first()));
    app.run()
}

/// How often to ask the server where the speaker is.
const ASK_EVERY: Duration = Duration::from_millis(250);

struct Player {
    transport: Arc<Transport>,
    /// Waiting for the first press of Play.
    source: Cell<Option<Source>>,
    sound: OnceCell<Sound>,
    reading: Cell<Option<Reading>>,
    playing: Cell<bool>,
    /// A press of Play or Pause is on its way to the server.
    busy: Cell<bool>,
    /// Milliseconds to add to the reported delay, set by ear.
    nudge: Cell<f64>,
    /// What the display last showed, kept while paused.
    shown: Cell<Moment>,
    /// The song flashes on its clicks, or on each row of any other module.
    is_check: bool,
}

impl Player {
    fn delay(&self) -> Option<u64> {
        let delay = self
            .sound
            .get()?
            .delay(&self.reading.get()?, Instant::now());
        let nudge = self.nudge.get() * f64::from(SAMPLE_RATE) / 1_000.0;
        Some((delay as f64 + nudge).max(0.0) as u64)
    }

    async fn toggle(&self) -> Result<(), pulseaudio::ClientError> {
        let sound = match (self.sound.get(), self.source.take()) {
            (Some(sound), _) => sound,
            (None, Some(source)) => {
                let sound = Sound::open(source, self.transport.clone()).await?;
                self.sound.get_or_init(|| sound)
            }
            (None, None) => return Err(pulseaudio::ClientError::Disconnected),
        };
        if self.playing.get() {
            sound.pause().await?;
            self.playing.set(false);
        } else {
            self.transport.set_playing(true);
            sound.play().await?;
            self.reading.set(Some(sound.read().await?));
            self.playing.set(true);
        }
        Ok(())
    }
}

/// Open `file`, or the built-in click.
fn show(app: &adw::Application, file: Option<&gio::File>) {
    let name = file.map_or_else(
        || "Sync check".to_owned(),
        |file| {
            file.basename()
                .map_or_else(String::new, |it| it.to_string_lossy().into_owned())
        },
    );
    let bytes = match file.map(|file| file.load_contents(gio::Cancellable::NONE)) {
        None => Ok(click::module()),
        Some(Ok((bytes, _))) => Ok(bytes.to_vec()),
        Some(Err(error)) => Err(error.to_string()),
    };
    let content = match bytes.and_then(|bytes| open(bytes, &name, SAMPLE_RATE)) {
        Ok(Opened::Tune(song)) => {
            let title = if song.about.title.is_empty() {
                name.clone()
            } else {
                song.about.title.clone()
            };
            let player = Rc::new(Player {
                transport: Arc::new(Transport::new(&song, SAMPLE_RATE)),
                source: Cell::new(Some(song.source)),
                sound: OnceCell::new(),
                reading: Cell::new(None),
                playing: Cell::new(false),
                busy: Cell::new(false),
                nudge: Cell::new(0.0),
                shown: Cell::new(Moment::default()),
                is_check: file.is_none(),
            });
            tune(&title, &player).upcast::<gtk::Widget>()
        }
        Ok(_) => problem("This version only plays tunes."),
        Err(message) => problem(&message),
    };

    let bar = adw::HeaderBar::new();
    let opener = gtk::Button::with_label("Open…");
    bar.pack_start(&opener);
    let view = adw::ToolbarView::builder().content(&content).build();
    view.add_top_bar(&bar);
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(&name)
        .default_width(480)
        .default_height(560)
        .content(&view)
        .build();
    opener.connect_clicked(glib::clone!(
        #[weak]
        app,
        #[weak]
        window,
        move |_| {
            glib::spawn_future_local(async move {
                let chosen = gtk::FileDialog::new().open_future(Some(&window)).await;
                if let Ok(file) = chosen {
                    show(&app, Some(&file));
                }
            });
        }
    ));
    window.present();
}

fn problem(message: &str) -> gtk::Widget {
    adw::StatusPage::builder()
        .icon_name("dialog-warning-symbolic")
        .title("Can’t Play This File")
        .description(glib::markup_escape_text(message))
        .build()
        .upcast()
}

fn tune(title: &str, player: &Rc<Player>) -> gtk::Box {
    let heading = gtk::Label::builder()
        .label(title)
        .wrap(true)
        .css_classes(["title-1"])
        .build();
    let play = gtk::Button::builder()
        .label("Play")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    // So the space bar plays as soon as the window opens.
    play.connect_map(|play| {
        play.grab_focus();
    });
    let flash = gtk::DrawingArea::builder()
        .content_width(140)
        .content_height(140)
        .build();
    flash.set_draw_func(glib::clone!(
        #[strong]
        player,
        move |area, cairo, width, height| {
            let moment = player.shown.get();
            let lit = player.playing.get()
                && if player.is_check {
                    moment.elapsed > 0 && moment.row.is_multiple_of(click::ROWS)
                } else {
                    moment.row.is_multiple_of(4)
                };
            let colour = area.color();
            let alpha = if lit { 1.0 } else { 0.12 };
            cairo.set_source_rgba(
                colour.red().into(),
                colour.green().into(),
                colour.blue().into(),
                alpha,
            );
            let (x, y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
            cairo.arc(x, y, x.min(y) - 4.0, 0.0, std::f64::consts::TAU);
            // Cairo keeps any error to itself, and there is nothing to do about one.
            let _ = cairo.fill();
        }
    ));
    let place = gtk::Label::builder().css_classes(["numeric"]).build();
    let delay = gtk::Label::builder()
        .css_classes(["numeric"])
        .wrap(true)
        .build();

    let nudge = adw::SpinRow::with_range(-1_000.0, 1_000.0, 10.0);
    nudge.set_value(0.0); // It starts at the bottom of its range otherwise.
    nudge.set_title("Move the flash later by");
    nudge.set_subtitle("Milliseconds. Set it so the flash matches the click.");
    nudge.connect_value_notify(glib::clone!(
        #[strong]
        player,
        move |row| player.nudge.set(row.value())
    ));
    let settings = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    settings.append(&nudge);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    content.append(&heading);
    content.append(&play);
    content.append(&flash);
    content.append(&place);
    content.append(&delay);
    content.append(&settings);

    let failure: Rc<RefCell<Option<String>>> = Rc::default();
    play.connect_clicked(glib::clone!(
        #[strong]
        player,
        #[strong]
        failure,
        move |button| {
            if player.busy.replace(true) {
                return;
            }
            let (player, failure, button) = (player.clone(), failure.clone(), button.clone());
            glib::spawn_future_local(async move {
                if let Err(error) = player.toggle().await {
                    player.playing.set(false);
                    failure.replace(Some(format!("The sound couldn’t start. {error}.")));
                } else {
                    failure.replace(None);
                }
                button.set_label(if player.playing.get() {
                    "Pause"
                } else {
                    "Play"
                });
                player.busy.set(false);
            });
        }
    ));

    ask(player, &content);
    content.add_tick_callback(glib::clone!(
        #[strong]
        player,
        move |_, _| {
            if player.playing.get()
                && let Some(behind) = player.delay()
            {
                player.shown.set(player.transport.moment(behind));
            }
            let moment = player.shown.get();
            let time = player.transport.time(moment).as_secs();
            place.set_label(&format!(
                "{}:{:02}   position {}, row {:02}",
                time / 60,
                time % 60,
                moment.order,
                moment.row
            ));
            let reading = player.reading.get();
            delay.set_label(&failure.borrow().clone().unwrap_or_else(|| {
                reading.map_or_else(
                    || "Press Play to measure the delay.".to_owned(),
                    |it| {
                        format!(
                            "The speaker is {} ms behind: {} ms waiting to play, {} ms in the device.",
                            (it.waiting + it.device).as_millis(),
                            it.waiting.as_millis(),
                            it.device.as_millis()
                        )
                    },
                )
            }));
            flash.queue_draw();
            glib::ControlFlow::Continue
        }
    ));
    content
}

/// Keep the reading fresh while a tune plays, until its window closes.
fn ask(player: &Rc<Player>, content: &gtk::Box) {
    let (player, content) = (Rc::downgrade(player), content.downgrade());
    glib::spawn_future_local(async move {
        loop {
            glib::timeout_future(ASK_EVERY).await;
            let (Some(player), Some(_)) = (player.upgrade(), content.upgrade()) else {
                return;
            };
            if player.playing.get()
                && let Some(sound) = player.sound.get()
                && let Ok(reading) = sound.read().await
            {
                player.reading.set(Some(reading));
            }
        }
    });
}
