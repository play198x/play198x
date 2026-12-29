//! Play198x for Windows: opens a file and shows what is in it.
//!
//!   play198x [file]
//!
//! With no file it plays a built-in click, about once a second, so that eye and
//! ear can check the drawing against the sound.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod channels;
mod details;
mod film;
mod paint;
mod pattern;
mod picture;
mod screen;
mod tune;
mod window;

use windows_reactor::App;

use crate::window::{Start, Window};

fn main() -> windows_canvas::Result<()> {
    let start = std::env::args_os()
        .nth(1)
        .map_or(Start::SyncCheck, |path| Start::File(path.into()));
    App::run_component::<Window>(start)
}
