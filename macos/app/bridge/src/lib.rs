//! What the Mac app needs from `play198x-app` and `play198x-core`, as a small C
//! interface.
//!
//! The app holds no format or playback logic, and neither does this crate: it
//! passes files in, and text, samples and pixels out.

mod ffi;
