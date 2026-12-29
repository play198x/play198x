//! What every kind of window has: a name, and details that can be hidden.

use std::rc::Rc;

use windows_reactor::*;

use crate::details;

pub const MARGIN: f64 = 16.0;

/// What `main` hands a window: the file's name, and what is in it.
pub struct File<T>(Rc<(String, T)>);

impl<T> File<T> {
    pub fn new(name: String, content: T) -> Self {
        Self(Rc::new((name, content)))
    }

    pub fn name(&self) -> &str {
        &self.0.0
    }

    pub fn content(&self) -> &T {
        &self.0.1
    }
}

impl<T> Clone for File<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// It never changes.
impl<T> PartialEq for File<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Give the window its name and look, and put `details` beside `page`.
pub fn show<C: Component>(
    context: &mut ViewContext<C>,
    name: &str,
    page: impl Into<View>,
    details: Option<View>,
    keys: Vec<KeyAccelerator>,
) -> View {
    context.window_visuals(
        WindowVisuals::new()
            .client_size(960.0, 640.0)
            .backdrop(SystemBackdrop::Mica),
    );
    let mut columns = vec![KeyedView::new("page", page.into())];
    if let Some(details) = details {
        let panel = Border::new()
            .grid_column(1)
            .width(details::WIDTH)
            .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
            .content(details);
        columns.push(KeyedView::new("details", panel));
    }
    let content = Grid::new()
        .columns([GridLength::Star(1.0), GridLength::Auto])
        .key_accelerators(KeyAccelerators::new(keys))
        .keyed_children(columns);
    context.window_frame(name, content)
}

/// The button that shows and hides the details.
pub fn details_button(shows_details: bool, press: Callback<()>) -> View {
    Button::new()
        .content(symbol("\u{E946}", 16.0))
        .automation_name(if shows_details {
            "Hide details"
        } else {
            "Show details"
        })
        .style(ButtonStyle::Subtle)
        .on_click(press)
        .tooltip("Details")
}

/// One of Windows' own symbols.
pub fn symbol(glyph: &str, size: f64) -> FontIcon {
    FontIcon::new().glyph(glyph).font_size(size)
}

/// Why a file can't be shown.
pub struct Refusal;

impl Component for Refusal {
    type Input = File<String>;
    type Message = ();

    fn create(_: &Self::Input, _: &ComponentContext<Self>) -> Self {
        Self
    }

    fn update(&mut self, (): (), _: &ComponentContext<Self>) {}

    fn view(&self, file: &Self::Input, context: &mut ViewContext<Self>) -> View {
        let message = TextBlock::new()
            .text(file.content())
            .text_wrapping(TextWrapping::Wrap)
            .margin(MARGIN);
        show(context, file.name(), message, None, Vec::new())
    }
}
