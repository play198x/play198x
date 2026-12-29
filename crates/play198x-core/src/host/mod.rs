//! A host: RAM, a CPU, a clock and a sound chip, assembled to run someone
//! else's code. Not a machine — no keyboard, no display, no disk, no ROM.

#[cfg(feature = "sap")]
pub mod atari;
#[cfg(feature = "sid")]
pub mod c64;
#[cfg(feature = "gbs")]
pub mod game_boy;
#[cfg(feature = "ay")]
pub mod memory;
#[cfg(feature = "nsf")]
pub mod nes;
#[cfg(feature = "spc")]
pub mod snes;
#[cfg(feature = "ay")]
pub mod spectrum;
