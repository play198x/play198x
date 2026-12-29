//! Play198x for Windows: opens a file and shows what is in it.
//!
//!   play198x [file]
//!
//! With no file it plays a built-in click, about once a second, so that eye and
//! ear can check the drawing against the sound.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod channels;
mod details;
mod paint;
mod pattern;
mod tune;

use std::path::Path;

use play198x_app::click;
use play198x_app::open::{Opened, open};
use play198x_windows::player::Player;
use play198x_windows::sound::SAMPLE_RATE;
use windows_reactor::App;

fn main() -> windows_canvas::Result<()> {
    let (name, player) = match std::env::args_os().nth(1) {
        None => ("Sync check".to_owned(), load(click::module(), "Sync check")),
        Some(path) => {
            let name = Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let player = std::fs::read(&path)
                .map_err(|error| format!("The file couldn’t be read. {error}"))
                .and_then(|bytes| load(bytes, &name));
            (name, player)
        }
    };
    App::run_component::<tune::Window>(tune::File::new(name, player))
}

fn load(bytes: Vec<u8>, name: &str) -> Result<std::rc::Rc<Player>, String> {
    match open(bytes, name, SAMPLE_RATE)? {
        Opened::Tune(song) => Ok(Player::new(*song)),
        _ => Err("This version only plays tunes.".to_owned()),
    }
}
