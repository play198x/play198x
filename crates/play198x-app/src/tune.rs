//! A tune shared between the interface and the audio thread.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use play198x_core::engine::{Channel, Checkpoint, Engine, ModulePosition, Seeker, Timing};
use play198x_core::player::Player;
use play198x_core::player::pump::{FramePump, FrameSource};

use crate::song::{Song, Source};

pub const CHANNELS: usize = 8;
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
    fn new(position: ModulePosition, elapsed: u64, channels: [Option<Channel>; 4]) -> Self {
        let byte = |value: usize| u8::try_from(value).unwrap_or(u8::MAX);
        Self {
            order: byte(position.order),
            pattern: byte(position.pattern),
            row: byte(position.row),
            elapsed,
            channels: std::array::from_fn(|channel| {
                let channel = channels.get(channel).copied().flatten();
                channel.map_or((0, 0), |it| (byte(it.sample + 1), byte(it.note + 1)))
            }),
        }
    }

    /// Three words: 40 bits of time, which last 264 days, with the place, then
    /// two of channels.
    fn pack(self) -> [u64; 3] {
        let place = u64::from_be_bytes([0, 0, 0, 0, 0, self.order, self.pattern, self.row]);
        let [samples, notes] = [self.channels.map(|it| it.0), self.channels.map(|it| it.1)];
        [
            self.elapsed << 24 | place,
            u64::from_be_bytes(samples),
            u64::from_be_bytes(notes),
        ]
    }

    fn unpack([place, samples, notes]: [u64; 3]) -> Self {
        let [.., order, pattern, row] = place.to_be_bytes();
        let (samples, notes) = (samples.to_be_bytes(), notes.to_be_bytes());
        Self {
            order,
            pattern,
            row,
            elapsed: place >> 24,
            channels: std::array::from_fn(|channel| (samples[channel], notes[channel])),
        }
    }
}

/// Where a seek is to start playing from.
#[expect(
    clippy::large_enum_variant,
    reason = "a box would be freed on the audio thread"
)]
enum Start {
    Module(Checkpoint),
    /// Frames from the start of a YM tune.
    Ym(u64),
}

/// A seek the interface asked for.
#[derive(Default)]
struct Seek {
    waiting: Option<Start>,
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

    fn voices(&mut self, out: &mut [f32], mut each: impl FnMut([f32; CHANNELS])) {
        self.render_with(out, |[a, b, c, d]| each([a, b, c, d, 0.0, 0.0, 0.0, 0.0]));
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
    /// Modules can seek, and YM tunes, which are recordings. Any other chip
    /// tune is a program, and would have to run from the start to get anywhere.
    seeker: Option<Seeker>,
    is_ym: bool,
    timing: Option<Timing>,
    sample_rate: u32,
    /// Frames rendered since the tune opened.
    written: AtomicU64,
    /// Each frame's channels, a signed byte each.
    waves: Box<[AtomicU64]>,
    /// Each block's packed `Moment`.
    moments: Box<[[AtomicU64; 3]]>,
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
            is_ym: matches!(song.source, Source::Ym(_)),
            timing: song.timing,
            sample_rate: sample_rate.max(1),
            written: AtomicU64::new(0),
            waves: (0..HISTORY).map(|_| AtomicU64::new(0)).collect(),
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

    /// Go to a time in a module or YM tune. Walks through a module on this
    /// thread.
    pub fn seek(&self, time: Duration) {
        let Some(timing) = self.timing else {
            return;
        };
        let frames =
            time.min(timing.duration).as_nanos() * u128::from(self.sample_rate) / 1_000_000_000;
        let frames = u64::try_from(frames).unwrap_or(0);
        let (start, target) = if let Some(seeker) = &self.seeker {
            let checkpoint = seeker.at(frames);
            let target = Moment::new(
                checkpoint.position(),
                checkpoint.elapsed_frames(),
                checkpoint.channels(),
            );
            (Start::Module(checkpoint), target)
        } else if self.is_ym {
            let target = Moment {
                elapsed: frames,
                ..Moment::default()
            };
            (Start::Ym(frames), target)
        } else {
            return;
        };
        *self.seek.lock().unwrap_or_else(PoisonError::into_inner) = Seek {
            waiting: Some(start),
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
                let words = self.moments[block].each_ref();
                Moment::unpack(words.map(|word| word.load(Ordering::Relaxed)))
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
                if let Some(Start::Module(checkpoint)) = self.take_seek() {
                    engine.jump(&checkpoint);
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
            Source::Ym(pump) => {
                if let Some(Start::Ym(frames)) = self.take_seek() {
                    pump.seek(frames);
                }
                self.record(pump.as_mut(), out);
                Status::Going
            }
            Source::Gbs(pump) => {
                self.record(pump.as_mut(), out);
                if pump.source().last_error().is_some() {
                    Status::Failed
                } else {
                    Status::Going
                }
            }
            Source::Nsf(pump) => {
                self.record(pump.as_mut(), out);
                if pump.source().last_error().is_some() {
                    Status::Failed
                } else {
                    Status::Going
                }
            }
            Source::Sap(pump) => {
                self.record(pump.as_mut(), out);
                if pump.source().last_error().is_some() {
                    Status::Failed
                } else if pump.is_finished() {
                    Status::Finished
                } else {
                    Status::Going
                }
            }
            Source::Spc(pump) => {
                self.record(pump.as_mut(), out);
                if pump.source().last_error().is_some() {
                    Status::Failed
                } else if pump.is_finished() {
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

    /// The seek that is waiting, unless the interface is touching it.
    fn take_seek(&self) -> Option<Start> {
        let mut seek = self.seek.try_lock().ok()?;
        let start = seek.waiting.take()?;
        seek.from = self.written.load(Ordering::Relaxed);
        Some(start)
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
                let bytes = u64::from_le_bytes(bytes);
                self.waves[written as usize % HISTORY].store(bytes, Ordering::Relaxed);
                written += 1;
            });
            let slot = &self.moments[start as usize / BLOCK % self.moments.len()];
            for (word, value) in slot.iter().zip(player.now().pack()) {
                word.store(value, Ordering::Relaxed);
            }
            rest = next;
            if written == start {
                rest.fill(0.0);
                break;
            }
        }
        self.written.store(written, Ordering::Release);
    }
}

/// The channels to mute so that one plays alone, or none if it already does.
#[must_use]
pub fn solo(muted: u32, channel: usize, channels: u8) -> u32 {
    let all = (1 << channels) - 1;
    let others = all & !(1 << channel);
    if muted == others { 0 } else { others }
}

/// `width` samples of a wave, from where it rises through zero. That holds it
/// still. `samples` needs some to spare.
#[must_use]
pub fn steady(samples: &[i8], width: usize) -> &[i8] {
    let last = samples.len().saturating_sub(width);
    let start = samples
        .windows(2)
        .take(last)
        .position(|pair| pair[0] < 0 && pair[1] >= 0)
        .unwrap_or(last);
    &samples[start..(start + width).min(samples.len())]
}

#[cfg(test)]
mod tests {
    use super::{Moment, Transport, solo, steady};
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

    /// Two seconds of YM3: A-4 on voice 1, then the A above it.
    fn ym() -> Vec<u8> {
        let mut bytes = b"YM3!".to_vec();
        for register in 0..14 {
            for frame in 0..100 {
                bytes.push(match register {
                    2 => [28, 142][frame / 50],
                    3 => [1, 0][frame / 50],
                    7 => 0x3d,
                    9 => 15,
                    13 => 0xff,
                    _ => 0,
                });
            }
        }
        bytes
    }

    #[test]
    fn a_ym_tune_seeks_and_loops() {
        let (transport, mut source) = play(ym(), Format::Ym, None);
        let voice = |note| std::array::from_fn(|voice| (0, if voice == 1 { note } else { 0 }));
        transport.render(&mut source, &mut [0.0; 9_600]);
        assert_eq!(transport.moment(0).channels, voice(69));

        transport.seek(Duration::from_millis(1_500));
        let time = |delay| transport.time(transport.moment(delay));
        assert_eq!(time(0), Duration::from_millis(1_500), "at once");
        transport.render(&mut source, &mut [0.0; 9_600]);
        assert_eq!(time(0), Duration::from_millis(1_600));
        assert_eq!(transport.moment(0).channels, voice(81));
        for _ in 0..5 {
            transport.render(&mut source, &mut [0.0; 9_600]);
        }
        assert_eq!(time(0), Duration::from_millis(100), "round again");
        assert_eq!(transport.moment(0).channels, voice(69));

        assert!(song::ym_opens(&ym()));
        let mix = b"MIX1LeOnArD!".to_vec();
        assert!(!song::ym_opens(&mix));
        let refused = song::open(mix.into(), Format::Ym, None, 48_000).err();
        assert!(refused.is_some_and(|message| message.starts_with("This is a MIX1 file")));
    }

    #[test]
    fn a_game_boy_tune_reports_four_voices() {
        // init: hold 440 Hz on the first pulse and start the noise; RET.
        // play: that RET.
        let writes = [
            (0x12, 0xf0),
            (0x13, 0xd6),
            (0x14, 0x86),
            (0x21, 0xf0),
            (0x23, 0x80),
        ];
        let code = writes
            .iter()
            .flat_map(|&(register, value)| [0x3e, value, 0xe0, register]);
        let mut bytes = vec![0; 0x70];
        bytes[..6].copy_from_slice(b"GBS\x01\x01\x01");
        bytes[6..14].copy_from_slice(&[0x00, 0x40, 0x00, 0x40, 0x14, 0x40, 0xfe, 0xff]);
        bytes.extend(code);
        bytes.push(0xc9);

        let (transport, mut source) = play(bytes.clone(), Format::Gbs, None);
        for _ in 0..20 {
            transport.render(&mut source, &mut [0.0; 1_024]);
        }
        assert_eq!(
            transport.moment(0).channels[..4],
            [(0, 69), (0, 0), (0, 0), (0, 0)]
        );
        let moving = |channel| {
            let mut wave = [0; 256];
            transport.wave(0, channel, &mut wave);
            wave.iter().max() > wave.iter().min()
        };
        assert_eq!([0, 1, 2, 3].map(moving), [true, false, false, true]);

        bytes[0x70] = 0xd3;
        let refused = song::open(bytes.into(), Format::Gbs, None, 48_000).err();
        assert_eq!(
            refused.as_deref(),
            Some("This tune's own program stops before it plays.")
        );
    }

    #[test]
    fn an_atari_tune_for_two_chips_reports_eight_voices_and_its_end() {
        // init: hold 440 Hz on the first chip's first channel and 880 Hz on
        // the second's last; RTS. play: that RTS.
        let writes = [(0x00, 71), (0x01, 0xa8), (0x16, 35), (0x17, 0xa8)];
        let code = writes
            .iter()
            .flat_map(|&(register, value)| [0xa9, value, 0x8d, register, 0xd2]);
        let mut bytes = b"SAP\r\nSTEREO\r\nTYPE B\r\nINIT 2000\r\nPLAYER 2014\r\n\
            TIME 00:00.2\r\n\xff\xff\x00\x20\x14\x20"
            .to_vec();
        bytes.extend(code);
        bytes.push(0x60);

        let (transport, mut source) = play(bytes, Format::Sap, None);
        for _ in 0..18 {
            transport.render(&mut source, &mut [0.0; 1_024]);
        }
        let notes = transport.moment(0).channels.map(|(_, note)| note);
        assert_eq!(notes, [69, 0, 0, 0, 0, 0, 0, 81]);
        let mut wave = [0; 256];
        transport.wave(0, 7, &mut wave);
        assert!(wave.iter().max() > wave.iter().min());
        assert_eq!(transport.status(), 0);
        transport.render(&mut source, &mut [0.0; 1_024]);
        assert_eq!(transport.status(), 1, "after 200 ms");

        let recorded = b"SAP\r\nTYPE R\r\n\xff\xff\x00".to_vec();
        assert!(!song::sap_opens(&recorded));
        let refused = song::open(recorded.into(), Format::Sap, None, 48_000).err();
        assert_eq!(
            refused.as_deref(),
            Some(
                "This is a recording of what a program sent to the sound chip, a kind of SAP \
                 file Play198x can't play."
            )
        );
    }

    #[test]
    fn a_snes_tune_reports_eight_voices_and_its_end() {
        // BRA to itself, while the last voice plays a square wave.
        let mut bytes = vec![0; 0x1_0200];
        let mut put = |at: usize, data: &[u8]| bytes[at..at + data.len()].copy_from_slice(data);
        put(0, b"SNES-SPC700 Sound File Data v0.30");
        put(0x26, &[0x02]);
        put(0x4e, b"A Game");
        put(0xa9, b"1");
        put(0x300, &[0x2f, 0xfe]);
        put(0x1100, &[0x00, 0x11, 0x00, 0x11]);
        put(
            0x1200,
            &[0xb3, 0x77, 0x77, 0x77, 0x77, 0x99, 0x99, 0x99, 0x99],
        );
        put(0x1_0170, &[0x40, 0x40, 0, 4, 0, 0, 0, 0x7f]);
        put(0x1_010c, &[0x7f]);
        put(0x1_014c, &[0x80]);
        put(0x1_015d, &[0x10]);
        put(0x1_016c, &[0x20]);

        let song = song::open(bytes.clone().into(), Format::Spc, None, 48_000);
        let about = song.ok().map(|it| (it.about.comment, it.about.channels));
        assert_eq!(about, Some(("A Game".to_owned(), 8)));
        let (transport, mut source) = play(bytes.clone(), Format::Spc, None);
        transport.render(&mut source, &mut [0.0; 9_600]);
        let moving = |channel| {
            let mut wave = [0; 256];
            transport.wave(0, channel, &mut wave);
            wave.iter().max() > wave.iter().min()
        };
        assert!(moving(7) && !moving(0));
        assert_eq!(transport.status(), 0);
        for _ in 0..12 {
            transport.render(&mut source, &mut [0.0; 9_600]);
        }
        assert_eq!(transport.status(), 1, "after a second");

        bytes.truncate(0x8000);
        assert!(!song::spc_opens(&bytes));
        let refused = song::open(bytes.into(), Format::Spc, None, 48_000).err();
        assert_eq!(refused.as_deref(), Some("This SPC file is cut short."));
    }

    #[test]
    fn an_nes_tune_reports_five_voices() {
        // init: hold 440 Hz on the first pulse and start a sample on the
        // fifth channel; RTS. play: that RTS.
        let writes = [
            (0x00, 0xbf),
            (0x02, 0xfd),
            (0x03, 0x00),
            (0x10, 0x4f),
            (0x12, 0x00),
            (0x13, 0x01),
            (0x15, 0x11),
        ];
        let mut code: Vec<u8> = writes
            .iter()
            .flat_map(|&(register, value)| [0xa9, value, 0x8d, register, 0x40])
            .collect();
        let play_at = code.len() as u8;
        code.push(0x60);
        code.resize(0x4000, 0);
        code.extend([
            0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0, 0, 0, 0,
        ]);
        let mut bytes = vec![0; 0x80];
        bytes[..8].copy_from_slice(b"NESM\x1a\x01\x01\x01");
        bytes[8..14].copy_from_slice(&[0x00, 0x80, 0x00, 0x80, play_at, 0x80]);
        bytes.extend(code);

        let (transport, mut source) = play(bytes.clone(), Format::Nsf, None);
        for _ in 0..20 {
            transport.render(&mut source, &mut [0.0; 1_024]);
        }
        let quiet = (0, 0);
        assert_eq!(
            transport.moment(0).channels[..5],
            [(0, 69), quiet, quiet, quiet, quiet]
        );
        let moving = |channel| {
            let mut wave = [0; 256];
            transport.wave(0, channel, &mut wave);
            wave.iter().max() > wave.iter().min()
        };
        assert_eq!(
            [0, 1, 2, 3, 4].map(moving),
            [true, false, false, false, true]
        );

        bytes[0x7b] = 1;
        assert!(!song::nsf_opens(&bytes));
        let refused = song::open(bytes.into(), Format::Nsf, None, 48_000).err();
        assert_eq!(
            refused.as_deref(),
            Some(
                "This tune needs the extra Konami VRC6 sound chip from its game's cartridge, \
                 which Play198x can't play yet."
            )
        );
    }

    #[test]
    fn a_wave_starts_where_it_rises() {
        let mut samples = [5_i8; 40];
        samples[10] = -5;
        assert_eq!(steady(&samples, 20)[..2], [-5, 5]);
        samples = [1; 40];
        samples[39] = 9;
        let newest = steady(&samples, 20);
        assert_eq!(
            (newest.len(), newest[19]),
            (20, 9),
            "without one, the newest"
        );
    }

    #[test]
    fn playing_one_channel_alone_twice_plays_them_all() {
        assert_eq!(solo(0, 1, 4), 0b1101);
        assert_eq!(solo(0b1101, 1, 4), 0);
        assert_eq!(solo(0b1101, 0, 4), 0b1110);
    }
}
