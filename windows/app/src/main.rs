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
mod help;
mod inbox;
mod media;
mod paint;
mod pattern;
mod picture;
mod screen;
mod tune;
mod window;

use std::path::PathBuf;

use play198x_windows::win32;
use windows_reactor::App;

use crate::window::{Start, Window};

/// Plays a built-in click, about once a second, so that eye and ear can check the
/// drawing against the sound.
const SYNC_CHECK: &str = "--sync-check";

fn main() -> windows_canvas::Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.first().is_some_and(|it| it == SYNC_CHECK) {
        return App::run_component::<Window>(Start::SyncCheck);
    }
    let mut files: Vec<PathBuf> = arguments
        .iter()
        .map(|it| std::path::absolute(it).unwrap_or_else(|_| it.into()))
        .collect();
    // One copy opens everything, so that only one tune plays at a time.
    let user = std::env::var("USERNAME").unwrap_or_default();
    let name = format!("io.github.play198x.Play198x.{user}");
    if !win32::listen(&name, inbox::deliver) && win32::hand_over(&name, &files).is_ok() {
        return Ok(());
    }
    let start = if files.is_empty() {
        Start::Empty
    } else {
        Start::File(files.remove(0))
    };
    if !files.is_empty() {
        inbox::deliver(files);
    }
    App::run_component::<Window>(start)
}
