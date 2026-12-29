//! What is inside an archive or disk image, with the chosen file beside the list.

use std::sync::Arc;
use std::time::Duration;

use play198x_app::open::{self, Folder, Item, Opened};
use play198x_windows::sound::SAMPLE_RATE;
use windows_reactor::*;

use crate::window::{self, Content, Room, Space};

const SPACE: VirtualKey = VirtualKey(0x20);
const UP: VirtualKey = VirtualKey(0x26);
const DOWN: VirtualKey = VirtualKey(0x28);

const WIDTH: f64 = 250.0;
const FOLDER_HEIGHT: f64 = 34.0;
const FILE_HEIGHT: f64 = 44.0;
const SPACING: f64 = 2.0;

/// Long enough for the list to have its rows, so that one can take the keyboard.
const SETTLE: Duration = Duration::from_millis(100);

pub struct Archive(Arc<open::Archive>);

impl From<open::Archive> for Archive {
    fn from(archive: open::Archive) -> Self {
        Self(Arc::new(archive))
    }
}

enum Row {
    Folder(String),
    File(Item, ElementRef<Button>),
}

impl Row {
    fn height(&self) -> f64 {
        match self {
            Self::Folder(_) => FOLDER_HEIGHT,
            Self::File(..) => FILE_HEIGHT,
        }
    }
}

pub struct Page {
    /// `None` until everything inside has been looked at.
    rows: Option<Vec<Row>>,
    settle: Option<ComponentTimer>,
    selected: Option<usize>,
    content: Content,
    space: Space,
    scroller: ElementRef<ScrollView>,
    /// Counts the files chosen, so that a slow one can't replace a later one.
    choice: usize,
}

pub enum Message {
    Settled,
    /// To the file this many places away.
    Step(isize),
    Found(Vec<Folder>),
    Select(usize),
    Opened(usize, String, Box<Result<Opened, String>>),
}

impl Component for Page {
    type Input = window::Page<Archive>;
    type Message = Message;

    fn create(input: &Self::Input, context: &ComponentContext<Self>) -> Self {
        let archive = input.file.content().0.clone();
        context.spawn_background(move |_| Message::Found(archive.contents()));
        Self {
            rows: None,
            settle: None,
            selected: None,
            content: Content::Reading,
            space: Space::default(),
            scroller: ElementRef::new(),
            choice: 0,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Found(folders) => {
                let rows: Vec<Row> = folders
                    .into_iter()
                    .flat_map(|folder| {
                        let heading = (!folder.path.is_empty()).then_some(Row::Folder(folder.path));
                        heading.into_iter().chain(
                            folder
                                .items
                                .into_iter()
                                .map(|item| Row::File(item, ElementRef::new())),
                        )
                    })
                    .collect();
                let first = rows
                    .iter()
                    .position(|row| matches!(row, Row::File(item, _) if item.kind.opens));
                self.rows = Some(rows);
                self.content = Content::Refused("There is nothing in here that opens.".to_owned());
                if let Some(first) = first {
                    self.select(first, context);
                }
                self.settle = Some(context.set_timeout(SETTLE, Message::Settled));
            }
            Message::Settled => self.focus(),
            Message::Step(by) => {
                let rows = self.rows.as_deref().unwrap_or_default();
                let is_file = |it: &usize| matches!(rows.get(*it), Some(Row::File(..)));
                let next = self.selected.and_then(|it| {
                    if by < 0 {
                        (0..it).rev().find(is_file)
                    } else {
                        (it + 1..rows.len()).find(is_file)
                    }
                });
                if let Some(next) = next {
                    self.select(next, context);
                    self.focus();
                }
            }
            Message::Select(index) => self.select(index, context),
            Message::Opened(choice, name, opened) if choice == self.choice => {
                self.content = Content::new(&name, *opened);
            }
            Message::Opened(..) => {}
        }
    }

    fn view(&self, input: &Self::Input, context: &mut ViewContext<Self>) -> View {
        let room = Room {
            width: input.room.width - WIDTH,
            ..input.room
        };
        let rows = self.rows.iter().flatten().enumerate().map(|(index, row)| {
            let view = match row {
                Row::Folder(path) => folder(path),
                Row::File(item, element) => file(item, self.selected == Some(index))
                    .element_ref(element)
                    .on_click(context.callback(move |()| Message::Select(index)))
                    .tooltip(item.name.as_str()),
            };
            KeyedView::new(index.to_string(), view)
        });
        let sender = context.sender();
        let space = self.space.clone();
        // A row would take the space bar for itself.
        let keys = RoutedCallback::new(move |event: KeyEventInfo| match event.key {
            UP => sender.send(Message::Step(-1)),
            DOWN => sender.send(Message::Step(1)),
            SPACE => space.press(),
            _ => false,
        });
        let list = Border::new()
            .automation_name("Files")
            .on_preview_key_down(keys)
            .content(
                ScrollView::new().element_ref(&self.scroller).content(
                    StackPanel::new()
                        .margin(Thickness::new(6.0, 0.0, 6.0, 8.0))
                        .spacing(SPACING)
                        .keyed_children(rows),
                ),
            );
        let arrows = [(AcceleratorKey::Up, -1), (AcceleratorKey::Down, 1)].map(|(key, by)| {
            let message = context.callback(move |()| Message::Step(by));
            KeyAccelerator::new(key, AcceleratorModifiers::None, message)
        });
        Grid::new()
            .columns([GridLength::Pixel(WIDTH), GridLength::Star(1.0)])
            .key_accelerators(KeyAccelerators::new(arrows))
            .children((
                list,
                Grid::new()
                    .grid_column(1)
                    .keyed_children([self.content.view(self.choice, room, &self.space)]),
            ))
            .into()
    }
}

impl Page {
    fn select(&mut self, index: usize, context: &ComponentContext<Self>) {
        let row = self.rows.as_ref().and_then(|rows| rows.get(index));
        let Some(Row::File(item, _)) = row else {
            return;
        };
        if self.selected.replace(index) == Some(index) {
            return;
        }
        self.choice += 1;
        let archive = context.input().file.content().0.clone();
        let (choice, id, name) = (self.choice, item.id.clone(), item.name.clone());
        self.content = Content::Reading;
        self.space.set(None);
        context.spawn_background(move |_| {
            let opened = window::caught(|| archive.open_item(&id, SAMPLE_RATE));
            Message::Opened(choice, name, Box::new(opened))
        });
    }

    /// Give the selected row the keyboard, and scroll to it.
    fn focus(&self) {
        let above = self.rows.iter().flatten().take(self.selected.unwrap_or(0));
        let top: f64 = above.map(|row| row.height() + SPACING).sum();
        // Leave some of the files above it in sight.
        let to = (top - 4.0 * FILE_HEIGHT).max(0.0);
        let _ = self.scroller.request_scroll_to(0.0, to, false, |_| ());
        let row = self
            .selected
            .and_then(|it| self.rows.as_ref().and_then(|rows| rows.get(it)));
        if let Some(Row::File(_, element)) = row {
            let _ = element.request_focus();
        }
    }
}

fn line(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .text_trimming(TextTrimming::CharacterEllipsis)
}

fn folder(path: &str) -> View {
    let name = line(path)
        .font_size(12.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .opacity(0.65)
        .margin(Thickness::new(10.0, 0.0, 0.0, 4.0))
        .vertical_alignment(VerticalAlignment::Bottom);
    Border::new().height(FOLDER_HEIGHT).content(name).into()
}

fn file(item: &Item, is_selected: bool) -> Button {
    let kind = item
        .kind
        .name
        .map_or("Not recognised".into(), |it| it.to_string_lossy());
    let state = if is_selected { ", selected" } else { "" };
    let content = StackPanel::new()
        .width(WIDTH - 40.0)
        .opacity(if item.kind.opens { 1.0 } else { 0.45 })
        .children((line(&item.name), line(&kind).font_size(12.0).opacity(0.65)));
    let row = Button::new()
        .automation_name(format!("{}, {kind}{state}", item.name))
        .style(ButtonStyle::Subtle)
        .height(FILE_HEIGHT)
        .padding(Thickness::new(10.0, 2.0, 10.0, 3.0))
        .content(content);
    if is_selected {
        let fill = Color::argb(40, 128, 128, 128);
        row.background(fill)
    } else {
        row
    }
}
