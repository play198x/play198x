//! Plays one tune in a window and draws its channels, to prove that WinUI and
//! the sound are good enough to build on.
//!
//!   play198x [file]
//!
//! With no file it plays a built-in click, about once a second, so that eye and
//! ear can check the drawing against the sound.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use play198x_app::click;
use play198x_app::open::{Opened, open};
use play198x_app::song::Source;
use play198x_app::tune::Transport;
use play198x_windows::sound::{SAMPLE_RATE, Sound};
use windows_canvas::{
    Canvas, ColorF, DrawContext, Invalidator, PathBuilder, Rect, RoundedRect, Vector2,
};
use windows_reactor::*;

/// How often the time on screen is brought up to date.
const TICK: Duration = Duration::from_millis(100);
/// Samples of a channel's wave to show.
const WAVE: usize = 512;

fn main() -> windows_canvas::Result<()> {
    let opened = match std::env::args_os().nth(1) {
        None => load(click::module(), "Sync check"),
        Some(path) => {
            let name = Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            std::fs::read(&path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| load(bytes, &name))
        }
    };
    App::run_component::<TuneWindow>(Input(Rc::new(opened)))
}

fn load(bytes: Vec<u8>, name: &str) -> Result<Tune, String> {
    let Opened::Tune(song) = open(bytes, name, SAMPLE_RATE)? else {
        return Err("This version only plays tunes.".to_owned());
    };
    Ok(Tune {
        name: name.to_owned(),
        title: if song.about.title.is_empty() {
            name.to_owned()
        } else {
            song.about.title.clone()
        },
        channels: song.about.channels.into(),
        transport: Arc::new(Transport::new(&song, SAMPLE_RATE)),
        source: Cell::new(Some(song.source)),
    })
}

struct Tune {
    name: String,
    title: String,
    channels: usize,
    transport: Arc<Transport>,
    /// Waiting for the first press of Play, which hands it to the sound.
    source: Cell<Option<Source>>,
}

/// What `main` hands the window. It never changes.
#[derive(Clone)]
struct Input(Rc<Result<Tune, String>>);

impl PartialEq for Input {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

struct TuneWindow {
    tune: Input,
    sound: Option<Rc<Sound>>,
    playing: bool,
    problem: Option<String>,
    scheme: ColorScheme,
    redraw: Invalidator,
    timer: Option<ComponentTimer>,
}

#[derive(Clone)]
enum Message {
    Toggle,
    Tick,
    Scheme(ColorScheme),
}

impl Component for TuneWindow {
    type Input = Input;
    type Message = Message;

    fn create(input: &Input, _: &ComponentContext<Self>) -> Self {
        Self {
            tune: input.clone(),
            sound: None,
            playing: false,
            problem: None,
            scheme: ColorScheme::Light,
            redraw: Invalidator::new(),
            timer: None,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Toggle => self.toggle(),
            Message::Tick => {}
            Message::Scheme(scheme) => self.scheme = scheme,
        }
        if let Some(problem) = self.sound.as_ref().and_then(|it| it.problem()) {
            self.problem = Some(format!("The sound couldn’t play. {problem}"));
            self.playing = false;
        }
        self.redraw.invalidate();
        self.timer = self
            .playing
            .then(|| context.set_timeout(TICK, Message::Tick));
    }

    fn view(&self, _: &Input, context: &mut ViewContext<Self>) -> View {
        context.on_color_scheme(context.callback(Message::Scheme));
        let tune = match &*self.tune.0 {
            Ok(tune) => tune,
            Err(problem) => return context.window_frame("Play198x", problem.as_str()),
        };
        context.window_visuals(WindowVisuals::new().client_size(720.0, 420.0));
        let button = Button::new()
            .content(if self.playing { "Pause" } else { "Play" })
            .style(ButtonStyle::Accent)
            .on_click(context.message(Message::Toggle));
        let place = match (&self.problem, &self.sound) {
            (Some(problem), _) => problem.clone(),
            (None, Some(sound)) => {
                let moment = tune.transport.moment(sound.delay(Instant::now()));
                let seconds = tune.transport.time(moment).as_secs();
                let behind = sound
                    .reading()
                    .map_or(0, |it| (it.waiting + it.device).as_millis());
                format!(
                    "{}:{:02}  ·  speaker {behind} ms behind",
                    seconds / 60,
                    seconds % 60
                )
            }
            (None, None) => "0:00".to_owned(),
        };
        let content = Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::Star(1.0)])
            .row_spacing(12.0)
            .margin(16.0)
            .children((
                TextBlock::new().text(&tune.title).font_size(28.0),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(12.0)
                    .grid_row(1)
                    .children((
                        button,
                        TextBlock::new()
                            .text(place)
                            .vertical_alignment(VerticalAlignment::Center),
                    )),
                Border::new().grid_row(2).content(self.waves()),
            ));
        context.window_frame(tune.name.as_str(), content)
    }
}

impl TuneWindow {
    fn toggle(&mut self) {
        let Ok(tune) = &*self.tune.0 else { return };
        if self.playing {
            if let Some(sound) = &self.sound {
                sound.pause();
            }
            self.playing = false;
            return;
        }
        if let Some(source) = tune.source.take() {
            self.sound = Some(Rc::new(Sound::open(source, tune.transport.clone())));
        }
        if let Some(sound) = self.sound.as_ref().filter(|_| self.problem.is_none()) {
            tune.transport.set_playing(true);
            sound.play();
            self.playing = true;
        }
    }

    /// Each channel's wave as it leaves the speaker, drawn once per screen
    /// refresh while the tune plays and not at all otherwise.
    fn waves(&self) -> View {
        let (tune, sound, dark) = (
            self.tune.clone(),
            self.sound.clone(),
            matches!(self.scheme, ColorScheme::Dark),
        );
        let paint = move |frame: &DrawContext<'_>| {
            frame.clear(ColorF::TRANSPARENT);
            match &*tune.0 {
                Ok(tune) => draw(frame, tune, sound.as_deref(), dark),
                Err(_) => Ok(()),
            }
        };
        if self.playing {
            Canvas::animated(paint).into()
        } else {
            Canvas::invalidated(&self.redraw, paint).into()
        }
    }
}

fn draw(
    frame: &DrawContext<'_>,
    tune: &Tune,
    sound: Option<&Sound>,
    dark: bool,
) -> windows_canvas::Result<()> {
    const GAP: f32 = 8.0;
    let (box_colour, line_colour) = if dark {
        (
            ColorF::new(1.0, 1.0, 1.0, 0.06),
            ColorF::new(0.38, 0.80, 1.0, 1.0),
        )
    } else {
        (
            ColorF::new(0.0, 0.0, 0.0, 0.05),
            ColorF::new(0.0, 0.35, 0.62, 1.0),
        )
    };
    let fill = frame.create_solid_brush(box_colour)?;
    let line = frame.create_solid_brush(line_colour)?;
    let delay = sound.map_or(0, |it| it.delay(Instant::now()));
    let count = tune.channels.max(1);
    let width = (frame.width - GAP * (count - 1) as f32) / count as f32;
    if width < 8.0 || frame.height < 8.0 {
        return Ok(());
    }
    let mut wave = [0_i8; WAVE];
    for channel in 0..tune.channels {
        let left = channel as f32 * (width + GAP);
        let area = Rect::from_xywh(left, 0.0, width, frame.height);
        frame.fill_rounded_rect(&RoundedRect::new(area, 6.0, 6.0), &fill);
        tune.transport.wave(delay, channel, &mut wave);
        let middle = frame.height / 2.0;
        let place = |(at, &sample): (usize, &i8)| Vector2 {
            x: left + 6.0 + (width - 12.0) * at as f32 / (WAVE - 1) as f32,
            y: middle - f32::from(sample) / 128.0 * (middle - 8.0),
        };
        let mut points = wave.iter().enumerate().map(place);
        let Some(first) = points.next() else { continue };
        let path = points
            .fold(
                PathBuilder::new(frame.device())?.begin_hollow(first),
                |path, point| path.line_to(point),
            )
            .end_open()
            .build()?;
        frame.draw_path(&path, &line, 1.5);
    }
    Ok(())
}
