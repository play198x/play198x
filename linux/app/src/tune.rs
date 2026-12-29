//! A tune's controls, its channels and its pattern.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use play198x_core::probe::Format;
use play198x_linux::names::clock;
use play198x_linux::player::Player;

use crate::details::Details;
use crate::pattern::{GAP, GUTTER, Pattern};
use crate::strip::Strip;
use crate::{keys, media};

/// How long the slider must rest before the tune follows it.
const SETTLE: Duration = Duration::from_millis(120);
/// How often to look for the end of the song.
const LOOK: Duration = Duration::from_millis(50);
/// How many looks go by between questions to the sound server.
const ASK: u32 = 5;

struct Page {
    /// Shared with the drawing, which follows whichever song is playing.
    player: Rc<RefCell<Rc<Player>>>,
    play: gtk::Button,
    elapsed: gtk::Label,
    length: gtk::Label,
    slider: gtk::Scale,
    progress: gtk::ProgressBar,
    place: gtk::Label,
    problem: gtk::Label,
    songs: gtk::DropDown,
    previous: gio::SimpleAction,
    next: gio::SimpleAction,
    strips: RefCell<Vec<Strip>>,
    pattern: RefCell<Option<Pattern>>,
    details: Details,
    title: String,
    content: gtk::Box,
    is_ticking: Cell<bool>,
    /// Where the slider has been put, until the tune gets there.
    target: Cell<Option<f64>>,
    moves: Cell<u32>,
    song_problem: RefCell<Option<String>>,
}

pub fn page(
    window: &adw::ApplicationWindow,
    file_name: &str,
    player: Rc<Player>,
    details: Details,
) -> gtk::Widget {
    let about = &player.about;
    // The names in an `.ay` file belong to its songs, not to the whole file, so
    // the song menu shows them when there are several.
    let names_songs = player.format == Format::Ay && about.songs.len() > 1;
    let title = if about.title.is_empty() || names_songs {
        file_name
    } else {
        &about.title
    };
    let heading = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .selectable(true)
        .can_focus(false)
        .css_classes(["title-2"])
        .build();
    let numeric = || {
        gtk::Label::builder()
            .css_classes(["numeric", "dim-label"])
            .build()
    };
    let slider = gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        0.0,
        about.duration.map_or(0.1, |it| it.as_secs_f64().max(0.1)),
        5.0,
    );
    slider.set_hexpand(true);
    slider.set_visible(player.can_seek());
    slider.update_property(&[gtk::accessible::Property::Label("Time")]);
    let progress = gtk::ProgressBar::builder()
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    progress.update_property(&[gtk::accessible::Property::Label("Time")]);
    let place = numeric();
    place.set_xalign(0.0);
    place.set_visible(player.is_module());
    let play = gtk::Button::builder()
        .icon_name("media-playback-start-symbolic")
        .valign(gtk::Align::Center)
        .width_request(52)
        .height_request(52)
        .css_classes(["circular", "suggested-action"])
        .build();
    let names: Vec<_> = about
        .songs
        .iter()
        .enumerate()
        .map(|(index, name)| {
            if name.is_empty() {
                format!("Song {} of {}", index + 1, about.songs.len())
            } else {
                format!("{}. {name}", index + 1)
            }
        })
        .collect();
    let songs = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
    songs.set_hexpand(true);
    songs.set_selected(player.index as u32);
    songs.update_property(&[gtk::accessible::Property::Label("Song")]);

    let page = Rc::new(Page {
        player: Rc::new(RefCell::new(player.clone())),
        play,
        elapsed: numeric(),
        length: numeric(),
        slider,
        progress,
        place,
        problem: gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .visible(false)
            .css_classes(["error"])
            .build(),
        songs,
        previous: gio::SimpleAction::new("previous-song", None),
        next: gio::SimpleAction::new("next-song", None),
        strips: RefCell::default(),
        pattern: RefCell::default(),
        details,
        title: title.to_owned(),
        content: gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build(),
        is_ticking: Cell::default(),
        target: Cell::default(),
        moves: Cell::default(),
        song_problem: RefCell::default(),
    });
    page.lay_out(&heading, &player);
    page.connect(window);
    page.show_song();
    watch(&page);
    page.content.clone().upcast()
}

impl Page {
    fn lay_out(self: &Rc<Self>, heading: &gtk::Label, player: &Player) {
        let time = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        time.append(&self.elapsed);
        time.append(&self.slider);
        time.append(&self.progress);
        time.append(&self.length);
        let words = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        words.append(heading);
        words.append(&time);
        words.append(&self.place);
        words.append(&self.problem);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        top.append(&self.play);
        top.append(&words);
        self.content.append(&top);

        if player.about.songs.len() > 1 {
            let button = |icon, tip, action| {
                gtk::Button::builder()
                    .icon_name(icon)
                    .tooltip_text(tip)
                    .action_name(action)
                    .build()
            };
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            row.append(&button(
                "media-skip-backward-symbolic",
                "Previous song (Ctrl+Left)",
                "win.previous-song",
            ));
            row.append(&self.songs);
            row.append(&button(
                "media-skip-forward-symbolic",
                "Next song (Ctrl+Right)",
                "win.next-song",
            ));
            self.content.append(&row);
        }

        let is_module = player.is_module();
        // The pattern's columns line up with a single row. Without one, more
        // than four channels wrap when the window is narrow.
        let single = gtk::Box::builder()
            .spacing(GAP)
            .homogeneous(true)
            .margin_start(if is_module { GUTTER } else { 0 })
            .vexpand(!is_module)
            .build();
        let channels = u32::from(player.about.channels);
        // Two chips' channels wrap as two halves, and others wherever they fit.
        let halves: Vec<_> = (0..if channels == 8 { 2 } else { 0 })
            .map(|_| gtk::Box::builder().spacing(GAP).homogeneous(true).build())
            .collect();
        let wrapping = (!is_module && channels > 4).then(|| {
            gtk::FlowBox::builder()
                .column_spacing(GAP as u32)
                .row_spacing(GAP as u32)
                .homogeneous(true)
                .min_children_per_line(if halves.is_empty() { 4 } else { 1 })
                .max_children_per_line(if halves.is_empty() { channels } else { 2 })
                .selection_mode(gtk::SelectionMode::None)
                .vexpand(true)
                .build()
        });
        // The strip takes the focus, not the space around it.
        let wrap = |wrapping: &gtk::FlowBox, child: &gtk::Widget| {
            wrapping.append(
                &gtk::FlowBoxChild::builder()
                    .focusable(false)
                    .child(child)
                    .build(),
            );
        };
        if let Some(wrapping) = &wrapping {
            halves
                .iter()
                .for_each(|half| wrap(wrapping, half.upcast_ref()));
        }
        for channel in 0..usize::from(player.about.channels) {
            let page = Rc::downgrade(self);
            let strip = Strip::new(&self.player, channel, move || {
                if let Some(page) = page.upgrade() {
                    page.show();
                }
            });
            match (halves.get(channel / 4), &wrapping) {
                (Some(half), _) => half.append(&strip.widget),
                (None, Some(wrapping)) => wrap(wrapping, strip.widget.upcast_ref()),
                (None, None) => single.append(&strip.widget),
            }
            self.strips.borrow_mut().push(strip);
        }
        match &wrapping {
            Some(wrapping) => self.content.append(wrapping),
            None => self.content.append(&single),
        }
        let accent = self.strips.borrow().first().map(|strip| strip.wave.clone());
        if let Some(accent) = accent.filter(|_| is_module) {
            let pattern = Pattern::new(&self.player, accent.upcast());
            self.content.append(&pattern.widget);
            self.pattern.replace(Some(pattern));
        }
    }

    fn connect(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        self.play.connect_clicked(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |_| page.toggle()
        ));
        keys::take_focus(&self.play);
        keys::space(
            &self.content,
            glib::clone!(
                #[weak(rename_to = page)]
                self,
                move || page.toggle()
            ),
        );

        for (action, step) in [(&self.previous, -1), (&self.next, 1)] {
            action.connect_activate(glib::clone!(
                #[weak(rename_to = page)]
                self,
                move |_, _| {
                    let index = page.player().index.saturating_add_signed(step);
                    page.choose(index);
                }
            ));
            window.add_action(action);
        }
        self.songs.connect_selected_notify(glib::clone!(
            #[weak(rename_to = page)]
            self,
            move |songs| page.choose(songs.selected() as usize)
        ));
        self.slider.connect_change_value(glib::clone!(
            #[weak(rename_to = page)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _, value| {
                page.move_to(value);
                glib::Propagation::Proceed
            }
        ));
    }

    fn player(&self) -> Rc<Player> {
        self.player.borrow().clone()
    }

    fn toggle(self: &Rc<Self>) {
        let page = self.clone();
        glib::spawn_future_local(async move {
            let player = page.player();
            if player.is_playing() {
                player.pause().await;
            } else {
                page.song_problem.replace(None);
                media::follow(page.for_media());
                let starting = player.play();
                page.tick();
                starting.await;
            }
            page.show();
        });
    }

    fn for_media(self: &Rc<Self>) -> Weak<dyn media::Tune> {
        let page: Weak<Self> = Rc::downgrade(self);
        page
    }

    fn choose(self: &Rc<Self>, index: usize) {
        if index != self.player().index {
            self.open_song(index, self.player().is_playing());
        }
    }

    fn open_song(self: &Rc<Self>, index: usize, and_play: bool) {
        let old = self.player();
        match old.song(index) {
            Ok(player) => {
                self.song_problem.replace(None);
                self.player.replace(player.clone());
                let page = self.clone();
                glib::spawn_future_local(async move {
                    old.pause().await;
                    // Unless they have moved on again in the meantime.
                    if and_play && Rc::ptr_eq(&player, &page.player()) {
                        player.play().await;
                        page.tick();
                    }
                    page.show();
                });
            }
            Err(message) => {
                self.song_problem.replace(Some(format!(
                    "Song {} can’t be played. {message}",
                    index + 1
                )));
            }
        }
        self.show_song();
    }

    /// The parts that change only with the song.
    fn show_song(&self) {
        let player = self.player();
        let last = player.about.songs.len().saturating_sub(1);
        self.songs.set_selected(player.index as u32);
        self.previous.set_enabled(player.index > 0);
        self.next.set_enabled(player.index < last);
        let duration = player.about.duration;
        self.length
            .set_label(&duration.map_or_else(String::new, clock));
        self.progress
            .set_visible(!player.can_seek() && duration.is_some());
        self.details.show(&player);
        self.show();
    }

    fn move_to(self: &Rc<Self>, seconds: f64) {
        self.target.set(Some(seconds));
        self.moves.set(self.moves.get().wrapping_add(1));
        self.show();
        let (page, moves) = (Rc::downgrade(self), self.moves.get());
        glib::timeout_add_local_once(SETTLE, move || {
            let Some(page) = page.upgrade().filter(|page| page.moves.get() == moves) else {
                return;
            };
            if let Some(seconds) = page.target.take() {
                let seconds = Duration::try_from_secs_f64(seconds).unwrap_or_default();
                page.player().seek(seconds);
                media::moved(seconds);
            }
            page.show();
        });
    }

    /// Everything that moves while the tune plays.
    fn show(&self) {
        let player = self.player();
        let moment = player.moment();
        let is_playing = player.is_playing();
        self.play.set_icon_name(if is_playing {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        });
        self.play.set_tooltip_text(Some(if is_playing {
            "Pause (Space)"
        } else {
            "Play (Space)"
        }));

        let time = player.time();
        let target = self.target.get();
        let shown = target
            .and_then(|it| Duration::try_from_secs_f64(it).ok())
            .unwrap_or(time);
        self.elapsed.set_label(&clock(shown));
        if target.is_none() {
            self.slider.set_value(time.as_secs_f64());
        }
        if let Some(duration) = player.about.duration.filter(|it| !it.is_zero()) {
            self.progress
                .set_fraction(time.div_duration_f64(duration).min(1.0));
        }
        self.place.set_label(&format!(
            "Position {} of {}, row {}",
            u32::from(moment.order) + 1,
            player.about.orders,
            moment.row
        ));
        let problem = player
            .problem()
            .or_else(|| self.song_problem.borrow().clone());
        self.problem.set_visible(problem.is_some());
        self.problem.set_label(&problem.unwrap_or_default());

        for strip in &*self.strips.borrow() {
            strip.show(&player, &moment);
        }
        if let Some(pattern) = &*self.pattern.borrow() {
            pattern.show(moment.pattern, moment.row, player.muted());
            let sounding = moment.channels.iter().filter(|_| is_playing);
            self.details.mark(sounding.map(|(sample, _)| *sample));
        }
    }

    /// Redraw every frame for as long as it plays.
    fn tick(self: &Rc<Self>) {
        if self.is_ticking.replace(true) {
            return;
        }
        let page = Rc::downgrade(self);
        self.content.add_tick_callback(move |_, _| {
            let Some(page) = page.upgrade() else {
                return glib::ControlFlow::Break;
            };
            page.show();
            if page.player().is_playing() {
                return glib::ControlFlow::Continue;
            }
            page.is_ticking.set(false);
            glib::ControlFlow::Break
        });
    }
}

impl media::Tune for Page {
    fn player(&self) -> Rc<Player> {
        self.player.borrow().clone()
    }

    fn title(&self) -> String {
        let player = self.player();
        let songs = &player.about.songs;
        match songs.get(player.index) {
            Some(name) if !name.is_empty() => name.clone(),
            Some(_) if songs.len() > 1 => format!("{}, song {}", self.title, player.index + 1),
            _ => self.title.clone(),
        }
    }

    fn play(self: Rc<Self>, play: bool) {
        if self.player().is_playing() != play {
            self.toggle();
        }
    }

    fn stop(self: Rc<Self>) {
        self.open_song(self.player().index, false);
    }

    fn step(self: Rc<Self>, songs: isize) {
        let player = self.player();
        let index = player.index.saturating_add_signed(songs);
        if index < player.about.songs.len() {
            self.choose(index);
        }
    }

    fn go_to(&self, time: Duration) {
        self.player().seek(time);
        self.show();
    }

    fn raise(&self) {
        if let Some(window) = self.content.root().and_downcast::<gtk::Window>() {
            window.present();
        }
    }
}

/// Look after the sound until the tune is put away.
fn watch(page: &Rc<Page>) {
    // What is on screen owns the page, and gives it up when it goes.
    let kept = RefCell::new(Some(page.clone()));
    page.content.connect_unrealize(move |_| {
        if let Some(page) = kept.take() {
            media::leave(&page.for_media());
            glib::spawn_future_local(async move { page.player().pause().await });
        }
    });
    let page: Weak<Page> = Rc::downgrade(page);
    glib::spawn_future_local(async move {
        for look in 0_u32.. {
            glib::timeout_future(LOOK).await;
            let Some(page) = page.upgrade() else {
                return;
            };
            let player = page.player();
            if look % ASK == 0 {
                media::update();
            }
            if !player.is_playing() {
                continue;
            }
            if look % ASK == 0 {
                player.check().await;
            }
            if player.has_ended() {
                // Ready to play again from the start.
                player.pause().await;
                page.open_song(player.index, false);
            }
        }
    });
}
