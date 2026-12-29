//! The help, which is `help.txt` laid out as pages.
//!
//! A line there starts a page (`=`), a heading (`==`), a list item (`-`) or a
//! row with a name (`name | text`). A web address becomes a link. Any other line
//! is a paragraph.

use std::cell::RefCell;
use std::rc::Rc;

use windows_reactor::*;

use crate::window::{self, MARGIN};

const TEXT: &str = include_str!("help.txt");
pub const FIRST: &str = "Open Files";
pub const SHORTCUTS: &str = "Keyboard Shortcuts";
pub const ABOUT: &str = "About Play198x";
const LICENCES: &str = "Licences";

const TITLE: &str = "Play198x Help";
const LIST: f64 = 270.0;

thread_local! {
    /// The window that is showing the help, if one is.
    static OPEN: RefCell<Option<ComponentCompletion<Message>>> = const { RefCell::new(None) };
}

/// Show the help in a window of its own, at `topic`.
pub fn show<C: Component>(topic: &'static str, context: &ComponentContext<C>) {
    let open = OPEN.take();
    let is_open = open.is_some_and(|it| it.complete(Message::Raise(topic)));
    if !is_open {
        let _ = context.open_window::<Help>(topic);
    }
}

fn topics() -> impl Iterator<Item = (&'static str, &'static str)> {
    let pages = TEXT.strip_prefix("= ").unwrap_or(TEXT).split("\n= ");
    pages.map(|page| page.split_once('\n').unwrap_or((page, "")))
}

pub struct Help {
    topic: &'static str,
    /// The licences of what is inside the app, if it is packaged.
    licences: Option<Rc<str>>,
}

pub enum Message {
    Go(&'static str),
    /// The reader asked for help again, from another window.
    Raise(&'static str),
    Close,
}

impl Component for Help {
    type Input = &'static str;
    type Message = Message;

    fn create(topic: &Self::Input, context: &ComponentContext<Self>) -> Self {
        OPEN.set(Some(context.completion()));
        let licences = std::env::current_exe()
            .and_then(|it| std::fs::read_to_string(it.with_file_name("licences.txt")))
            .ok();
        Self {
            topic,
            licences: licences.map(Into::into),
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Go(topic) => self.topic = topic,
            Message::Raise(topic) => {
                self.topic = topic;
                OPEN.set(Some(context.completion()));
                let _ = context.activate_window();
            }
            Message::Close => {
                let _ = context.close_window();
            }
        }
    }

    fn view(&self, _: &Self::Input, context: &mut ViewContext<Self>) -> View {
        context.window_visuals(window::visuals().client_size(880.0, 640.0));
        let titles = topics().map(|(title, _)| title);
        let titles = titles.chain(self.licences.as_ref().map(|_| LICENCES));
        let links = titles.map(|title| {
            let is_shown = title == self.topic;
            let state = if is_shown { ", selected" } else { "" };
            let mut link = Button::new()
                .style(ButtonStyle::Subtle)
                .automation_name(format!("{title}{state}"))
                .on_click(context.callback(move |()| Message::Go(title)))
                .content(TextBlock::new().text(title).width(LIST - 40.0));
            if is_shown {
                link = link.background(window::SELECTED);
            }
            KeyedView::new(title, link)
        });
        let links = StackPanel::new()
            .spacing(2.0)
            .margin(Thickness::new(6.0, 0.0, 6.0, 0.0))
            .keyed_children(links);
        let text = topics()
            .find(|(title, _)| *title == self.topic)
            .map_or("", |(_, text)| text);
        // A new scroller for each page, so that every page starts at its top.
        let page = match &self.licences {
            Some(licences) if self.topic == LICENCES => long_text(licences),
            _ => body(self.topic, text),
        };
        let page = ScrollView::new().content(page);
        let page = Grid::new()
            .grid_column(1)
            .keyed_children([KeyedView::new(self.topic, page)]);
        let sender = context.sender();
        let keys = RoutedCallback::new(move |event: KeyEventInfo| {
            let closes = event.key == window::ESCAPE
                || (event.key == window::W && event.modifiers.contains(InputModifiers::CONTROL));
            closes && sender.send(Message::Close)
        });
        let content = Border::new().on_preview_key_down(keys).content(
            Grid::new()
                .columns([GridLength::Pixel(LIST), GridLength::Star(1.0)])
                .children((links, page)),
        );
        context.window_frame(TITLE, content)
    }
}

fn body(topic: &str, text: &'static str) -> StackPanel {
    let mut parts = vec![title(topic).into()];
    parts.extend(text.lines().map(line));
    let parts = parts
        .into_iter()
        .enumerate()
        .map(|(index, part)| KeyedView::new(index.to_string(), part));
    StackPanel::new()
        .spacing(10.0)
        .max_width(560.0)
        .horizontal_alignment(HorizontalAlignment::Left)
        .margin(Thickness::new(MARGIN, 0.0, MARGIN * 2.0, MARGIN * 2.0))
        .keyed_children(parts)
}

/// The licences. Three line breaks part one from the next.
fn long_text(text: &str) -> StackPanel {
    let parts = text.split("\n\n\n").map(paragraph);
    let parts = std::iter::once(title(LICENCES))
        .chain(parts)
        .enumerate()
        .map(|(index, part)| KeyedView::new(index.to_string(), part));
    StackPanel::new()
        .spacing(28.0)
        .max_width(600.0)
        .horizontal_alignment(HorizontalAlignment::Left)
        .margin(Thickness::new(MARGIN, 0.0, MARGIN * 2.0, MARGIN * 2.0))
        .keyed_children(parts)
}

fn line(line: &'static str) -> View {
    if let Some((name, text)) = line.split_once(" | ") {
        return Grid::new()
            .columns([GridLength::Pixel(160.0), GridLength::Star(1.0)])
            .column_spacing(12.0)
            .children((
                paragraph(name).font_weight(FontWeight::SEMI_BOLD),
                paragraph(text).grid_column(1),
            ))
            .into();
    }
    if let Some(heading) = line.strip_prefix("== ") {
        return paragraph(heading)
            .font_size(16.0)
            .font_weight(FontWeight::SEMI_BOLD)
            .margin(Thickness::new(0.0, 10.0, 0.0, 0.0))
            .automation_heading_level(AutomationHeadingLevel::Level2)
            .into();
    }
    if let Some(item) = line.strip_prefix("- ") {
        return Grid::new()
            .columns([GridLength::Pixel(18.0), GridLength::Star(1.0)])
            .children((paragraph("•"), paragraph(item).grid_column(1)))
            .into();
    }
    if line.starts_with("https://") {
        let link = HyperlinkButton::new().content(line).navigate_uri(line);
        return link.map_or_else(|_| paragraph(line).into(), Into::into);
    }
    paragraph(&line.replace("{version}", env!("CARGO_PKG_VERSION"))).into()
}

fn title(text: &str) -> TextBlock {
    paragraph(text)
        .font_size(24.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .automation_heading_level(AutomationHeadingLevel::Level1)
}

fn paragraph(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .text_wrapping(TextWrapping::Wrap)
        .is_text_selection_enabled(true)
}
