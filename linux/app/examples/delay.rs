//! Measures how well the delay the server reports matches the sound it plays.
//!
//! Plays clicks, records them back from the output's monitor, and compares when
//! each one came out with when `Sound` said it would. A monitor sits before the
//! hardware, so this can't check a real speaker's share of the delay: the app's
//! sync check is for that.
//!
//! cargo run --release --example delay -- <monitor source> [seconds]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gtk::glib;
use play198x_app::open::{Opened, open};
use play198x_app::tune::Transport;
use play198x_linux::click;
use play198x_linux::sound::{SAMPLE_RATE, Sound, time};
use pulseaudio::Client;
use pulseaudio::protocol::stream::BufferAttr;
use pulseaudio::protocol::{ChannelMap, RecordStreamParams, SampleFormat, SampleSpec};

/// Less than anyone would notice between a flash and a click.
const WORST_MS: f64 = 20.0;

fn main() {
    let mut args = std::env::args().skip(1);
    let source = args
        .next()
        .expect("name a monitor source: see `pactl list short sources`");
    let seconds: u64 = args.next().map_or(20, |it| it.parse().unwrap());
    glib::MainContext::default().block_on(run(source, seconds));
}

async fn run(source: String, seconds: u64) {
    let clicks = Arc::new(Mutex::new(Vec::new()));
    let client = Client::from_env(c"Play198x delay check").unwrap();
    let heard = clicks.clone();
    let mut quiet = usize::MAX / 2;
    let params = RecordStreamParams {
        sample_spec: SampleSpec {
            format: SampleFormat::Float32Le,
            channels: 1,
            sample_rate: SAMPLE_RATE,
        },
        channel_map: ChannelMap::mono(),
        source_name: Some(CString::new(source).unwrap()),
        buffer_attr: BufferAttr {
            fragment_size: 480 * 4,
            ..BufferAttr::default()
        },
        ..RecordStreamParams::default()
    };
    let recording = client
        .create_record_stream(params, move |data: &[u8]| {
            let now = Instant::now();
            let samples = data.len() / 4;
            for (at, sample) in data.as_chunks().0.iter().enumerate() {
                let sample = f32::from_le_bytes(*sample);
                if sample.abs() < 0.01 {
                    quiet += 1;
                    continue;
                }
                if quiet > SAMPLE_RATE as usize / 4 {
                    heard
                        .lock()
                        .unwrap()
                        .push(now - time((samples - at) as u64));
                }
                quiet = 0;
            }
        })
        .await
        .unwrap();

    let Ok(Opened::Tune(song)) = open(click::module(), "click.mod", SAMPLE_RATE) else {
        panic!("the test tune didn't open");
    };
    let transport = Arc::new(Transport::new(&song, SAMPLE_RATE));
    transport.set_playing(true);
    let sound = Sound::open(song.source, transport).await.unwrap();
    sound.play().await.unwrap();

    println!("waiting_ms device_ms error_ms");
    let start = Instant::now();
    let mut errors = Vec::new();
    let mut paused = false;
    while start.elapsed() < Duration::from_secs(seconds) {
        glib::timeout_future(Duration::from_millis(100)).await;
        if !paused && start.elapsed() > Duration::from_secs(seconds) / 2 {
            paused = true;
            sound.pause().await.unwrap();
            glib::timeout_future(Duration::from_millis(1_500)).await;
            sound.play().await.unwrap();
            glib::timeout_future(Duration::from_millis(300)).await;
            clicks.lock().unwrap().clear();
            println!("paused and carried on");
        }
        let reading = sound.read().await.unwrap();
        for came_out in clicks.lock().unwrap().drain(..) {
            // Which frame we'd have said was being heard, against the nearest click.
            let frame = reading.heard_at(Instant::now()) as f64
                - came_out.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE);
            let period = click::FRAMES as f64;
            let error = (frame - (frame / period).round() * period) / f64::from(SAMPLE_RATE) * 1e3;
            println!(
                "{:.1} {:.1} {error:.1}",
                reading.waiting.as_secs_f64() * 1e3,
                reading.device.as_secs_f64() * 1e3,
            );
            errors.push(error);
        }
    }
    drop(recording);
    errors.sort_by(f64::total_cmp);
    match errors.as_slice() {
        [] => panic!("no clicks came back"),
        [least, .., most] => println!(
            "{} clicks: from {least:.1} to {most:.1} ms, middle {:.1} ms",
            errors.len(),
            errors[errors.len() / 2]
        ),
        [only] => println!("1 click: {only:.1} ms"),
    }
    assert!(
        errors.iter().all(|it| it.abs() < WORST_MS),
        "a click was too far out"
    );
}
