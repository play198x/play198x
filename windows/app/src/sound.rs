//! Plays one tune through WASAPI, Windows' own sound interface.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use play198x_app::song::Source;
use play198x_app::tune::Transport;
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

pub const SAMPLE_RATE: u32 = 48_000;
/// Two channels of 32-bit floats.
const FRAME_BYTES: usize = 8;
/// How much sound waits at the speaker: enough to ride out a busy moment. In
/// Windows' units of 100 nanoseconds.
const BUFFER: i64 = 1_000_000;
/// Frames rendered at a time.
const BLOCK: usize = 512;
/// Windows asks for more sound every few milliseconds, unless it has stopped.
const PATIENCE_MS: u32 = 2_000;

/// One tune's connection to the speaker. It starts paused, follows the
/// listener's choice of speaker, and closes when dropped.
pub struct Sound {
    orders: Sender<Order>,
    shared: Arc<Shared>,
}

enum Order {
    Play,
    Pause,
}

#[derive(Default)]
struct Shared {
    /// Frames handed to Windows so far.
    rendered: AtomicU64,
    reading: Mutex<Option<Reading>>,
    problem: Mutex<Option<String>>,
}

/// Where Windows said the speaker was, and when.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    at: Instant,
    playing: bool,
    /// The frame leaving the speaker.
    pub heard: u64,
    /// The same moment as `at` on Windows' own clock, in its units of 100
    /// nanoseconds, to compare with a recording.
    pub stamp: u64,
    /// Sound waiting for Windows to mix it.
    pub waiting: Duration,
    /// How far the speaker is behind the mixer: most of the delay, over
    /// Bluetooth.
    pub device: Duration,
}

impl Sound {
    /// Rendering happens on a thread of its own, never on the interface's.
    #[must_use]
    pub fn open(source: Source, transport: Arc<Transport>) -> Self {
        let (orders, inbox) = channel();
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        thread::spawn(move || {
            if let Err(error) = run(source, &transport, &inbox, &theirs) {
                *lock(&theirs.reading) = None;
                *lock(&theirs.problem) = Some(explain(&error));
            }
        });
        Self { orders, shared }
    }

    pub fn play(&self) {
        self.order(Order::Play);
    }

    pub fn pause(&self) {
        self.order(Order::Pause);
    }

    fn order(&self, order: Order) {
        // The thread only goes away after leaving word in `problem`.
        let _ = self.orders.send(order);
    }

    /// Why the sound stopped, if it wasn't asked to.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        lock(&self.shared.problem).clone()
    }

    /// Nothing until it has first played.
    #[must_use]
    pub fn reading(&self) -> Option<Reading> {
        *lock(&self.shared.reading)
    }

    /// How many frames the speaker is behind the last one rendered.
    #[must_use]
    pub fn delay(&self, now: Instant) -> u64 {
        // Read before `rendered`, which only grows, so the speaker never seems
        // to be ahead.
        let Some(reading) = self.reading() else {
            return 0;
        };
        let rendered = self.shared.rendered.load(Ordering::Acquire);
        rendered.saturating_sub(reading.heard_at(now))
    }
}

impl Reading {
    /// The frame leaving the speaker at `now`, if nothing has changed since.
    #[must_use]
    pub fn heard_at(&self, now: Instant) -> u64 {
        let since = if self.playing {
            now.saturating_duration_since(self.at)
        } else {
            Duration::ZERO
        };
        self.heard + frames(since)
    }
}

fn run(
    mut source: Source,
    transport: &Transport,
    inbox: &Receiver<Order>,
    shared: &Shared,
) -> Result<(), WasapiError> {
    windows_core::init_mta()?;
    let mut client = AudioClient::new_default_device_client(Direction::Render).join()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 2, None);
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: BUFFER,
    };
    client.initialize_client(&format, Direction::Render, mode, None)?;
    let wanted = client.set_get_eventhandle()?;
    let speaker = client.get_audiorenderclient()?;
    let clock = client.get_audioclock()?;
    let clock_rate = clock.get_frequency()?.max(1);

    let mut samples = [0.0_f32; BLOCK * 2];
    let mut bytes = [0_u8; BLOCK * FRAME_BYTES];
    let mut fill = || -> Result<(), WasapiError> {
        let mut room = client.get_available_space_in_frames()? as usize;
        while room > 0 {
            let count = room.min(BLOCK);
            let samples = &mut samples[..count * 2];
            let bytes = &mut bytes[..count * FRAME_BYTES];
            transport.render(&mut source, samples);
            for (out, sample) in bytes.as_chunks_mut().0.iter_mut().zip(samples) {
                *out = sample.to_le_bytes();
            }
            speaker.write_to_device(bytes, None)?;
            shared.rendered.fetch_add(count as u64, Ordering::Release);
            room -= count;
        }
        Ok(())
    };
    let look = |playing: bool| -> Result<(), WasapiError> {
        let waiting = u64::from(client.get_current_padding()?);
        let (position, stamp) = clock.get_position()?;
        let at = Instant::now();
        let heard =
            (u128::from(position) * u128::from(SAMPLE_RATE) / u128::from(clock_rate)) as u64;
        let rendered = shared.rendered.load(Ordering::Acquire);
        *lock(&shared.reading) = Some(Reading {
            at,
            playing,
            heard,
            stamp,
            waiting: time(waiting),
            device: time(rendered.saturating_sub(waiting + heard)),
        });
        Ok(())
    };

    let mut playing = false;
    loop {
        // Paused, there is nothing to do but wait to be told otherwise.
        let order = if playing {
            inbox.try_recv()
        } else {
            inbox.recv().map_err(|_| TryRecvError::Disconnected)
        };
        match order {
            Ok(Order::Play) if !playing => {
                fill()?;
                client.start_stream()?;
                playing = true;
            }
            Ok(Order::Pause) if playing => {
                client.stop_stream()?;
                playing = false;
                look(playing)?;
            }
            Ok(_) | Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return client.stop_stream(),
        }
        if playing {
            wanted.wait_for_event(PATIENCE_MS)?;
            fill()?;
            look(playing)?;
        }
    }
}

/// Nothing to play through: Windows' `ERROR_NOT_FOUND`.
const NO_SPEAKER: i32 = 0x8007_0490_u32.cast_signed();
/// The speaker went away while playing: `AUDCLNT_E_DEVICE_INVALIDATED`.
const SPEAKER_LEFT: i32 = 0x8889_0004_u32.cast_signed();

fn explain(error: &WasapiError) -> String {
    match error {
        WasapiError::Windows(error) if error.code().0 == NO_SPEAKER => {
            "Windows can’t find a speaker or headphones.".to_owned()
        }
        WasapiError::Windows(error) if error.code().0 == SPEAKER_LEFT => {
            "The speaker or headphones went away. Press Play to try again.".to_owned()
        }
        WasapiError::EventTimeout => {
            "Windows stopped asking for sound. Press Play to try again.".to_owned()
        }
        error => format!("The sound couldn’t play. {error}"),
    }
}

/// A thread that panicked can't leave these half-written.
fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

fn frames(time: Duration) -> u64 {
    (time.as_micros() * u128::from(SAMPLE_RATE) / 1_000_000) as u64
}

/// How long some frames last.
#[must_use]
pub fn time(frames: u64) -> Duration {
    Duration::from_micros(frames.saturating_mul(1_000_000) / u64::from(SAMPLE_RATE))
}
