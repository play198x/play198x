//! An animation and its controls. Its type is already called `Animation`.

use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use play198x_app::look::{self, LONGEST, SPEEDS, Shape};
use play198x_core::anim::Animation;
use windows_canvas::{Canvas, ColorF, DrawContext, Invalidator};
use windows_reactor::*;

use crate::details;
use crate::screen::Screen;
use crate::window::{self, File, symbol};

/// How often to bring the slider up to date.
const TICK: Duration = Duration::from_millis(50);

pub struct Film {
    animation: RefCell<Animation>,
    screen: Screen,
    speeds: Vec<String>,
    details: File<details::Picture>,
    last: Cell<Option<Instant>>,
}

impl Film {
    pub fn new(mut animation: Animation) -> Rc<Self> {
        animation.set_looping(true);
        let info = animation.info();
        let shape = Shape {
            size: (info.width, info.height),
            aspect: info.pixel_aspect,
        };
        let details = details::Picture {
            facts: look::animation(&animation, shape),
            note: None,
            palette: animation.palette().to_vec(),
        };
        Rc::new(Self {
            speeds: look::speeds(&animation),
            animation: RefCell::new(animation),
            screen: Screen::new(shape),
            details: File::new(String::new(), details),
            last: Cell::default(),
        })
    }

    fn is_playing(&self) -> bool {
        self.animation.borrow().is_playing()
    }

    /// Move on to the frame for now.
    fn tick(&self) {
        let now = Instant::now();
        let last = self.last.replace(Some(now)).unwrap_or(now);
        let passed = now.duration_since(last).min(LONGEST);
        let changed = self.animation.borrow_mut().tick(passed);
        match changed {
            Ok(true) => self.screen.changed(),
            Ok(false) => {}
            Err(_) => self.pause(),
        }
    }

    fn pause(&self) {
        self.animation.borrow_mut().set_playing(false);
        self.last.set(None);
    }

    fn toggle(&self) {
        if self.is_playing() {
            self.pause();
            return;
        }
        // Play from the end means play again.
        if self.animation.borrow().at_end() {
            self.go_to(0);
        }
        self.last.set(None);
        let mut animation = self.animation.borrow_mut();
        let can_play = animation.info().frames > 1;
        animation.set_playing(can_play);
    }

    /// Step one frame, pausing first.
    fn step(&self, by: isize) {
        self.pause();
        let frame = self.animation.borrow().frame_index();
        self.go_to(frame.saturating_add_signed(by));
    }

    fn go_to(&self, frame: usize) {
        // Opening the file checked every frame, so this can't fail for long.
        if self.animation.borrow_mut().show(frame).is_err() {
            self.pause();
        }
        self.screen.changed();
    }

    fn draw(&self, frame: &DrawContext<'_>) -> windows_canvas::Result<()> {
        frame.clear(ColorF::TRANSPARENT);
        self.screen.draw(frame, self.animation.borrow().rgba())
    }
}

pub struct Window {
    film: Rc<Film>,
    /// Which of the film's speeds is chosen.
    speed: usize,
    repeats: bool,
    shows_details: bool,
    /// Where the slider was last put, which it reports back.
    slid: Cell<usize>,
    redraw: Invalidator,
    tick: Option<ComponentTimer>,
}

#[derive(Clone)]
pub enum Message {
    Toggle,
    Tick,
    Step(isize),
    Slide(f64),
    Repeat(Option<bool>),
    Speed(Option<usize>),
    Details,
}

impl Component for Window {
    type Input = File<Rc<Film>>;
    type Message = Message;

    fn create(file: &Self::Input, _: &ComponentContext<Self>) -> Self {
        Self {
            film: file.content().clone(),
            speed: 0,
            repeats: true,
            shows_details: true,
            slid: Cell::default(),
            redraw: Invalidator::new(),
            tick: None,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        let film = &self.film;
        match message {
            Message::Toggle => film.toggle(),
            Message::Tick => {}
            Message::Step(by) => film.step(by),
            Message::Slide(value) => {
                let frame = value.round().max(0.0) as usize;
                if frame != self.slid.get() {
                    film.go_to(frame);
                }
            }
            Message::Repeat(repeats) => {
                self.repeats = repeats.unwrap_or(false);
                film.animation.borrow_mut().set_looping(self.repeats);
            }
            Message::Speed(speed) => {
                self.speed = speed.unwrap_or(0);
                let chosen = self.speed.checked_sub(1);
                let jiffies = chosen.and_then(|it| NonZeroU32::new(SPEEDS.get(it)?.1));
                film.animation.borrow_mut().set_forced_jiffies(jiffies);
            }
            Message::Details => self.shows_details = !self.shows_details,
        }
        self.redraw.invalidate();
        self.tick = film
            .is_playing()
            .then(|| context.set_timeout(TICK, Message::Tick));
    }

    fn view(&self, file: &Self::Input, context: &mut ViewContext<Self>) -> View {
        let film = self.film.clone();
        let canvas = if film.is_playing() {
            Canvas::animated(move |frame| {
                film.tick();
                film.draw(frame)
            })
        } else {
            Canvas::invalidated(&self.redraw, move |frame| film.draw(frame))
        };
        let page = Grid::new()
            .rows([GridLength::Star(1.0), GridLength::Auto])
            .children((
                Border::new()
                    .automation_name(file.name())
                    .margin(Thickness::new(12.0, 8.0, 12.0, 0.0))
                    .content(canvas),
                self.controls(context).grid_row(1),
            ));
        let keys = [
            (AcceleratorKey::Space, Message::Toggle),
            (AcceleratorKey::Left, Message::Step(-1)),
            (AcceleratorKey::Right, Message::Step(1)),
        ]
        .map(|(key, message)| {
            KeyAccelerator::new(key, AcceleratorModifiers::None, context.message(message))
        });
        let details = self
            .shows_details
            .then(|| View::component::<details::Panel>(self.film.details.clone()));
        window::show(context, file.name(), page, details, keys.into())
    }
}

impl Window {
    fn controls(&self, context: &mut ViewContext<Self>) -> StackPanel {
        let animation = self.film.animation.borrow();
        let (frame, frames) = (animation.frame_index(), animation.info().frames);
        self.slid.set(frame);
        let position = Grid::new()
            .columns([GridLength::Star(1.0), GridLength::Auto])
            .column_spacing(10.0)
            .children((
                Slider::new()
                    .automation_name("Frame")
                    .maximum(frames.saturating_sub(1).max(1) as f64)
                    .step_frequency(1.0)
                    .value(frame as f64)
                    .on_value_changed(context.callback(Message::Slide)),
                // Wide enough for the last frame, so that the slider holds still.
                TextBlock::new()
                    .text(format!("{} of {frames}", frame + 1))
                    .min_width(8.0 * format!("{frames} of {frames}").len() as f64)
                    .opacity(0.65)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(1),
            ));
        let (icon, act) = if animation.is_playing() {
            ("\u{E769}", "Pause")
        } else {
            ("\u{E768}", "Play")
        };
        let play = Button::new()
            .content(symbol(icon, 16.0))
            .automation_name(act)
            .style(ButtonStyle::Accent)
            .on_click(context.message(Message::Toggle))
            .tooltip(format!("{act} (Space)"));
        let step = |icon, name: &str, key, by, is_enabled| {
            Button::new()
                .content(symbol(icon, 16.0))
                .automation_name(name)
                .is_enabled(is_enabled)
                .on_click(context.message(Message::Step(by)))
                .tooltip(format!("{name} ({key})"))
        };
        let repeat = ToggleButton::new()
            .content(symbol("\u{E8EE}", 16.0))
            .automation_name("Repeat")
            .is_checked(self.repeats)
            .on_is_checked_changed(context.callback(Message::Repeat))
            .tooltip("Play again from the start at the end");
        let speeds = ComboBox::new()
            .automation_name("Speed")
            .items_source(self.film.speeds.clone())
            .selected_index(self.speed)
            .on_selection_changed(context.callback(Message::Speed))
            .min_width(150.0)
            .tooltip(if animation.info().speed_set {
                "How fast to play"
            } else {
                "This file doesn’t say how fast it plays, so choose what looks right"
            });
        let row = || {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(6.0)
        };
        let buttons = Grid::new()
            .columns([GridLength::Star(1.0), GridLength::Auto])
            .children((
                row().children((
                    play,
                    step("\u{E892}", "Previous frame", "Left", -1, frame > 0),
                    step("\u{E893}", "Next frame", "Right", 1, frame + 1 < frames),
                )),
                row().grid_column(1).children((
                    repeat,
                    speeds,
                    window::details_button(self.shows_details, context.message(Message::Details)),
                )),
            ));
        StackPanel::new()
            .spacing(4.0)
            .margin(Thickness::new(12.0, 8.0, 12.0, 10.0))
            .children((position, buttons))
    }
}
