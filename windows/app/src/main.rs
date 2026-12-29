//! Play198x for Windows: opens a file and shows what is in it.
//!
//!   play198x [file]
//!
//! With no file it plays a built-in click, about once a second, so that eye and
//! ear can check the drawing against the sound.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod channels;
mod details;
mod film;
mod paint;
mod pattern;
mod picture;
mod screen;
mod tune;
mod window;

use std::path::Path;

use play198x_app::click;
use play198x_app::open::{Opened, open};
use play198x_windows::player::Player;
use play198x_windows::sound::SAMPLE_RATE;
use windows_reactor::App;

use crate::window::File;

fn main() -> windows_canvas::Result<()> {
    let (name, bytes) = match std::env::args_os().nth(1) {
        None => ("Sync check".to_owned(), Ok(click::module())),
        Some(path) => (
            Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            std::fs::read(&path).map_err(|error| format!("The file couldn’t be read. {error}")),
        ),
    };
    match bytes.and_then(|bytes| open(bytes, &name, SAMPLE_RATE)) {
        Ok(Opened::Tune(song)) => {
            App::run_component::<tune::Window>(File::new(name, Player::new(*song)))
        }
        Ok(Opened::Picture {
            image,
            motion,
            format,
            probable,
        }) => {
            let picture = picture::Picture::new(image, motion, &format.to_string_lossy(), probable);
            App::run_component::<picture::Window>(File::new(name, picture))
        }
        Ok(Opened::Animation(animation)) => {
            App::run_component::<film::Window>(File::new(name, film::Film::new(*animation)))
        }
        Ok(Opened::Archive(_)) => refuse(name, "This version can’t look inside archives.".into()),
        Err(message) => refuse(name, message),
    }
}

fn refuse(name: String, message: String) -> windows_canvas::Result<()> {
    App::run_component::<window::Refusal>(File::new(name, message))
}
