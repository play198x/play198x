//! A tune's window: its controls, its channels and its pattern.

use std::rc::Rc;
use std::time::Duration;

use play198x_app::names::clock;
use play198x_core::probe::Format;
use play198x_windows::player::Player;
use windows_canvas::{Canvas, ColorF, DrawContext, Invalidator};
use windows_reactor::*;

use crate::channels;
use crate::details;
use crate::paint::Paint;
use crate::pattern;

/// How often to bring the time up to date and look for the end of the song.
const TICK: Duration = Duration::from_millis(50);
/// How long the slider must rest before the tune follows it.
const SETTLE: Duration = Duration::from_millis(120);
const MARGIN: f64 = 16.0;

/// What `main` hands the window. It never changes.
#[derive(Clone)]
pub struct File(Rc<(String, Result<Rc<Player>, String>)>);

impl File {
    pub fn new(name: String, player: Result<Rc<Player>, String>) -> Self {
        Self(Rc::new((name, player)))
    }
}

impl PartialEq for File {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

pub struct Window {
    name: String,
    player: Result<Rc<Player>, String>,
    song_problem: Option<String>,
    /// Where the slider has been put, until the tune gets there.
    target: Option<f64>,
    shows_details: bool,
    width: f64,
    paint: Paint,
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
    Details,
    Scheme(ColorScheme),
    Size(WindowSize),
}

impl Component for Window {
    type Input = File;
    type Message = Message;

    fn create(File(file): &File, _: &ComponentContext<Self>) -> Self {
        Self {
            name: file.0.clone(),
            player: file.1.clone(),
            song_problem: None,
            target: None,
            shows_details: true,
            width: 900.0,
            paint: Paint::new(ColorScheme::Light),
            redraw: Invalidator::new(),
            tick: None,
            settle: None,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Details => self.shows_details = !self.shows_details,
            Message::Scheme(scheme) => self.paint = Paint::new(scheme),
            Message::Size(size) => self.width = size.width,
            message => {
                if let Ok(player) = &self.player {
                    self.change(&player.clone(), message, context);
                }
            }
        }
        self.redraw.invalidate();
        let is_playing = self.player.as_ref().is_ok_and(|it| it.is_playing());
        self.tick = is_playing.then(|| context.set_timeout(TICK, Message::Tick));
    }

    fn view(&self, _: &File, context: &mut ViewContext<Self>) -> View {
        context.on_color_scheme(context.callback(Message::Scheme));
        context.on_window_size(context.callback(Message::Size));
        context.window_visuals(
            WindowVisuals::new()
                .client_size(900.0, 620.0)
                .backdrop(SystemBackdrop::Mica),
        );
        let content = match &self.player {
            Ok(player) => self.page(player, context),
            Err(problem) => TextBlock::new()
                .text(problem)
                .text_wrapping(TextWrapping::Wrap)
                .margin(MARGIN)
                .into(),
        };
        context.window_frame(self.name.as_str(), content)
    }
}

impl Window {
    fn change(&mut self, player: &Rc<Player>, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Toggle if player.is_playing() => player.pause(),
            Message::Toggle => {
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
            Message::Details | Message::Scheme(_) | Message::Size(_) => {}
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
                self.player = Ok(player);
            }
            Err(message) => {
                self.song_problem = Some(format!("Song {} can’t be played. {message}", index + 1));
            }
        }
    }

    fn page(&self, player: &Rc<Player>, context: &mut ViewContext<Self>) -> View {
        let mut rows = vec![GridLength::Auto];
        let mut parts = vec![KeyedView::new("top", self.top(player, context))];
        if player.about.songs.len() > 1 {
            let row = Self::songs(player, context).grid_row(rows.len() as i32);
            parts.push(KeyedView::new("songs", row));
            rows.push(GridLength::Auto);
        }
        let is_module = player.is_module();
        let beside = if self.shows_details {
            details::WIDTH + MARGIN
        } else {
            0.0
        };
        let per_row = channels::per_row(player, self.width - MARGIN * 2.0 - beside);
        let (drawn, paint) = (player.clone(), self.paint.clone());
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
            let (drawn, paint) = (player.clone(), self.paint.clone());
            let grid = Border::new()
                .automation_name("Pattern")
                .grid_row(rows.len() as i32)
                .content(self.canvas(player, move |frame| pattern::draw(frame, &drawn, &paint)));
            parts.push(KeyedView::new("pattern", grid));
            rows.push(GridLength::Star(1.0));
        }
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
        let tune = Grid::new()
            .rows(rows)
            .row_spacing(12.0)
            .margin(Thickness::new(MARGIN, 8.0, MARGIN, MARGIN))
            .keyed_children(parts);
        let mut columns = vec![KeyedView::new("tune", tune)];
        if self.shows_details {
            let moment = player.moment();
            let sounding = moment
                .channels
                .iter()
                .filter(|_| player.is_playing())
                .filter_map(|(sample, _)| 1_u32.checked_shl(u32::from(sample.checked_sub(1)?)))
                .fold(0, |all, it| all | it);
            let panel = Border::new()
                .grid_column(1)
                .width(details::WIDTH)
                .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                .content(details::panel(player, sounding));
            columns.push(KeyedView::new("details", panel));
        }
        Grid::new()
            .columns([GridLength::Star(1.0), GridLength::Auto])
            .key_accelerators(KeyAccelerators::new(keys))
            .keyed_children(columns)
            .into()
    }

    /// Play, the title and the time.
    fn top(&self, player: &Rc<Player>, context: &mut ViewContext<Self>) -> View {
        let about = &player.about;
        // The names in an `.ay` file belong to its songs, not to the whole file,
        // so the song menu shows them when there are several.
        let names_songs = player.format == Format::Ay && about.songs.len() > 1;
        let title = if about.title.is_empty() || names_songs {
            &self.name
        } else {
            &about.title
        };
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
        let details = Button::new()
            .content(symbol("\u{E946}", 16.0))
            .automation_name(if self.shows_details {
                "Hide details"
            } else {
                "Show details"
            })
            .style(ButtonStyle::Subtle)
            .on_click(context.message(Message::Details))
            .tooltip("Details");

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
                    .text(title)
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
            .columns([GridLength::Auto, GridLength::Star(1.0), GridLength::Auto])
            .column_spacing(14.0)
            .children((
                Border::new()
                    .vertical_alignment(VerticalAlignment::Center)
                    .content(play),
                StackPanel::new()
                    .grid_column(1)
                    .vertical_alignment(VerticalAlignment::Center)
                    .keyed_children(words),
                Border::new()
                    .grid_column(2)
                    .vertical_alignment(VerticalAlignment::Top)
                    .content(details),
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

/// One of Windows' own symbols.
fn symbol(glyph: &str, size: f64) -> FontIcon {
    FontIcon::new().glyph(glyph).font_size(size)
}
