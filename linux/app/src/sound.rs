//! Plays one tune through PulseAudio, or PipeWire standing in for it.

use std::cell::Cell;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use play198x_app::song::Source;
use play198x_app::tune::Transport;
use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
use pulseaudio::protocol::{
    ChannelMap, ChannelVolume, DEFAULT_SINK, PlaybackStreamParams, SampleFormat, SampleSpec,
};
use pulseaudio::{AsPlaybackSource, Client, ClientError, PlaybackStream};

pub const SAMPLE_RATE: u32 = 48_000;
/// What the server expects a cookie to be.
const COOKIE_BYTES: usize = 256;
/// Two channels of 32-bit floats.
const FRAME_BYTES: usize = 8;
/// How much sound waits at the server: enough to ride out a busy moment.
const BUFFER: Duration = Duration::from_millis(100);
/// Frames rendered at a time.
const BLOCK: usize = 512;

/// One tune's connection to the speaker. It starts paused.
pub struct Sound {
    stream: PlaybackStream,
    /// Frames handed to the server so far.
    rendered: Arc<AtomicU64>,
    is_paused: Cell<bool>,
}

/// Where the server said the speaker was, and when.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    at: Instant,
    playing: bool,
    /// The frame leaving the speaker.
    heard: i64,
    /// Sound waiting at the server.
    pub waiting: Duration,
    /// How far the device is behind the server: most of the delay, over
    /// Bluetooth.
    pub device: Duration,
}

impl Sound {
    /// Rendering happens on the thread that talks to the server, never on the
    /// interface's.
    pub async fn open(mut source: Source, transport: Arc<Transport>) -> Result<Self, ClientError> {
        let client = connect()?;
        let rendered = Arc::new(AtomicU64::new(0));
        let count = rendered.clone();
        let mut block = [0.0_f32; BLOCK * 2];
        let render = move |out: &mut [u8]| {
            let whole = out.len() / FRAME_BYTES * FRAME_BYTES;
            for out in out[..whole].chunks_mut(BLOCK * FRAME_BYTES) {
                let samples = &mut block[..out.len() / size_of::<f32>()];
                transport.render(&mut source, samples);
                for (out, sample) in out.as_chunks_mut().0.iter_mut().zip(samples) {
                    *out = sample.to_le_bytes();
                }
            }
            count.fetch_add((whole / FRAME_BYTES) as u64, Ordering::Release);
            whole
        };
        let buffer = frames(BUFFER) as u32 * FRAME_BYTES as u32;
        let params = PlaybackStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::Float32Le,
                channels: 2,
                sample_rate: SAMPLE_RATE,
            },
            channel_map: ChannelMap::stereo(),
            cvolume: Some(ChannelVolume::norm(2)),
            sink_name: Some(DEFAULT_SINK.to_owned()),
            buffer_attr: BufferAttr {
                max_length: u32::MAX,
                target_length: buffer,
                pre_buffering: u32::MAX,
                minimum_request_length: u32::MAX,
                ..BufferAttr::default()
            },
            flags: StreamFlags {
                start_corked: true,
                adjust_latency: true,
                ..StreamFlags::default()
            },
            ..PlaybackStreamParams::default()
        };
        let stream = client
            .create_playback_stream(params, render.as_playback_source())
            .await?;
        Ok(Self {
            stream,
            rendered,
            is_paused: Cell::new(true),
        })
    }

    pub async fn play(&self) -> Result<(), ClientError> {
        self.stream.uncork().await?;
        self.is_paused.set(false);
        Ok(())
    }

    pub async fn pause(&self) -> Result<(), ClientError> {
        self.stream.cork().await?;
        self.is_paused.set(true);
        Ok(())
    }

    /// Ask the server where the speaker has got to.
    pub async fn read(&self) -> Result<Reading, ClientError> {
        let asked = Instant::now();
        let reply = self.stream.timing_info().await?;
        let at = asked + asked.elapsed() / 2;
        let device = Duration::from_micros(reply.sink_usec);
        let frame_bytes = FRAME_BYTES as i64;
        Ok(Reading {
            at,
            playing: reply.playing && !self.is_paused.get(),
            heard: reply.read_offset / frame_bytes - frames(device) as i64,
            waiting: time(
                (reply.write_offset - reply.read_offset).max(0) as u64 / FRAME_BYTES as u64,
            ),
            device,
        })
    }

    /// How many frames the speaker is behind the last one rendered.
    #[must_use]
    pub fn delay(&self, reading: &Reading, now: Instant) -> u64 {
        let rendered = i64::try_from(self.rendered.load(Ordering::Acquire)).unwrap_or(i64::MAX);
        u64::try_from(rendered - reading.heard_at(now)).unwrap_or(0)
    }
}

impl Reading {
    /// The frame leaving the speaker at `now`, if nothing has changed since.
    #[must_use]
    pub fn heard_at(&self, now: Instant) -> i64 {
        let since = if self.playing {
            now.saturating_duration_since(self.at)
        } else {
            Duration::ZERO
        };
        self.heard + frames(since) as i64
    }
}

/// Like [`Client::from_env`], but it works where there is no cookie file, such
/// as in a Flatpak. A server there lets us in without one, but still insists on
/// being sent something of the right length, as PulseAudio's own library does.
fn connect() -> Result<Client, ClientError> {
    let socket = pulseaudio::socket_path_from_env().ok_or(ClientError::ServerUnavailable)?;
    let socket = UnixStream::connect(socket).map_err(|_| ClientError::ServerUnavailable)?;
    let cookie = pulseaudio::cookie_path_from_env().and_then(|it| std::fs::read(it).ok());
    let cookie = cookie.unwrap_or_else(|| vec![0; COOKIE_BYTES]);
    Client::new_unix(c"Play198x", socket, Some(cookie))
}

fn frames(time: Duration) -> u64 {
    (time.as_micros() * u128::from(SAMPLE_RATE) / 1_000_000) as u64
}

/// How long some frames last.
#[must_use]
pub fn time(frames: u64) -> Duration {
    Duration::from_micros(frames.saturating_mul(1_000_000) / u64::from(SAMPLE_RATE))
}
