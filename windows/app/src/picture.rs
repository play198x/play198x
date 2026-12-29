//! A picture, and the colours that move in it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use play198x_app::look::{self, LONGEST, Shape};
use play198x_core::decode::Image;
use play198x_core::motion::{Motion, MotionKind};
use windows::UI::ViewManagement::UISettings;
use windows_canvas::{Canvas, ColorF, DrawContext, Invalidator};
use windows_reactor::*;

use crate::details;
use crate::screen::Screen;
use crate::window::{self, File, symbol};

pub struct Picture {
    /// What to draw when nothing moves.
    still: Vec<u8>,
    motion: Option<RefCell<Motion>>,
    screen: Screen,
    details: File<details::Picture>,
    last: Cell<Option<Instant>>,
}

impl Picture {
    pub fn new(image: Image, motion: Option<Motion>, format: &str, is_guess: bool) -> Rc<Self> {
        let shape = Shape {
            size: (image.width, image.height),
            aspect: image.pixel_aspect,
        };
        let palette: Vec<_> = image.palette.iter().map(|&(r, g, b)| [r, g, b]).collect();
        let details = details::Picture {
            facts: look::picture(format, shape, palette.len(), motion.as_ref()),
            note: is_guess.then_some(look::GUESS),
            palette,
        };
        Rc::new(Self {
            still: image.rgba,
            motion: motion.map(RefCell::new),
            screen: Screen::new(shape),
            details: File::new(String::new(), details),
            last: Cell::default(),
        })
    }

    fn kind(&self) -> Option<MotionKind> {
        Some(self.motion.as_ref()?.borrow().kind())
    }

    /// Let the colours move on to now.
    fn tick(&self) {
        let now = Instant::now();
        let last = self.last.replace(Some(now)).unwrap_or(now);
        let passed = now.duration_since(last).min(LONGEST);
        if let Some(motion) = &self.motion
            && matches!(motion.borrow_mut().tick(passed), Ok(true))
        {
            self.screen.changed();
        }
    }

    /// Put the picture back as it was.
    fn stop(&self) {
        self.last.set(None);
        if let Some(motion) = &self.motion
            && matches!(motion.borrow_mut().restart(), Ok(true))
        {
            self.screen.changed();
        }
    }

    fn draw(&self, frame: &DrawContext<'_>) -> windows_canvas::Result<()> {
        frame.clear(ColorF::TRANSPARENT);
        match &self.motion {
            Some(motion) => self.screen.draw(frame, motion.borrow().rgba()),
            None => self.screen.draw(frame, &self.still),
        }
    }
}

pub struct Window {
    picture: Rc<Picture>,
    is_moving: bool,
    shows_details: bool,
    redraw: Invalidator,
}

#[derive(Clone)]
pub enum Message {
    Toggle,
    /// What the button now says, which may only repeat what it was told.
    Move(Option<bool>),
    Details,
}

impl Component for Window {
    type Input = File<Rc<Picture>>;
    type Message = Message;

    fn create(file: &Self::Input, _: &ComponentContext<Self>) -> Self {
        // A Spectrum always flashed. An Amiga picture can have cycling switched
        // on that the artist never asked for, so that waits for the reader.
        let flashes = file.content().kind() == Some(MotionKind::Flash);
        Self {
            picture: file.content().clone(),
            is_moving: flashes && allows_animations(),
            shows_details: true,
            redraw: Invalidator::new(),
        }
    }

    fn update(&mut self, message: Message, _: &ComponentContext<Self>) {
        match message {
            Message::Toggle => self.is_moving = !self.is_moving,
            Message::Move(is_moving) => self.is_moving = is_moving.unwrap_or(false),
            Message::Details => self.shows_details = !self.shows_details,
        }
        if !self.is_moving {
            self.picture.stop();
        }
        self.redraw.invalidate();
    }

    fn view(&self, file: &Self::Input, context: &mut ViewContext<Self>) -> View {
        let picture = self.picture.clone();
        let canvas = if self.is_moving {
            let picture = picture.clone();
            Canvas::animated(move |frame| {
                picture.tick();
                picture.draw(frame)
            })
        } else {
            let picture = picture.clone();
            Canvas::invalidated(&self.redraw, move |frame| picture.draw(frame))
        };
        let mut keys = Vec::new();
        let mut buttons = vec![];
        if let Some(kind) = picture.kind() {
            let (icon, label) = match kind {
                MotionKind::Flash => ("\u{E945}", "Flash"),
                _ => ("\u{E895}", "Cycle Colours"),
            };
            let tip = if self.is_moving {
                "Show the picture still (Space)"
            } else {
                "Show the colours moving (Space)"
            };
            let content = StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((symbol(icon, 16.0), TextBlock::new().text(label)));
            let button = ToggleButton::new()
                .content(content)
                .automation_name(label)
                .is_checked(self.is_moving)
                .on_is_checked_changed(context.callback(Message::Move))
                .horizontal_alignment(HorizontalAlignment::Center)
                .tooltip(tip);
            buttons.push(KeyedView::new("move", button));
            keys.push(KeyAccelerator::new(
                AcceleratorKey::Space,
                AcceleratorModifiers::None,
                context.message(Message::Toggle),
            ));
        }
        let button = window::details_button(self.shows_details, context.message(Message::Details));
        buttons.push(KeyedView::new(
            "details",
            Border::new()
                .horizontal_alignment(HorizontalAlignment::Right)
                .content(button),
        ));
        let page = Grid::new()
            .rows([GridLength::Star(1.0), GridLength::Auto])
            .children((
                Border::new()
                    .automation_name(file.name())
                    .margin(Thickness::new(12.0, 8.0, 12.0, 0.0))
                    .content(canvas),
                Grid::new()
                    .grid_row(1)
                    .margin(Thickness::new(12.0, 10.0, 12.0, 10.0))
                    .keyed_children(buttons),
            ));
        let details = self
            .shows_details
            .then(|| View::component::<details::Panel>(picture.details.clone()));
        window::show(context, file.name(), page, details, keys)
    }
}

/// Whether the reader leaves Windows' animation effects on.
fn allows_animations() -> bool {
    UISettings::new()
        .and_then(|settings| settings.AnimationsEnabled())
        .unwrap_or(true)
}
