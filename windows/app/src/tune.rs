//! A tune's window: its controls, its channels and its pattern.

use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use play198x_app::names::clock;
use play198x_core::probe::Format;
use play198x_windows::player::Player;
use windows_canvas::{Canvas, ColorF, DrawContext, Invalidator};
use windows_reactor::*;

use crate::channels;
use crate::details;
use crate::media;
use crate::paint::Paint;
use crate::pattern;
use crate::window::{self, MARGIN, Page, Room, symbol};

/// How often to bring the time up to date and look for the end of the song.
const TICK: Duration = Duration::from_millis(50);
/// How long the slider must rest before the tune follows it.
const SETTLE: Duration = Duration::from_millis(120);
pub struct Tune {
    /// Tells the pages apart.
    page: usize,
    name: String,
    player: Rc<Player>,
    song_problem: Option<String>,
    /// Where the slider has been put, until the tune gets there.
    target: Option<f64>,
    redraw: Invalidator,
    tick: Option<ComponentTimer>,
    settle: Option<ComponentTimer>,
}

#[derive(Clone)]
pub enum Message {
    Toggle,
    Tick,
    Choose(Option<usize>),
    Step(isize),
    Slide(f64),
    Settle,
    Mute(usize),
    Solo(usize),
    PlayAll,
    /// From the keyboard's media keys.
    Play(bool),
}

/// Also when another file takes this one's place.
impl Drop for Tune {
    fn drop(&mut self) {
        media::leave(self.page);
    }
}

impl Component for Tune {
    type Input = Page<Rc<Player>>;
    type Message = Message;

    fn create(input: &Self::Input, _: &ComponentContext<Self>) -> Self {
        static PAGES: AtomicUsize = AtomicUsize::new(0);
        Self {
            page: PAGES.fetch_add(1, Ordering::Relaxed),
            name: input.file.name().to_owned(),
            player: input.file.content().clone(),
            song_problem: None,
            target: None,
            redraw: Invalidator::new(),
            tick: None,
            settle: None,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        let (index, was_playing) = (self.player.index, self.player.is_playing());
        self.change(&self.player.clone(), message, context);
        if self.player.is_playing() && (!was_playing || self.player.index != index) {
            let to = context.completion();
            media::follow(self.page, &to, self.title(), &self.player);
        } else {
            media::update(self.player.index != index);
        }
        self.redraw.invalidate();
        self.tick = self
            .player
            .is_playing()
            .then(|| context.set_timeout(TICK, Message::Tick));
    }

    fn view(&self, input: &Self::Input, context: &mut ViewContext<Self>) -> View {
        let player = &self.player;
        let page = self.page(player, input.room, context);
        let details = input.room.shows_details.then(|| {
            let moment = player.moment();
            let sounding = moment
                .channels
                .iter()
                .filter(|_| player.is_playing())
                .filter_map(|(sample, _)| 1_u32.checked_shl(u32::from(sample.checked_sub(1)?)))
                .fold(0, |all, it| all | it);
            details::tune(player, sounding)
        });
        let mut keys = vec![KeyAccelerator::new(
            AcceleratorKey::Space,
            AcceleratorModifiers::None,
            context.message(Message::Toggle),
        )];
        if player.about.songs.len() > 1 {
            for (key, step) in [(AcceleratorKey::Left, -1), (AcceleratorKey::Right, 1)] {
                keys.push(KeyAccelerator::new(
                    key,
                    AcceleratorModifiers::Control,
                    context.message(Message::Step(step)),
                ));
            }
        }
        input.space.set(Some(context.message(Message::Toggle)));
        window::beside(page, details, keys)
    }
}

impl Tune {
    fn change(&mut self, player: &Rc<Player>, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Toggle if player.is_playing() => player.pause(),
            Message::Play(false) => player.pause(),
            Message::Play(true) if player.is_playing() => {}
            Message::Toggle | Message::Play(true) => {
                self.song_problem = None;
                player.play();
            }
            Message::Tick => {
                player.check();
                if player.has_ended() {
                    // Ready to play again from the start.
                    player.pause();
                    self.open_song(player, player.index, false);
                }
            }
            Message::Choose(index) => {
                if let Some(index) = index.filter(|it| *it != player.index) {
                    self.open_song(player, index, player.is_playing());
                }
            }
            Message::Step(songs) => {
                let index = player.index.saturating_add_signed(songs);
                if index != player.index && index < player.about.songs.len() {
                    self.open_song(player, index, player.is_playing());
                }
            }
            Message::Slide(seconds) => {
                // The slider also reports being moved along by the tune.
                if (seconds - player.time().as_secs_f64()).abs() > 0.3 || self.target.is_some() {
                    self.target = Some(seconds);
                    self.settle = Some(context.set_timeout(SETTLE, Message::Settle));
                }
            }
            Message::Settle => {
                if let Some(seconds) = self.target.take() {
                    player.seek(Duration::try_from_secs_f64(seconds).unwrap_or_default());
                }
            }
            Message::Mute(channel) => player.toggle_mute(channel),
            Message::Solo(channel) => player.toggle_solo(channel),
            Message::PlayAll => player.mute(0),
        }
    }

    fn open_song(&mut self, old: &Player, index: usize, and_play: bool) {
        match old.song(index) {
            Ok(player) => {
                old.pause();
                self.song_problem = None;
                self.target = None;
                if and_play {
                    player.play();
                }
                self.player = player;
            }
            Err(message) => {
                self.song_problem = Some(format!("Song {} can’t be played. {message}", index + 1));
            }
        }
    }

    fn page(&self, player: &Rc<Player>, room: Room, context: &mut ViewContext<Self>) -> View {
        let mut rows = vec![GridLength::Auto];
        let mut parts = vec![KeyedView::new("top", self.top(player, context))];
        if player.about.songs.len() > 1 {
            let row = Self::songs(player, context).grid_row(rows.len() as i32);
            parts.push(KeyedView::new("songs", row));
            rows.push(GridLength::Auto);
        }
        let is_module = player.is_module();
        let beside = if room.shows_details {
            details::WIDTH + MARGIN
        } else {
            0.0
        };
        let per_row = channels::per_row(player, room.width - MARGIN * 2.0 - beside);
        let (drawn, paint) = (player.clone(), Paint::new(room.is_dark));
        let strips = Grid::new().grid_row(rows.len() as i32).children((
            self.canvas(player, move |frame| {
                channels::draw(frame, &drawn, per_row, &paint)
            }),
            channels::buttons(player, per_row, context),
        ));
        parts.push(KeyedView::new("channels", strips));
        rows.push(if is_module {
            GridLength::Pixel(116.0)
        } else {
            GridLength::Star(1.0)
        });
        if is_module {
            let (drawn, paint) = (player.clone(), Paint::new(room.is_dark));
            let grid = Border::new()
                .automation_name("Pattern")
                .grid_row(rows.len() as i32)
                .content(self.canvas(player, move |frame| pattern::draw(frame, &drawn, &paint)));
            parts.push(KeyedView::new("pattern", grid));
            rows.push(GridLength::Star(1.0));
        }
        Grid::new()
            .rows(rows)
            .row_spacing(12.0)
            .margin(Thickness::new(MARGIN, 8.0, MARGIN, MARGIN))
            .keyed_children(parts)
            .into()
    }

    fn title(&self) -> &str {
        let about = &self.player.about;
        // The names in an `.ay` file belong to its songs, not to the whole file,
        // so the song menu shows them when there are several.
        let names_songs = self.player.format == Format::Ay && about.songs.len() > 1;
        if about.title.is_empty() || names_songs {
            &self.name
        } else {
            &about.title
        }
    }

    /// Play, the title and the time.
    fn top(&self, player: &Rc<Player>, context: &mut ViewContext<Self>) -> View {
        let about = &player.about;
        let (icon, act) = if player.is_playing() {
            ("\u{E769}", "Pause")
        } else {
            ("\u{E768}", "Play")
        };
        let play = Button::new()
            .content(symbol(icon, 20.0))
            .automation_name(act)
            .style(ButtonStyle::Accent)
            .width(52.0)
            .height(52.0)
            .on_click(context.message(Message::Toggle))
            .tooltip(format!("{act} (Space)"));
        let time = player.time();
        let shown = self
            .target
            .and_then(|it| Duration::try_from_secs_f64(it).ok())
            .unwrap_or(time);
        let label = |text: String| {
            TextBlock::new()
                .text(text)
                .opacity(0.65)
                .vertical_alignment(VerticalAlignment::Center)
        };
        let mut times = vec![KeyedView::new("elapsed", label(clock(shown)))];
        if let Some(duration) = about.duration.filter(|it| !it.is_zero()) {
            let bar: View = if player.can_seek() {
                Slider::new()
                    .automation_name("Time")
                    .maximum(duration.as_secs_f64())
                    .step_frequency(0.1)
                    .value(shown.min(duration).as_secs_f64())
                    .on_value_changed(context.callback(Message::Slide))
                    .grid_column(1)
                    .into()
            } else {
                ProgressBar::new()
                    .automation_name("Time")
                    .maximum(duration.as_secs_f64())
                    .value(time.min(duration).as_secs_f64())
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(1)
                    .into()
            };
            times.push(KeyedView::new("bar", bar));
            times.push(KeyedView::new(
                "length",
                label(clock(duration)).grid_column(2),
            ));
        }
        let mut words = vec![
            KeyedView::new(
                "title",
                TextBlock::new()
                    .text(self.title())
                    .font_size(22.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .text_trimming(TextTrimming::CharacterEllipsis),
            ),
            KeyedView::new(
                "time",
                Grid::new()
                    .columns([GridLength::Auto, GridLength::Star(1.0), GridLength::Auto])
                    .column_spacing(10.0)
                    .keyed_children(times),
            ),
        ];
        if player.is_module() {
            let moment = player.moment();
            words.push(KeyedView::new(
                "place",
                label(format!(
                    "Position {} of {}, row {}",
                    u32::from(moment.order) + 1,
                    about.orders,
                    moment.row
                )),
            ));
        }
        if let Some(problem) = player.problem().or_else(|| self.song_problem.clone()) {
            words.push(KeyedView::new(
                "problem",
                TextBlock::new()
                    .text(problem)
                    .foreground(ThemeBrush::SystemCritical)
                    .text_wrapping(TextWrapping::Wrap),
            ));
        }
        Grid::new()
            .columns([GridLength::Auto, GridLength::Star(1.0)])
            .column_spacing(14.0)
            .children((
                Border::new()
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(play),
                StackPanel::new()
                    .grid_column(1)
                    .vertical_alignment(VerticalAlignment::Center)
                    .keyed_children(words),
            ))
            .into()
    }

    fn songs(player: &Player, context: &mut ViewContext<Self>) -> Grid {
        let songs = &player.about.songs;
        let names = songs.iter().enumerate().map(|(index, name)| {
            if name.is_empty() {
                format!("Song {} of {}", index + 1, songs.len())
            } else {
                format!("{}. {name}", index + 1)
            }
        });
        let step = |icon, name: &str, key, songs, is_enabled, column| {
            Border::new().grid_column(column).content(
                Button::new()
                    .content(symbol(icon, 14.0))
                    .automation_name(name)
                    .is_enabled(is_enabled)
                    .on_click(context.message(Message::Step(songs)))
                    .tooltip(format!("{name} ({key})")),
            )
        };
        Grid::new()
            .columns([GridLength::Auto, GridLength::Star(1.0), GridLength::Auto])
            .column_spacing(6.0)
            .children((
                step(
                    "\u{E892}",
                    "Previous song",
                    "Ctrl+Left",
                    -1,
                    player.index > 0,
                    0,
                ),
                ComboBox::new()
                    .automation_name("Song")
                    .items_source(names.collect::<Vec<_>>())
                    .selected_index(player.index)
                    .on_selection_changed(context.callback(Message::Choose))
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .grid_column(1),
                step(
                    "\u{E893}",
                    "Next song",
                    "Ctrl+Right",
                    1,
                    player.index + 1 < songs.len(),
                    2,
                ),
            ))
    }

    /// Draws once per screen refresh while the tune plays, and only when
    /// something changes otherwise.
    fn canvas(
        &self,
        player: &Player,
        draw: impl Fn(&DrawContext<'_>) -> windows_canvas::Result<()> + 'static,
    ) -> Canvas {
        let draw = move |frame: &DrawContext<'_>| {
            frame.clear(ColorF::TRANSPARENT);
            draw(frame)
        };
        if player.is_playing() {
            Canvas::animated(draw)
        } else {
            Canvas::invalidated(&self.redraw, draw)
        }
    }
}
