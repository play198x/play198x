//! A tune shared between the interface and the audio thread.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use play198x_core::engine::{Channel, Checkpoint, Engine, ModulePosition, Seeker, Timing};
use play198x_core::player::Player;
use play198x_core::player::pump::{FramePump, FrameSource};

use crate::song::{Song, Source};

pub const CHANNELS: usize = 4;
/// Frames of history, over a second at 48 kHz. Bluetooth speakers can be a
/// good part of that behind.
const HISTORY: usize = 65_536;
/// Frames that share one recorded position: 1.3 ms at 48 kHz.
const BLOCK: usize = 64;

/// What a tune was doing at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    pub order: u8,
    pub pattern: u8,
    pub row: u8,
    /// Frames since the start of the song.
    pub elapsed: u64,
    /// Each channel's sample and note, both counted from 1, or zeroes when it
    /// is quiet. Chip tunes have no samples, and their notes are MIDI's.
    pub channels: [(u8, u8); CHANNELS],
}

impl Moment {
    fn new(position: ModulePosition, elapsed: u64, channels: [Option<Channel>; CHANNELS]) -> Self {
        let byte = |value: usize| u8::try_from(value).unwrap_or(u8::MAX);
        Self {
            order: byte(position.order),
            pattern: byte(position.pattern),
            row: byte(position.row),
            elapsed,
            channels: channels.map(|channel| {
                channel.map_or((0, 0), |it| (byte(it.sample + 1), byte(it.note + 1)))
            }),
        }
    }

    /// Two words: 40 bits of time last 264 days, and eight bytes of channels.
    fn pack(self) -> (u64, u64) {
        let place = u64::from_be_bytes([0, 0, 0, 0, 0, self.order, self.pattern, self.row]);
        let [a, b, c, d] = self.channels;
        let channels = u64::from_be_bytes([a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1]);
        (self.elapsed << 24 | place, channels)
    }

    fn unpack(place: u64, channels: u64) -> Self {
        let [.., order, pattern, row] = place.to_be_bytes();
        let c = channels.to_be_bytes();
        Self {
            order,
            pattern,
            row,
            elapsed: place >> 24,
            channels: [(c[0], c[1]), (c[2], c[3]), (c[4], c[5]), (c[6], c[7])],
        }
    }
}

/// A seek the interface asked for.
#[derive(Default)]
struct Seek {
    waiting: Option<Checkpoint>,
    /// Where the latest seek went, shown until its sound is heard.
    target: Option<Moment>,
    /// The frame it was taken up at.
    from: u64,
}

/// The nearest MIDI note, which counts semitones with A-4 at 69.
fn midi_note(hertz: f32) -> u8 {
    // A float cast saturates, so pitches outside the range stay at its ends.
    (69.0 + 12.0 * (hertz / 440.0).log2()).round() as u8
}

/// What `Transport` asks of a player, whatever the format.
trait Voices {
    fn play(&mut self, playing: bool);
    fn mute(&mut self, channel: usize, muted: bool);
    /// Render, handing over each channel's own sample for each frame played.
    fn voices(&mut self, out: &mut [f32], each: impl FnMut([f32; CHANNELS]));
    fn now(&self) -> Moment;
}

impl Voices for Engine {
    fn play(&mut self, playing: bool) {
        self.set_playing(playing);
    }

    fn mute(&mut self, channel: usize, muted: bool) {
        self.set_muted(channel, muted);
    }

    fn voices(&mut self, out: &mut [f32], each: impl FnMut([f32; CHANNELS])) {
        self.render_with(out, each);
    }

    fn now(&self) -> Moment {
        Moment::new(self.position(), self.elapsed_frames(), self.channels())
    }
}

impl<S: FrameSource> Voices for FramePump<S> {
    fn play(&mut self, playing: bool) {
        self.set_playing(playing);
    }

    fn mute(&mut self, channel: usize, muted: bool) {
        self.set_voice_muted(channel, muted);
    }

    fn voices(&mut self, out: &mut [f32], each: impl FnMut([f32; CHANNELS])) {
        self.render_with(out, each);
    }

    fn now(&self) -> Moment {
        Moment {
            elapsed: self.elapsed_frames(),
            channels: std::array::from_fn(|voice| {
                (0, self.source().voice_pitch(voice).map_or(0, midi_note))
            }),
            ..Moment::default()
        }
    }
}

/// Whether there is more to hear.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Going = 0,
    Finished = 1,
    /// The tune's own program went wrong.
    Failed = 2,
}

/// Everything that crosses between the two threads. The audio thread never
/// waits: it records what it played, and picks up a seek only if nobody else
/// is touching it.
pub struct Transport {
    playing: AtomicBool,
    muted: AtomicU32,
    status: AtomicU8,
    seek: Mutex<Seek>,
    /// Only modules can seek: a chip tune is a program, and would have to run
    /// from the start to get anywhere.
    seeker: Option<Seeker>,
    timing: Option<Timing>,
    sample_rate: u32,
    /// Frames rendered since the tune opened.
    written: AtomicU64,
    /// Each frame's four channels, a signed byte each.
    waves: Box<[AtomicU32]>,
    /// Each block's packed `Moment`.
    moments: Box<[(AtomicU64, AtomicU64)]>,
}

impl Transport {
    pub fn new(song: &Song, sample_rate: u32) -> Self {
        Self {
            playing: AtomicBool::new(false),
            muted: AtomicU32::new(0),
            status: AtomicU8::new(Status::Going as u8),
            seek: Mutex::default(),
            seeker: match &song.source {
                Source::Module(engine) => Some(engine.seeker()),
                _ => None,
            },
            timing: song.timing,
            sample_rate: sample_rate.max(1),
            written: AtomicU64::new(0),
            waves: (0..HISTORY).map(|_| AtomicU32::new(0)).collect(),
            moments: (0..HISTORY / BLOCK).map(|_| Default::default()).collect(),
        }
    }

    pub fn seeker(&self) -> Option<&Seeker> {
        self.seeker.as_ref()
    }

    /// One of [`Status`]'s numbers.
    pub fn status(&self) -> u8 {
        self.status.load(Ordering::Relaxed)
    }

    pub fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::Relaxed);
    }

    /// One bit a channel, from the lowest.
    pub fn set_muted(&self, channels: u32) {
        self.muted.store(channels, Ordering::Relaxed);
    }

    /// Go to a time in a module. Walks there on this thread.
    pub fn seek(&self, time: Duration) {
        let (Some(seeker), Some(timing)) = (&self.seeker, self.timing) else {
            return;
        };
        let frames =
            time.min(timing.duration).as_nanos() * u128::from(self.sample_rate) / 1_000_000_000;
        let checkpoint = seeker.at(u64::try_from(frames).unwrap_or(0));
        let target = Moment::new(
            checkpoint.position(),
            checkpoint.elapsed_frames(),
            checkpoint.channels(),
        );
        *self.seek.lock().unwrap_or_else(PoisonError::into_inner) = Seek {
            waiting: Some(checkpoint),
            target: Some(target),
            from: u64::MAX,
        };
    }

    /// The frame being heard, `delay` frames behind the one last rendered, or
    /// where a seek has gone if its sound has not come out yet.
    fn heard(&self, delay: u64) -> Result<u64, Moment> {
        let frame = self.written.load(Ordering::Acquire).saturating_sub(delay);
        let mut seek = self.seek.lock().unwrap_or_else(PoisonError::into_inner);
        match seek.target {
            Some(target) if seek.waiting.is_some() || frame <= seek.from => Err(target),
            _ => {
                seek.target = None;
                Ok(frame)
            }
        }
    }

    pub fn moment(&self, delay: u64) -> Moment {
        match self.heard(delay) {
            Err(target) => target,
            Ok(0) => Moment::default(),
            Ok(frame) => {
                let block = (frame - 1) as usize / BLOCK % self.moments.len();
                let (place, channels) = &self.moments[block];
                Moment::unpack(
                    place.load(Ordering::Relaxed),
                    channels.load(Ordering::Relaxed),
                )
            }
        }
    }

    /// How far into the song a moment is.
    pub fn time(&self, moment: Moment) -> Duration {
        let nanos = u128::from(moment.elapsed) * 1_000_000_000 / u128::from(self.sample_rate);
        let time = Duration::from_nanos(u64::try_from(nanos).unwrap_or(0));
        self.timing.map_or(time, |timing| timing.within(time))
    }

    /// The last of a channel's wave that has been heard, oldest first.
    pub fn wave(&self, delay: u64, channel: usize, out: &mut [i8]) {
        out.fill(0);
        let Ok(frame) = self.heard(delay) else {
            return;
        };
        for (value, back) in out.iter_mut().rev().zip(1..) {
            let Some(at) = frame.checked_sub(back) else {
                return;
            };
            let packed = self.waves[at as usize % HISTORY].load(Ordering::Relaxed);
            *value = packed
                .to_le_bytes()
                .get(channel)
                .map_or(0, |byte| *byte as i8);
        }
    }

    pub fn render(&self, source: &mut Source, out: &mut [f32]) {
        let status = match source {
            Source::Module(engine) => {
                if let Ok(mut seek) = self.seek.try_lock()
                    && let Some(checkpoint) = seek.waiting.take()
                {
                    engine.jump(&checkpoint);
                    seek.from = self.written.load(Ordering::Relaxed);
                }
                self.record(engine.as_mut(), out);
                Status::Going
            }
            Source::Ay(pump) => {
                self.record(pump.as_mut(), out);
                if pump.is_finished() {
                    Status::Finished
                } else {
                    Status::Going
                }
            }
            Source::Sid(pump) => {
                self.record(pump.as_mut(), out);
                if pump.source().last_error().is_some() {
                    Status::Failed
                } else {
                    Status::Going
                }
            }
        };
        self.status.store(status as u8, Ordering::Relaxed);
    }

    /// Render, keeping what each channel did for the interface to look up.
    fn record(&self, player: &mut impl Voices, out: &mut [f32]) {
        let mut written = self.written.load(Ordering::Relaxed);
        player.play(self.playing.load(Ordering::Relaxed));
        let muted = self.muted.load(Ordering::Relaxed);
        for channel in 0..CHANNELS {
            player.mute(channel, muted >> channel & 1 != 0);
        }
        let mut rest = out;
        while !rest.is_empty() {
            // Stop at each block's end, so its position is the one it holds.
            let room = (BLOCK - written as usize % BLOCK) * 2;
            let (block, next) = rest.split_at_mut(room.min(rest.len()));
            let start = written;
            player.voices(block, |voices| {
                let bytes = voices.map(|voice| (voice * 127.0) as i8 as u8);
                self.waves[written as usize % HISTORY]
                    .store(u32::from_le_bytes(bytes), Ordering::Relaxed);
                written += 1;
            });
            let (place, channels) = player.now().pack();
            let slot = &self.moments[start as usize / BLOCK % self.moments.len()];
            slot.0.store(place, Ordering::Relaxed);
            slot.1.store(channels, Ordering::Relaxed);
            rest = next;
            if written == start {
                rest.fill(0.0);
                break;
            }
        }
        self.written.store(written, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::{Moment, Transport};
    use crate::song::{self, Source};
    use play198x_core::probe::Format;
    use std::time::Duration;

    /// Two empty patterns with a looped square wave on channel 2, row 1.
    fn tune() -> (Transport, Source) {
        let mut bytes = vec![0; 20];
        for slot in 0..31 {
            bytes.extend([0; 22]);
            let sample: [u8; 8] = [0, if slot == 2 { 16 } else { 0 }, 0, 64, 0, 0, 0, 16];
            bytes.extend(sample);
        }
        bytes.extend([2, 127, 0, 1]);
        bytes.extend([0; 126]);
        bytes.extend(b"M.K.");
        let patterns = bytes.len();
        bytes.extend([0; 2_048]);
        bytes[patterns + 20..patterns + 24].copy_from_slice(&[0x01, 0xAC, 0x30, 0]);
        bytes.extend([127; 16]);
        bytes.extend([128; 16]);
        play(bytes, Format::ProTracker, None)
    }

    fn play(bytes: Vec<u8>, format: Format, index: Option<usize>) -> (Transport, Source) {
        let song = song::open(bytes.into(), format, index, 48_000)
            .unwrap_or_else(|error| panic!("{error}"));
        let transport = Transport::new(&song, 48_000);
        transport.set_playing(true);
        (transport, song.source)
    }

    #[test]
    fn reports_what_was_heard_not_what_was_rendered() {
        let (transport, mut engine) = tune();
        // Rows last 5,760 frames. Odd sizes, as a device may ask for.
        for _ in 0..20 {
            transport.render(&mut engine, &mut [0.0; 577 * 2]);
        }
        let now = transport.moment(0);
        assert_eq!((now.row, now.elapsed), (2, 11_540));
        let then = transport.moment(5_000);
        assert_eq!((then.row, then.channels[1]), (1, (3, 13)));
        assert!(then.elapsed.abs_diff(6_540) < 64);
        assert_eq!(transport.moment(6_000).channels[1], (0, 0));
        assert_eq!(transport.moment(1_000_000), Moment::default());

        let mut wave = [0; 256];
        transport.wave(5_000, 1, &mut wave);
        assert!(wave.contains(&126) && wave.contains(&-127), "{wave:?}");
        transport.wave(5_000, 0, &mut wave);
        assert_eq!(wave, [0; 256]);
    }

    #[test]
    fn a_seek_shows_at_once_and_until_it_is_heard() {
        let (transport, mut engine) = tune();
        transport.render(&mut engine, &mut [0.0; 2_000]);
        transport.seek(Duration::from_secs(8));
        // 7.68 s a pattern, so two rows and a bit into the second.
        let expected = (1, 1, 2);
        let place = |delay| {
            let moment = transport.moment(delay);
            (moment.order, moment.pattern, moment.row)
        };
        assert_eq!(place(500), expected, "before the audio thread sees it");
        transport.render(&mut engine, &mut [0.0; 800]);
        assert_eq!(
            place(500),
            expected,
            "while the old sound is still coming out"
        );
        assert_eq!(
            transport.time(transport.moment(500)),
            Duration::from_secs(8)
        );
        transport.render(&mut engine, &mut [0.0; 800]);
        assert_eq!(place(500), expected);
        assert!(transport.moment(500).elapsed > 8 * 48_000);
    }

    /// Voice 1 holds a sawtooth at 440 Hz. Its second song fails when played.
    fn sid() -> Vec<u8> {
        let mut bytes = vec![0; 0x7c];
        bytes[..4].copy_from_slice(b"PSID");
        let header = [2, 0x7c, 0x1000, 0x1000, 0x101d, 2, 1_u16];
        for (slot, value) in bytes[4..18].chunks_mut(2).zip(header) {
            slot.copy_from_slice(&value.to_be_bytes());
        }
        bytes[0x16..0x1a].copy_from_slice(b"Test");
        bytes.extend([0x8d, 0x00, 0x20]); // STA $2000: which song
        for (register, value) in [(0, 0x45), (1, 0x1d), (6, 0xf0), (4, 0x21), (0x18, 15)] {
            bytes.extend([0xa9, value, 0x8d, register, 0xd4]);
        }
        bytes.push(0x60); // RTS
        // $101D: LDA $2000; BEQ to the RTS; LDA $E000, in ROM; RTS
        bytes.extend([0xad, 0x00, 0x20, 0xf0, 0x03, 0xad, 0x00, 0xe0, 0x60]);
        bytes
    }

    #[test]
    fn a_chip_tune_reports_its_voices_and_when_it_fails() {
        let (transport, mut source) = play(sid(), Format::Sid, None);
        for _ in 0..20 {
            transport.render(&mut source, &mut [0.0; 1_024]);
        }
        assert_eq!(transport.moment(0).channels[..3], [(0, 69), (0, 0), (0, 0)]);
        assert_eq!(transport.moment(0).elapsed, 20 * 512);
        assert_eq!(transport.status(), 0);
        let mut wave = [0; 256];
        transport.wave(0, 0, &mut wave);
        assert!(wave.iter().any(|&it| it > 30) && wave.iter().any(|&it| it < -30));
        transport.seek(Duration::from_secs(5));
        assert_eq!(transport.moment(0).elapsed, 20 * 512, "nowhere to seek to");

        let (transport, mut source) = play(sid(), Format::Sid, Some(1));
        let mut out = [1.0; 1_024];
        transport.render(&mut source, &mut out);
        assert_eq!((transport.status(), out), (2, [0.0; 1_024]));
    }
}
