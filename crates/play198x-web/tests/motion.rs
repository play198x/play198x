//! `Motion` through the JavaScript boundary. The core tests the drawing.

#![allow(clippy::unwrap_used)]

use play198x_web::{Motion, decode_image};
use wasm_bindgen_test::wasm_bindgen_test;

/// White ink on blue, with `first` as the first cell's attribute.
fn screen(first: u8) -> Vec<u8> {
    let mut bytes = vec![0xF0; 6_144];
    bytes.extend([0b0000_1111; 768]);
    bytes[6_144] = first;
    bytes
}

#[wasm_bindgen_test]
fn a_flashing_screen_moves_and_goes_back() {
    let bytes = screen(0b1000_1111);
    let still = decode_image(&bytes, "scr").unwrap().rgba();
    let mut motion = Motion::open(&bytes, "scr").unwrap().unwrap();
    assert_eq!((motion.kind().as_str(), motion.ranges()), ("flash", 0));
    assert_eq!(motion.rgba(), still);
    assert_eq!(motion.rgba_len(), still.len());

    assert!(!motion.tick(f64::NAN).unwrap());
    assert!(motion.tick(320.0).unwrap());
    assert_ne!(motion.rgba(), still);
    assert!(motion.restart().unwrap());
    assert_eq!(motion.rgba(), still);
}

#[wasm_bindgen_test]
fn a_still_picture_has_no_motion() {
    assert!(Motion::open(&screen(0b0000_1111), "scr").unwrap().is_none());
    assert!(Motion::open(&[], "scr").is_err());
    assert!(Motion::open(&[], "no-such-format").is_err());
}
