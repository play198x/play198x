//! What the native desktop apps share, between `play198x-core` and each
//! system's own interface.
//!
//! It opens a file, puts what the core says about it into words, and tracks
//! what a tune is playing for the display. Format and playback logic belongs in
//! the core, where the web player gets it too.

pub mod click;
pub mod look;
pub mod names;
pub mod notes;
pub mod open;
pub mod song;
pub mod tune;
