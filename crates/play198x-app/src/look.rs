//! What the apps show about a picture or an animation, and how large.

use std::time::Duration;

use play198x_core::anim::{Animation, DEFAULT_JIFFIES};
use play198x_core::motion::Motion;

/// After a sleep, moving pictures carry on rather than jump.
pub const LONGEST: Duration = Duration::from_millis(250);

/// For a file with no signature, whose format is a guess.
pub const GUESS: &str = "This kind of file doesn’t say what it is. Play198x went by its size.";

/// Frames a second, for each whole number of sixtieths worth offering.
pub const SPEEDS: [(u32, u32); 10] = [
    (60, 1),
    (30, 2),
    (20, 3),
    (15, 4),
    (12, 5),
    (10, 6),
    (6, 10),
    (5, 12),
    (2, 30),
    (1, 60),
];

/// A picture's size, and the shape of one of its pixels.
#[derive(Clone, Copy)]
pub struct Shape {
    pub size: (u32, u32),
    pub aspect: (u32, u32),
}

type Facts = Vec<(&'static str, String)>;

/// What every kind of picture has.
fn facts(shape: Shape, colours: usize) -> Facts {
    let ((width, height), (wide, tall)) = (shape.size, shape.aspect);
    let mut facts = vec![("Size", format!("{width} × {height}"))];
    if wide != tall {
        let name = if wide > tall { "Wide" } else { "Tall" };
        facts.push(("Pixels", format!("{name} ({wide}:{tall})")));
    }
    facts.push(("Palette", format!("{colours} colours")));
    facts
}

#[must_use]
pub fn picture(format: &str, shape: Shape, colours: usize, motion: Option<&Motion>) -> Facts {
    let mut all = vec![("Format", format.to_owned())];
    all.extend(facts(shape, colours));
    match motion.map_or(0, Motion::ranges) {
        0 => {}
        1 => all.push(("Cycling", "1 range".to_owned())),
        ranges => all.push(("Cycling", format!("{ranges} ranges"))),
    }
    all
}

#[must_use]
pub fn animation(animation: &Animation, shape: Shape) -> Facts {
    let info = animation.info();
    let speed = match (info.speed_set, rate(animation)) {
        (false, _) => "Not set by the file".to_owned(),
        (true, Some(rate)) => format!("{rate} frames a second"),
        (true, None) => "Set for each frame".to_owned(),
    };
    let mut all = vec![("Format", "Amiga animation".to_owned())];
    all.extend(facts(shape, animation.palette().len()));
    all.push(("Frames", info.frames.to_string()));
    all.push(("Speed", speed));
    all
}

/// Frames a second, unless they all last different times.
fn rate(animation: &Animation) -> Option<u32> {
    match animation.rate() {
        Some(rate) => Some(rate.get().into()),
        None if animation.info().speed_set => None,
        None => Some(60 / DEFAULT_JIFFIES),
    }
}

/// A menu of speeds: the file's own, then [`SPEEDS`].
#[must_use]
pub fn speeds(animation: &Animation) -> Vec<String> {
    let own = if animation.info().speed_set {
        "File’s Speed"
    } else {
        "Not Set"
    };
    let own = rate(animation).map_or_else(|| own.to_owned(), |rate| format!("{own} ({rate} fps)"));
    std::iter::once(own)
        .chain(SPEEDS.iter().map(|(rate, _)| format!("{rate} fps")))
        .collect()
}

/// The largest size, in screen pixels, that fits `space` with every pixel of
/// the picture the same size. False when it has to shrink to fit.
#[must_use]
pub fn fit(picture: (u32, u32), aspect: (u32, u32), space: (f64, f64)) -> ((f64, f64), bool) {
    let width = f64::from(picture.0) * f64::from(aspect.0);
    let height = f64::from(picture.1) * f64::from(aspect.1);
    let most = (space.0 / width).min(space.1 / height).max(0.0);
    let scale = if most >= 1.0 { most.floor() } else { most };
    ((width * scale, height * scale), most >= 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_by_whole_pixels_and_shrinks_by_any_amount() {
        let screen = |space| fit((256, 192), (1, 1), space);
        assert_eq!(screen((800.0, 600.0)), ((768.0, 576.0), true));
        assert_eq!(screen((300.0, 200.0)), ((256.0, 192.0), true));
        assert_eq!(screen((128.0, 192.0)), ((128.0, 96.0), false));
    }

    #[test]
    fn keeps_the_shape_of_a_wide_pixel() {
        let koala = fit((160, 200), (2, 1), (700.0, 700.0));
        assert_eq!(koala, ((640.0, 400.0), true));
    }
}
