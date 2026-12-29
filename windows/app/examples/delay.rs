//! Measures how well the delay Windows reports matches the sound it plays.
//!
//! Plays clicks, records what Windows sends to the speaker, and compares when
//! each one came out with when `Sound` said it would. The recording
//! is taken before the speaker, so this only shows the speaker's share of the
//! delay, and can't check it: running the app with no file is for that.
//!
//! cargo run --release --example delay [-- seconds]
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use play198x_app::click;
use play198x_app::open::{Opened, open};
use play198x_app::tune::Transport;
use play198x_windows::sound::{SAMPLE_RATE, Sound};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};

/// Less than anyone would notice between a flash and a click.
const WORST_MS: f64 = 20.0;
/// Often enough to show whether each pause pushes the clicks further out.
const PAUSE_EVERY: Duration = Duration::from_secs(5);
const FRAME_BYTES: usize = 8;

fn main() {
    let seconds = std::env::args().nth(1).map_or(20, |it| it.parse().unwrap());
    let length = Duration::from_secs(seconds);
    windows_core::init_mta().unwrap();

    let Ok(Opened::Tune(song)) = open(click::module(), "click.mod", SAMPLE_RATE) else {
        panic!("the test tune didn't open");
    };
    let transport = Arc::new(Transport::new(&song, SAMPLE_RATE));
    transport.set_playing(true);
    let sound = Sound::open(song.source, transport);

    let mut client: AudioClient = wasapi::DeviceEnumerator::new()
        .unwrap()
        .get_default_device(Direction::Render)
        .unwrap()
        .get_iaudioclient()
        .unwrap();
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 2, None);
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 2_000_000,
    };
    client
        .initialize_client(&format, Direction::Capture, mode, None)
        .unwrap();
    let recorder = client.get_audiocaptureclient().unwrap();
    client.start_stream().unwrap();
    sound.play();

    println!("waiting_ms device_ms error_ms");
    let start = Instant::now();
    let mut quiet = usize::MAX / 2;
    let mut errors = Vec::new();
    let mut pause_at = PAUSE_EVERY;
    let mut data = vec![0_u8; SAMPLE_RATE as usize * FRAME_BYTES];
    while start.elapsed() < length {
        sleep(Duration::from_millis(3));
        assert_eq!(sound.problem(), None);
        let mut ignore = false;
        if start.elapsed() > pause_at {
            pause_at += PAUSE_EVERY;
            sound.pause();
            sleep(Duration::from_millis(700));
            sound.play();
            sleep(Duration::from_millis(300));
            ignore = true;
            println!("paused and carried on");
        }
        while recorder.get_next_packet_size().unwrap().unwrap_or(0) > 0 {
            let (count, packet) = recorder.read_from_device(&mut data).unwrap();
            let count = count as usize;
            let frames = data[..count * FRAME_BYTES].as_chunks::<FRAME_BYTES>().0;
            for (at, frame) in frames.iter().enumerate() {
                let sample = f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
                if sample.abs() < 0.01 {
                    quiet += 1;
                    continue;
                }
                let is_click = quiet > SAMPLE_RATE as usize / 4;
                quiet = 0;
                let Some(reading) = sound.reading().filter(|_| is_click && !ignore) else {
                    continue;
                };
                // Which frame we'd have said was being heard, against the nearest
                // click.
                let came_out = packet.timestamp as f64 / 1e7 + at as f64 / f64::from(SAMPLE_RATE);
                let since = came_out - reading.stamp as f64 / 1e7;
                let heard = reading.heard as f64 / f64::from(SAMPLE_RATE);
                let frame = (heard + since) * f64::from(SAMPLE_RATE);
                let period = click::FRAMES as f64;
                let error =
                    (frame - (frame / period).round() * period) / f64::from(SAMPLE_RATE) * 1e3;
                println!(
                    "{:.1} {:.1} {error:.1}",
                    reading.waiting.as_secs_f64() * 1e3,
                    reading.device.as_secs_f64() * 1e3,
                );
                errors.push(error);
            }
        }
    }
    errors.sort_by(f64::total_cmp);
    assert!(errors.len() > 2, "no clicks came back");
    println!(
        "{} clicks: from {:.1} to {:.1} ms, middle {:.1} ms",
        errors.len(),
        errors[0],
        errors[errors.len() - 1],
        errors[errors.len() / 2]
    );
    assert!(
        errors.iter().all(|it| it.abs() < WORST_MS),
        "a click was too far out"
    );
}
