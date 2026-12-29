//! Handing files from one copy of the app to another.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use play198x_windows::win32::{hand_over, listen};

#[test]
fn the_first_copy_hears_of_every_file() {
    let name = format!("play198x-test-{}", std::process::id());
    assert!(hand_over(&name, &[]).is_err(), "nothing is listening yet");

    let (sender, heard) = mpsc::channel();
    assert!(listen(&name, move |paths| {
        let _ = sender.send(paths);
    }));
    assert!(!listen(&name, |_| ()), "there can only be one");

    let two = vec![
        PathBuf::from(r"C:\Tunes\Ünïcode – 音.mod"),
        r"D:\b.scr".into(),
    ];
    assert!(hand_over(&name, &two).is_ok());
    assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(two));

    // A copy started without a file still wants a window.
    assert!(hand_over(&name, &[]).is_ok());
    assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(vec![]));

    // Explorer starts one copy for each file.
    let all: Vec<_> = (0..12)
        .map(|it| PathBuf::from(format!(r"C:\{it}.mod")))
        .collect();
    std::thread::scope(|scope| {
        for path in &all {
            scope.spawn(|| assert!(hand_over(&name, std::slice::from_ref(path)).is_ok()));
        }
    });
    let mut got = Vec::new();
    while got.len() < all.len() {
        let Ok(paths) = heard.recv_timeout(Duration::from_secs(5)) else {
            break;
        };
        got.extend(paths);
    }
    got.sort();
    let mut all = all;
    all.sort();
    assert_eq!(got, all);
}
