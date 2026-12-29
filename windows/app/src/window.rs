//! A window: the file it was given, once that has been read.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use play198x_app::click;
use play198x_app::open::{Opened, open};
use play198x_windows::player::Player;
use play198x_windows::sound::SAMPLE_RATE;
use play198x_windows::win32;
use windows_reactor::*;

use crate::{archive, details, film, help, inbox, picture, tune};

pub const MARGIN: f64 = 16.0;

/// Behind the row that is selected in a list.
pub const SELECTED: Color = Color::argb(40, 128, 128, 128);

const APP: &str = "Play198x";

const O: VirtualKey = VirtualKey(0x4F);
pub const W: VirtualKey = VirtualKey(0x57);
pub const ESCAPE: VirtualKey = VirtualKey(0x1B);
const F1: VirtualKey = VirtualKey(0x70);
const F9: VirtualKey = VirtualKey(0x78);
/// The key with `/` and `?` on it.
const SLASH: VirtualKey = VirtualKey(0xBF);

/// Shown when the code that opens files panics.
pub const WENT_WRONG: &str = "Something went wrong inside Play198x.";

/// A file's name, and what is in it. Copies share the one file.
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

/// What a page needs to know about the window it is in.
#[derive(Clone, Copy, PartialEq)]
pub struct Room {
    pub width: f64,
    pub shows_details: bool,
    pub is_dark: bool,
}

/// What the space bar does to the page that is showing. A list beside the page
/// needs this, because the space bar would otherwise press the row it is on.
#[derive(Clone, Default)]
pub struct Space(Rc<RefCell<Option<Callback<()>>>>);

impl Space {
    pub fn set(&self, act: Option<Callback<()>>) {
        self.0.replace(act);
    }

    /// Whether there was anything to do.
    pub fn press(&self) -> bool {
        let act = self.0.borrow().clone();
        act.inspect(|act| act.call(())).is_some()
    }
}

/// There is one for each window.
impl PartialEq for Space {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What a page is given: its file, and the room it has.
pub struct Page<T> {
    pub file: File<T>,
    pub room: Room,
    pub space: Space,
}

impl<T> Clone for Page<T> {
    fn clone(&self) -> Self {
        Self {
            file: self.file.clone(),
            room: self.room,
            space: self.space.clone(),
        }
    }
}

impl<T> PartialEq for Page<T> {
    fn eq(&self, other: &Self) -> bool {
        self.file == other.file && self.room == other.room && self.space == other.space
    }
}

/// A page with its details beside it.
pub fn beside(
    page: impl Into<View>,
    details: Option<View>,
    keys: impl IntoIterator<Item = KeyAccelerator>,
) -> View {
    let mut columns = vec![KeyedView::new("page", page.into())];
    if let Some(details) = details {
        let panel = Border::new()
            .grid_column(1)
            .width(details::WIDTH)
            .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
            .content(details);
        columns.push(KeyedView::new("details", panel));
    }
    Grid::new()
        .columns([GridLength::Star(1.0), GridLength::Auto])
        .key_accelerators(KeyAccelerators::new(keys))
        .keyed_children(columns)
        .into()
}

/// How every window looks.
pub fn visuals() -> WindowVisuals {
    let visuals = WindowVisuals::new().backdrop(SystemBackdrop::Mica);
    let icon = std::env::current_exe()
        .ok()
        .map(|it| it.with_file_name("play198x.ico"))
        .filter(|it| it.exists());
    match icon.as_ref().and_then(|it| it.to_str()) {
        Some(icon) => visuals.icon(icon),
        None => visuals,
    }
}

/// One of Windows' own symbols.
pub fn symbol(glyph: &str, size: f64) -> FontIcon {
    FontIcon::new().glyph(glyph).font_size(size)
}

/// A few words in the middle of the space.
pub fn notice(title: &str, text: &str) -> View {
    let line = |text: &str| {
        TextBlock::new()
            .text(text)
            .text_wrapping(TextWrapping::Wrap)
            .text_alignment(TextAlignment::Center)
            .horizontal_alignment(HorizontalAlignment::Center)
    };
    StackPanel::new()
        .spacing(8.0)
        .max_width(460.0)
        .margin(MARGIN * 2.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Center)
        .children((
            line(title)
                .font_size(20.0)
                .font_weight(FontWeight::SEMI_BOLD),
            line(text).opacity(0.75),
        ))
        .into()
}

/// What a window, or the space beside an archive's list, can hold.
pub enum Content {
    Nothing,
    Reading,
    Tune(File<Rc<Player>>),
    Picture(File<Rc<picture::Picture>>),
    Film(File<Rc<film::Film>>),
    Archive(File<archive::Archive>),
    Refused(String),
}

impl Content {
    pub fn new(name: &str, opened: Result<Opened, String>) -> Self {
        let name = name.to_owned();
        match opened {
            Ok(Opened::Tune(song)) => Self::Tune(File::new(name, Player::new(*song))),
            Ok(Opened::Picture {
                image,
                motion,
                format,
                probable,
            }) => {
                let format = format.to_string_lossy();
                let picture = picture::Picture::new(image, motion, &format, probable);
                Self::Picture(File::new(name, picture))
            }
            Ok(Opened::Animation(animation)) => {
                Self::Film(File::new(name, film::Film::new(*animation)))
            }
            Ok(Opened::Archive(archive)) => Self::Archive(File::new(name, archive.into())),
            Err(message) => Self::Refused(format!("{name}: {message}")),
        }
    }

    /// `key` must differ for each file, or one would take over another's page.
    pub fn view(&self, key: usize, room: Room, space: &Space) -> KeyedView {
        fn page<C: Component<Input = Page<T>>, T>(
            file: &File<T>,
            room: Room,
            space: &Space,
        ) -> View {
            let (file, space) = (file.clone(), space.clone());
            View::component::<C>(Page { file, room, space })
        }
        let view = match self {
            Self::Nothing => notice(
                "Open a File",
                "Choose Open, or drop files here. Play198x plays and shows music, pictures and \
                 animations from the Amiga, Spectrum, C64, Atari ST and more.",
            ),
            Self::Reading => ProgressRing::new()
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .into(),
            Self::Tune(file) => page::<tune::Tune, _>(file, room, space),
            Self::Picture(file) => page::<picture::Page, _>(file, room, space),
            Self::Film(file) => page::<film::Page, _>(file, room, space),
            Self::Archive(file) => page::<archive::Page, _>(file, room, space),
            Self::Refused(message) => notice("Can’t Open This File", message),
        };
        KeyedView::new(key.to_string(), view)
    }

    fn has_details(&self) -> bool {
        matches!(
            self,
            Self::Tune(_) | Self::Picture(_) | Self::Film(_) | Self::Archive(_)
        )
    }
}

/// Everything that isn't about the file itself.
fn menu(context: &ViewContext<Window>) -> View {
    let items = [
        MenuItem::item(help::SHORTCUTS, "Keyboard shortcuts"),
        MenuItem::item(help::FIRST, "Help"),
        MenuItem::separator("about line"),
        MenuItem::item(help::ABOUT, "About Play198x"),
    ];
    let chosen = context.callback(|key: Key| {
        let topics = [help::SHORTCUTS, help::FIRST, help::ABOUT];
        let topic = topics.into_iter().find(|it| key.as_str() == Some(it));
        Message::Help(topic.unwrap_or(help::FIRST))
    });
    Button::new()
        .content(symbol("\u{E712}", 16.0))
        .automation_name("More")
        .style(ButtonStyle::Subtle)
        .menu(Menu::new(items, chosen))
}

/// What to put in a new window.
#[derive(Clone, PartialEq)]
pub enum Start {
    Empty,
    File(PathBuf),
    /// A built-in click, about once a second, so that eye and ear can check the
    /// drawing against the sound.
    SyncCheck,
}

pub struct Window {
    name: String,
    content: Content,
    /// Counts the files this window has shown.
    file: usize,
    room: Room,
    space: Space,
    /// The dialog is open.
    is_choosing: bool,
}

pub enum Message {
    Opened(Box<Result<Opened, String>>),
    Details,
    Scheme(ColorScheme),
    Size(WindowSize),
    Choose,
    /// With this window's handle, which the dialog needs.
    Ask(isize),
    Chosen(Vec<PathBuf>),
    Dropped(Vec<PathBuf>),
    /// Files from another copy of the app, or none for a new window.
    Arrived(Vec<PathBuf>),
    Help(&'static str),
    Close,
}

impl Component for Window {
    type Input = Start;
    type Message = Message;

    fn create(start: &Start, context: &ComponentContext<Self>) -> Self {
        let mut window = Self {
            name: String::new(),
            content: Content::Nothing,
            file: 0,
            room: Room {
                width: 960.0,
                shows_details: true,
                is_dark: false,
            },
            space: Space::default(),
            is_choosing: false,
        };
        inbox::join(context.completion());
        match start {
            Start::Empty => window.name = APP.to_owned(),
            Start::File(path) => window.read(path, context),
            Start::SyncCheck => {
                window.name = "Sync check".to_owned();
                window.content = Content::new(&window.name, open(click::module(), "", SAMPLE_RATE));
            }
        }
        window
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Opened(opened) => {
                self.content = Content::new(&self.name, *opened);
                self.file += 1;
            }
            Message::Details => self.room.shows_details = !self.room.shows_details,
            Message::Scheme(scheme) => self.room.is_dark = matches!(scheme, ColorScheme::Dark),
            Message::Size(size) => self.room.width = size.width,
            Message::Choose if self.is_choosing => {}
            Message::Choose => {
                self.is_choosing =
                    context.run_window(|window| Message::Ask(window.as_raw() as isize));
            }
            Message::Ask(window) => {
                context.spawn_background(move |_| Message::Chosen(win32::choose_files(window)));
            }
            Message::Chosen(files) => {
                self.is_choosing = false;
                self.open_all(files, context);
            }
            Message::Dropped(files) => self.open_all(files, context),
            Message::Arrived(files) => {
                if files.is_empty() {
                    let _ = context.open_window::<Self>(Start::Empty);
                } else {
                    let is_reused = matches!(self.content, Content::Nothing);
                    self.open_all(files, context);
                    if is_reused {
                        let _ = context.activate_window();
                    }
                }
            }
            Message::Help(topic) => help::show(topic, context),
            Message::Close => {
                let _ = context.close_window();
            }
        }
    }

    fn view(&self, _: &Start, context: &mut ViewContext<Self>) -> View {
        context.on_color_scheme(context.callback(Message::Scheme));
        context.on_window_size(context.callback(Message::Size));
        // Room for a 320-pixel picture at twice its size, beside its details.
        context.window_visuals(visuals().client_size(960.0, 640.0));
        context.window_title(&self.name);
        let open = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((symbol("\u{E8E5}", 16.0), TextBlock::new().text("Open…")));
        let open = Button::new()
            .content(open)
            .automation_name("Open…")
            .style(ButtonStyle::Subtle)
            .on_click(context.callback(|()| Message::Choose))
            .tooltip("Open files (Ctrl+O)");
        let mut buttons = vec![KeyedView::new("open", open)];
        if self.content.has_details() {
            let name = if self.room.shows_details {
                "Hide details"
            } else {
                "Show details"
            };
            let button = Button::new()
                .content(symbol("\u{E946}", 16.0))
                .automation_name(name)
                .style(ButtonStyle::Subtle)
                .on_click(context.callback(|()| Message::Details))
                .tooltip(format!("{name} (F9)"));
            buttons.push(KeyedView::new("details", button));
        }
        buttons.push(KeyedView::new("menu", menu(context)));
        let bar = TitleBar::new().title(&self.name).right_header(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(4.0)
                .keyed_children(buttons),
        );
        let content = Grid::new().grid_row(1).keyed_children([self.content.view(
            self.file,
            self.room,
            &self.space,
        )]);
        let sender = context.sender();
        let has_details = self.content.has_details();
        let keys = RoutedCallback::new(move |event: KeyEventInfo| {
            let control = event.modifiers.contains(InputModifiers::CONTROL);
            let message = match event.key {
                O if control => Message::Choose,
                W if control => Message::Close,
                SLASH if control => Message::Help(help::SHORTCUTS),
                F1 => Message::Help(help::FIRST),
                F9 if has_details => Message::Details,
                _ => return false,
            };
            sender.send(message)
        });
        Border::new()
            // Files can't be dropped where there is nothing at all.
            .background(Color::argb(0, 0, 0, 0))
            .drop_policy(DragDropPolicy::new().storage_items(
                DragDropAction::new(DragDropOperation::Copy).caption("Open in Play198x"),
            ))
            .on_drop(context.callback(|dropped| {
                Message::Dropped(match dropped {
                    DroppedData::StorageItems(items) => {
                        items.into_iter().map(|it| it.path.into()).collect()
                    }
                    _ => Vec::new(),
                })
            }))
            .on_preview_key_down(keys)
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::Star(1.0)])
                    .children((bar, content)),
            )
            .into()
    }
}

impl Window {
    /// Open each file in a window of its own, starting with this one if it is
    /// still empty.
    fn open_all(&mut self, files: Vec<PathBuf>, context: &ComponentContext<Self>) {
        for file in files {
            if matches!(self.content, Content::Nothing) {
                self.read(&file, context);
            } else {
                let _ = context.open_window::<Self>(Start::File(file));
            }
        }
    }

    /// An animation takes a moment, because every frame is checked.
    fn read(&mut self, path: &Path, context: &ComponentContext<Self>) {
        self.name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.content = Content::Reading;
        let (path, name) = (path.to_owned(), self.name.clone());
        context.spawn_background(move |_| {
            Message::Opened(Box::new(caught(|| {
                let bytes = std::fs::read(&path)
                    .map_err(|error| format!("The file couldn’t be read. {error}"))?;
                open(bytes, &name, SAMPLE_RATE)
            })))
        });
    }
}

/// Turn a panic while opening a file into a message, not a dead window.
pub fn caught(
    work: impl FnOnce() -> Result<Opened, String> + std::panic::UnwindSafe,
) -> Result<Opened, String> {
    std::panic::catch_unwind(work).unwrap_or_else(|_| Err(WENT_WRONG.to_owned()))
}
