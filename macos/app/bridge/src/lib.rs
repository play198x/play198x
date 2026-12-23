//! What the Mac app needs from `play198x-core`, as a small C interface.
//!
//! The app holds no format or playback logic, and neither does this crate: it
//! opens a tune, reports what the core says about it, and passes samples on.

mod ffi;
pub mod tune;
