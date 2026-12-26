//! `Motion` through the JavaScript boundary. The core tests the drawing.

#![allow(clippy::unwrap_used)]

use play198x_web::{Motion, decode_image, probe};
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

#[wasm_bindgen_test]
fn an_atari_st_picture_opens_and_cycles() {
    // Register 0 black and register 1 white change places every sixtieth of a
    // second. The first pixel is register 1.
    let mut neo = vec![0; 32_128];
    neo[6..8].copy_from_slice(&[0x07, 0x77]);
    neo[48..52].copy_from_slice(&[0x80, 0x01, 0x80, 0x01]);
    neo[128] = 0x80;
    let found = probe(&neo).unwrap();
    assert_eq!(found.format(), "neochrome");
    let picture = decode_image(&neo, "neochrome").unwrap();
    assert_eq!((picture.width(), picture.height()), (320, 200));
    assert_eq!(picture.rgba()[..5], [255, 255, 255, 255, 0]);
    let mut motion = Motion::open(&neo, "neochrome").unwrap().unwrap();
    assert!(motion.tick(17.0).unwrap());
    assert_eq!(motion.rgba()[..5], [0, 0, 0, 255, 255]);

    let mut degas = vec![0; 32_034];
    degas[1] = 1;
    assert_eq!(probe(&degas).unwrap().format(), "degas");
    let picture = decode_image(&degas, "degas").unwrap();
    assert_eq!((picture.pixel_aspect_w(), picture.pixel_aspect_h()), (1, 2));
}
