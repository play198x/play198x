//! What the window relies on, without a sound server.
#![allow(clippy::unwrap_used)]

use std::rc::Rc;
use std::time::Duration;

use play198x_app::open::{Opened, open};
use play198x_linux::click;
use play198x_linux::player::Player;
use play198x_linux::sound::SAMPLE_RATE;

fn player(bytes: Vec<u8>, name: &str) -> Rc<Player> {
    match open(bytes, name, SAMPLE_RATE) {
        Ok(Opened::Tune(song)) => Player::new(*song),
        Ok(_) => panic!("{name} isn't a tune"),
        Err(message) => panic!("{message}"),
    }
}

/// Two silent songs, the second needing a ROM that Play198x doesn't have.
fn sid() -> Vec<u8> {
    let mut bytes = b"PSID".to_vec();
    for word in [2_u16, 0x7C, 0x1000, 0x1000, 0x1003, 2, 1, 0, 0] {
        bytes.extend(word.to_be_bytes());
    }
    for text in ["Saw", "Nobody", "2026 Nobody"] {
        let mut field = text.as_bytes().to_vec();
        field.resize(32, 0);
        bytes.extend(field);
    }
    bytes.extend([0; 6]);
    bytes.extend([
        0x8D, 0x00, 0x20, 0xAD, 0x00, 0x20, 0xF0, 0x03, 0xAD, 0x00, 0xE0, 0x60,
    ]);
    bytes
}

#[test]
fn seeks_while_paused() {
    let player = player(click::module(), "click.mod");
    assert!(player.can_seek() && !player.is_playing());
    // Rows last 120 ms, so 4 seconds is a little into row 33.
    player.seek(Duration::from_secs(4));
    assert_eq!(player.time(), Duration::from_secs(4));
    assert_eq!(player.moment().row, 33);
}

#[test]
fn mutes_and_solos_channels() {
    let player = player(click::module(), "click.mod");
    player.toggle_solo(1);
    assert_eq!(player.muted(), 0b1101);
    player.toggle_solo(1);
    assert_eq!(player.muted(), 0);
    player.toggle_mute(0);
    assert_eq!(player.muted(), 1);
}

#[test]
fn shows_a_pattern_row() {
    let player = player(click::module(), "click.mod");
    let row = player.row(0, 8);
    assert_eq!(row.len(), 4);
    assert_eq!(row[0], ("C-2 01 ···".to_owned(), false));
    assert_eq!(row[3], ("··· ·· ···".to_owned(), true));
    assert!(player.row(9, 0).is_empty(), "there is only one pattern");
}

#[test]
fn changing_song_keeps_mutes_and_explains_a_refusal() {
    let first = player(sid(), "test.sid");
    assert_eq!((first.about.songs.len(), first.index), (2, 0));
    assert!(!first.can_seek());
    first.toggle_mute(2);
    assert_eq!(first.song(0).unwrap().muted(), 0b100);
    let refused = first.song(1).err().unwrap();
    assert!(refused.contains("ROM"), "{refused}");
}
