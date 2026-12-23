//! What the Mac app needs from `play198x-core`, as a small C interface.
//!
//! The app holds no format or playback logic, and neither does this crate: it
//! opens a file, reports what the core says about it, and passes samples and
//! pixels on.

mod ffi;
pub mod open;
mod song;
pub mod tune;
