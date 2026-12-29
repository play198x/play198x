//! Each channel's wave, note and sample. Clicking one mutes it.

use std::rc::Rc;

use play198x_app::tune::steady;
use play198x_app::{names, notes};
use play198x_windows::player::Player;
use windows_canvas::{DrawContext, PathBuilder, Rect, Result, RoundedRect, Vector2};
use windows_reactor::*;

use crate::paint::Paint;
use crate::pattern::GUTTER;
use crate::tune::{Message, Window};

pub const GAP: f64 = 6.0;
/// Frames across a wave: 16 ms.
const WAVE: usize = 768;
/// Too narrow for a channel's name and note.
const NARROW: f64 = 134.0;
const LINE: f32 = 18.0;
const PAD: f32 = 8.0;

/// How many channels go in a row. A module's stay in one, above the pattern's
/// columns. Others take two rows when they are short of room, which puts two
/// chips' channels one above the other.
pub fn per_row(player: &Player, width: f64) -> usize {
    let channels = usize::from(player.about.channels).max(1);
    if player.is_module() || channels <= 4 || width / channels as f64 >= NARROW {
        channels
    } else {
        channels.div_ceil(2)
    }
}

/// Clear buttons, which lie over the drawing.
pub fn buttons(player: &Player, per_row: usize, context: &ViewContext<Window>) -> View {
    let channels = usize::from(player.about.channels);
    let buttons = (0..channels).map(|channel| {
        let is_muted = player.muted() >> channel & 1 == 1;
        let spoken = names::spoken(&names::channel(
            player.format,
            player.about.channels,
            channel,
        ));
        let (act, tip) = if is_muted {
            ("Unmute", format!("Click to unmute {spoken}."))
        } else {
            ("Mute", format!("Click to mute {spoken}."))
        };
        let menu = Menu::new(
            [
                MenuItem::item("mute", act),
                MenuItem::item("solo", "Play Only This Channel"),
                MenuItem::item("all", "Play All Channels"),
            ],
            context.callback(move |key: Key| match key.as_str() {
                Some("mute") => Message::Mute(channel),
                Some("solo") => Message::Solo(channel),
                _ => Message::PlayAll,
            }),
        );
        let button = Button::new()
            .automation_name(format!("{act} {spoken}"))
            .style(ButtonStyle::Subtle)
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .vertical_alignment(VerticalAlignment::Stretch)
            .on_click(context.message(Message::Mute(channel)))
            .tooltip(format!("{tip} Right-click for more."));
        // On the button itself, the menu would open instead of the click.
        let place = Border::new()
            .grid_column((channel % per_row) as i32)
            .grid_row((channel / per_row) as i32)
            .content(button)
            .menu(menu);
        KeyedView::new(channel.to_string(), place)
    });
    Grid::new()
        .columns(vec![GridLength::Star(1.0); per_row])
        .rows(vec![
            GridLength::Star(1.0);
            channels.div_ceil(per_row).max(1)
        ])
        .column_spacing(GAP)
        .row_spacing(GAP)
        .margin(Thickness::new(gutter(player), 0.0, 0.0, 0.0))
        .keyed_children(buttons)
        .into()
}

fn gutter(player: &Player) -> f64 {
    if player.is_module() { GUTTER } else { 0.0 }
}

/// Lays out the same grid as [`buttons`].
pub fn draw(
    frame: &DrawContext<'_>,
    player: &Rc<Player>,
    per_row: usize,
    paint: &Paint,
) -> Result<()> {
    let (gutter, gap) = (gutter(player) as f32, GAP as f32);
    let channels = usize::from(player.about.channels);
    let rows = channels.div_ceil(per_row).max(1);
    let width = (frame.width - gutter - gap * (per_row - 1) as f32) / per_row as f32;
    let height = (frame.height - gap * (rows - 1) as f32) / rows as f32;
    if width < PAD * 3.0 || height < LINE {
        return Ok(());
    }
    let moment = player.moment();
    for channel in 0..channels {
        let area = Rect::from_xywh(
            gutter + (width + gap) * (channel % per_row) as f32,
            (height + gap) * (channel / per_row) as f32,
            width,
            height,
        );
        let sounding = moment.channels.get(channel).copied().unwrap_or_default();
        strip(frame, player, channel, sounding, area, paint)?;
    }
    Ok(())
}

fn strip(
    frame: &DrawContext<'_>,
    player: &Player,
    channel: usize,
    (sample, note): (u8, u8),
    area: Rect,
    paint: &Paint,
) -> Result<()> {
    let is_muted = player.muted() >> channel & 1 == 1;
    let level = if is_muted { 0.4 } else { 1.0 };
    let card = RoundedRect::new(area, 4.0, 4.0);
    frame.fill_rounded_rect(&card, &paint.ink(frame, 0.04)?);
    let ink = paint.ink(frame, 0.9 * level)?;
    let dim = paint.ink(frame, 0.6 * level)?;
    let (left, top) = (area.left + PAD, area.top + PAD);
    let (right, bottom) = (area.right - PAD, area.bottom - PAD);
    let write = |text: &str, x: f32, y: f32, to: f32, brush: &_| {
        let rect = Rect::from_xywh(x, y, (to - x).max(0.0), LINE);
        frame.with_clip(&rect, || frame.draw_text(text, &paint.mono, &rect, brush));
    };

    let name = names::channel(player.format, player.about.channels, channel);
    let (note, sample) = if !player.is_module() {
        (notes::midi(note), None)
    } else if let Some(slot) = sample.checked_sub(1) {
        let named = player.about.samples.get(usize::from(slot));
        let named = named.map_or("", String::as_str);
        (notes::tracker(note), Some(format!("{sample} {named}")))
    } else {
        (String::new(), Some(String::new()))
    };
    // Consolas is this much of its size wide.
    let letter = 13.0 * 0.55;
    let speaker = right - 14.0;
    write(&name, left, top, speaker, &dim);
    let after = left + letter * (name.chars().count() + 1) as f32;
    write(&note, after, top, speaker, &ink);
    let icon = if is_muted { "\u{E74F}" } else { "\u{E767}" };
    let place = Rect::from_xywh(speaker, top + 1.0, 14.0, LINE);
    frame.draw_text(icon, &paint.icons, &place, &dim);

    let mut wave_bottom = bottom;
    if let Some(sample) = sample {
        wave_bottom -= LINE;
        write(&sample, left, wave_bottom, right, &dim);
    }
    let wave_top = top + LINE;
    if wave_bottom - wave_top < 4.0 {
        return Ok(());
    }
    let mut samples = [0; WAVE * 2];
    player.wave(channel, &mut samples);
    let half = (wave_bottom - wave_top) / 2.0;
    let mut points = steady(&samples, WAVE)
        .iter()
        .enumerate()
        .map(|(index, sample)| Vector2 {
            x: left + (right - left) * index as f32 / (WAVE - 1) as f32,
            y: wave_top + half * (1.0 - f32::from(*sample) / 128.0),
        });
    let Some(first) = points.next() else {
        return Ok(());
    };
    let path = points
        .fold(
            PathBuilder::new(frame.device())?.begin_hollow(first),
            |path, point| path.line_to(point),
        )
        .end_open()
        .build()?;
    frame.draw_path(&path, &paint.accent(frame, level)?, 1.25);
    Ok(())
}
