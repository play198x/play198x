//! What the file says about itself, beside the tune.

use play198x_app::names;
use play198x_windows::player::Player;
use windows_reactor::*;

pub const WIDTH: f64 = 260.0;

/// `sounding` has a bit for each sample being heard.
pub fn panel(player: &Player, sounding: u32) -> View {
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
    let mut parts = vec![KeyedView::new(
        "facts",
        StackPanel::new().spacing(10.0).keyed_children(facts),
    )];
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
        parts.push(KeyedView::new(
            "heading",
            TextBlock::new()
                .text("Samples")
                .font_weight(FontWeight::SEMI_BOLD),
        ));
        parts.push(KeyedView::new(
            "samples",
            StackPanel::new().keyed_children(samples),
        ));
    }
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
