//! What the file says about itself, beside the tune or picture.

use play198x_app::names;
use play198x_windows::player::Player;
use windows_reactor::*;

use crate::window::File;

pub const WIDTH: f64 = 260.0;

/// `sounding` has a bit for each sample being heard.
pub fn tune(player: &Player, sounding: u32) -> View {
    let about = &player.about;
    let length = match about.duration {
        None => "Not set by the file".to_owned(),
        Some(time) if about.loops => format!("{}, then loops", names::clock(time)),
        Some(time) => names::clock(time),
    };
    let mut facts = vec![
        ("Format", about.format.clone()),
        ("Author", about.author.clone()),
        (names::comment(player.format), about.comment.clone()),
        ("Length", length),
    ];
    if about.songs.len() > 1 {
        facts.push(("Songs", about.songs.len().to_string()));
    }
    if player.is_module() {
        facts.push(("Channels", about.channels.to_string()));
        facts.push(("Patterns", about.patterns.to_string()));
    }
    let mut parts = vec![KeyedView::new("facts", list(facts))];
    if player.is_module() {
        let samples = about.samples.iter().enumerate().map(|(slot, name)| {
            let text = TextBlock::new()
                .text(format!("{:2} {name}", slot + 1))
                .font_family("Consolas")
                .font_size(13.0)
                .text_trimming(TextTrimming::CharacterEllipsis);
            let mut row = Border::new()
                .padding(Thickness::new(6.0, 2.0, 6.0, 2.0))
                .corner_radius(CornerRadius::uniform(3.0));
            if sounding >> slot & 1 == 1 {
                row = row.background(Color::argb(64, 128, 128, 128));
            }
            KeyedView::new(slot.to_string(), row.content(text))
        });
        parts.push(KeyedView::new("heading", heading("Samples")));
        parts.push(KeyedView::new(
            "samples",
            StackPanel::new().keyed_children(samples),
        ));
    }
    scrolling(parts)
}

pub struct Picture {
    pub facts: Vec<(&'static str, String)>,
    pub note: Option<&'static str>,
    pub palette: Vec<[u8; 3]>,
}

/// A picture's details, with its colours below. They never change, so this is
/// a component of its own, which a playing animation needn't lay out again.
pub struct Panel;

impl Component for Panel {
    type Input = File<Picture>;
    type Message = ();

    fn create(_: &Self::Input, _: &ComponentContext<Self>) -> Self {
        Self
    }

    fn update(&mut self, (): (), _: &ComponentContext<Self>) {}

    fn view(&self, picture: &Self::Input, _: &mut ViewContext<Self>) -> View {
        let picture = picture.content();
        let mut parts = vec![KeyedView::new("facts", list(picture.facts.clone()))];
        if let Some(note) = picture.note {
            let note = TextBlock::new()
                .text(note)
                .font_size(12.0)
                .opacity(0.65)
                .text_wrapping(TextWrapping::Wrap);
            parts.push(KeyedView::new("note", note));
        }
        // Eight to a row puts each bright Spectrum colour under its normal one.
        let swatches = picture.palette.iter().enumerate().map(|(index, colour)| {
            let [red, green, blue] = *colour;
            let name = format!("Colour {index}: #{red:02X}{green:02X}{blue:02X}");
            let swatch = Border::new()
                .automation_name(&name)
                .background(Color::rgb(red, green, blue))
                .border_brush(Color::argb(96, 128, 128, 128))
                .border_thickness(1.0)
                .corner_radius(CornerRadius::uniform(3.0))
                .grid_column(index as i32 % 8)
                .grid_row(index as i32 / 8)
                .tooltip(name);
            KeyedView::new(index.to_string(), swatch)
        });
        let grid = Grid::new()
            .columns([GridLength::Star(1.0); 8])
            .rows(vec![
                GridLength::Pixel(22.0);
                picture.palette.len().div_ceil(8)
            ])
            .column_spacing(4.0)
            .row_spacing(4.0)
            .keyed_children(swatches);
        parts.push(KeyedView::new("heading", heading("Palette")));
        parts.push(KeyedView::new("palette", grid));
        scrolling(parts)
    }
}

fn heading(text: &str) -> TextBlock {
    TextBlock::new()
        .text(text)
        .font_weight(FontWeight::SEMI_BOLD)
}

/// Each fact under its title, leaving out empty ones.
fn list(facts: Vec<(&str, String)>) -> StackPanel {
    let facts = facts
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(title, value)| {
            let fact = StackPanel::new().spacing(1.0).children((
                TextBlock::new().text(title).font_size(12.0).opacity(0.65),
                TextBlock::new()
                    .text(value)
                    .text_wrapping(TextWrapping::Wrap)
                    .is_text_selection_enabled(true),
            ));
            KeyedView::new(title, fact)
        });
    StackPanel::new().spacing(10.0).keyed_children(facts)
}

fn scrolling(parts: Vec<KeyedView>) -> View {
    ScrollViewer::new()
        .automation_name("Details")
        .content(
            StackPanel::new()
                .spacing(14.0)
                .margin(Thickness::new(4.0, 0.0, 16.0, 16.0))
                .keyed_children(parts),
        )
        .into()
}
