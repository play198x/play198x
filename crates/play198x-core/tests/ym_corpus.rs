#![cfg(feature = "ym")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A sweep over a folder of real YM tunes, which stays outside the
//! repository:
//! `PLAY198X_YM=/path/to/ym cargo test --release -p play198x-core --features ym --test ym_corpus -- --ignored --nocapture`

use play198x_core::container::Container;
use play198x_core::player::Player;
use play198x_core::player::pump::FramePump;
use play198x_core::player::ym::YmPlayer;
use play198x_core::probe::{Confidence, Format, identify};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const RATE: u32 = 48_000;

#[test]
#[ignore = "needs a local folder of YM files"]
fn real_tunes_open_and_make_a_sound() {
    let root = std::env::var_os("PLAY198X_YM").expect("PLAY198X_YM names the folder");
    let mut paths = Vec::new();
    collect(Path::new(&root), &mut paths);
    paths.sort();

    let workers = std::thread::available_parallelism().map_or(4, |n| n.get() / 2 + 1);
    let share = paths.len().div_ceil(workers);
    let outcomes: Vec<(String, Outcome)> = std::thread::scope(|scope| {
        let threads: Vec<_> = paths
            .chunks(share)
            .map(|paths| {
                scope.spawn(|| {
                    let name =
                        |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
                    let each = paths.iter().map(|path| (name(path), listen(path)));
                    each.collect::<Vec<_>>()
                })
            })
            .collect();
        let done = threads.into_iter().flat_map(|it| it.join().unwrap());
        done.collect()
    });

    let (mut played, mut silent) = (0, Vec::new());
    let mut refused = BTreeMap::<String, Vec<String>>::new();
    for (name, outcome) in outcomes {
        match outcome {
            Outcome::Played => played += 1,
            Outcome::Silent => silent.push(name),
            Outcome::Refused(why) => refused.entry(why).or_default().push(name),
        }
    }
    println!(
        "{} files: {played} played, {} silent",
        paths.len(),
        silent.len()
    );
    println!("  silent: {silent:?}");
    for (why, names) in &refused {
        println!(
            "  {} {why}: {:?}",
            names.len(),
            &names[..names.len().min(12)]
        );
    }
    assert!(played * 100 >= paths.len() * 95, "{played} played");
}

enum Outcome {
    Played,
    Silent,
    Refused(String),
}

/// Play a tune until it is heard, for up to ten seconds, and for a second
/// after that.
fn listen(path: &Path) -> Outcome {
    // Most are the only file in an LHA archive.
    let container = Container::open(path).unwrap();
    let entry = &container.entries().unwrap()[0].path;
    let bytes = container.read(entry).unwrap();
    assert_eq!(identify(&bytes), Some((Format::Ym, Confidence::Certain)));
    let mut pump = match YmPlayer::new(&bytes, RATE) {
        Ok(player) => FramePump::new(player),
        Err(error) => return Outcome::Refused(error.to_string()),
    };
    let mut out = vec![0.0; RATE as usize * 2];
    let mut heard = false;
    for _ in 0..10 {
        pump.render(&mut out);
        assert!(out.iter().all(|sample| sample.is_finite()));
        if heard {
            return Outcome::Played;
        }
        heard = out.iter().any(|sample| sample.abs() > 0.01);
    }
    if heard {
        Outcome::Played
    } else {
        Outcome::Silent
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ym"))
        {
            out.push(path);
        }
    }
}
