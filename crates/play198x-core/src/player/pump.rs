//! Turning a player that thinks in frames into one that fills any request.
//!
//! # The mismatch this exists for
//!
//! A tune that is really a program produces audio a frame at a time: run one
//! interrupt, drain the sound chip, and you have 960 stereo frames at 48kHz —
//! never 128, which is what a Web Audio worklet asks for.
//!
//! Something has to reconcile those, and **where** it goes is the decision.
//! Put it in the worklet and the one piece of code that should not know which
//! format is playing learns that `.ay` arrives in lumps; every later
//! frame-driven format then has to agree with that arrangement. Put it in the
//! `.ay` player and SID, NSF and SAP each write it again — four chances to
//! get a seam wrong that is audible as a click at 50Hz when you do.
//!
//! So it goes here, once, behind [`FrameSource`]: a format says how to run one
//! frame, and inherits the reconciliation and the tests that hold it down.
//!
//! # Why not just render a frame per callback
//!
//! Because the callback's size is not ours to choose. The Web Audio render
//! quantum is fixed by the spec at 128 samples, and 960 does not divide by it
//! evenly at every sample rate — 44,100 gives 882 samples a frame, which is
//! 6.89 quanta. Any scheme that assumes a whole-number relationship is a
//! scheme that drifts.

use super::{Player, Position};

/// The most voices any format has: an Atari tune for two sound chips, with
/// four channels each.
pub const VOICES: usize = 8;

/// Something that produces audio exactly one frame at a time.
///
/// Implement this for a format whose player is driven by an interrupt rather
/// than by a clock of its own, and [`FramePump`] makes it a [`Player`].
pub trait FrameSource {
    /// Advance one frame: run the tune's interrupt routine, or apply the next
    /// register dump, or whatever this format does once per frame.
    fn frame(&mut self);

    /// Fill `out` with this frame's interleaved stereo, returning the frames
    /// written. Called once per [`Self::frame`], with a buffer at least
    /// [`Self::samples_per_frame`] frames long.
    fn render_frame(&mut self, out: &mut [f32]) -> usize;

    /// How many stereo frames the frame just run will produce.
    ///
    /// **Asked after every [`Self::frame`], never cached across frames.** A
    /// SID driven by a CIA timer does not run at a fixed rate, and a pump that
    /// remembered the first answer would be the reason that format had to be
    /// special-cased. Answering with a constant is fine; being *asked* every
    /// time is what keeps the varying case ordinary.
    fn samples_per_frame(&self) -> usize;

    /// Which subtune is playing.
    ///
    /// Defaults to 0, which is the whole answer for a format that carries one
    /// tune per file — a register dump has no subtunes to choose between.
    /// `.ay` and SID override it. It lives here rather than on the pump
    /// because the subtune is a property of what is playing, not of the
    /// buffering in front of it.
    fn song(&self) -> usize {
        0
    }

    /// The longest frame this source can produce, in stereo frames. The pump
    /// makes room for it once, so that playing allocates nothing.
    fn longest_frame(&self) -> usize {
        self.samples_per_frame()
    }

    /// One voice's own samples for the frame last rendered, about -1.0 to
    /// 1.0. Empty for a voice the format does not have.
    fn voice_samples(&self, _voice: usize) -> &[f32] {
        &[]
    }

    /// The pitch a voice is playing, in hertz. `None` when it is quiet or has
    /// no pitch, as noise does.
    fn voice_pitch(&self, _voice: usize) -> Option<f32> {
        None
    }

    /// Leave a voice out of the mix, or put it back. The tune's own code runs
    /// on unaware.
    fn set_voice_muted(&mut self, _voice: usize, _muted: bool) {}
}

/// Where a song stops, in output frames from its start.
#[derive(Clone, Copy)]
struct Ending {
    fade_from: u64,
    fade: u64,
}

impl Ending {
    /// How loud the song is at `at`, or `None` once it is over.
    fn gain(self, at: u64) -> Option<f32> {
        match at.checked_sub(self.fade_from) {
            None => Some(1.0),
            Some(into) if into < self.fade => Some(1.0 - into as f32 / self.fade as f32),
            Some(_) => None,
        }
    }
}

/// Serves any request from a [`FrameSource`], a frame at a time.
pub struct FramePump<S: FrameSource> {
    source: S,
    /// The current frame's samples, interleaved. Grown only when a frame
    /// arrives longer than any seen so far, so the steady state allocates
    /// nothing — which matters because this runs on the audio thread.
    frame: Vec<f32>,
    /// How much of `frame` holds this frame's samples. Not `frame.len()`:
    /// the buffer keeps its capacity when a shorter frame follows a longer
    /// one, so its length would overstate what is valid.
    filled: usize,
    /// Read cursor into `frame`, in stereo frames.
    cursor: usize,
    playing: bool,
    frames_run: u32,
    /// Output frames played since the song started.
    elapsed: u64,
    ending: Option<Ending>,
    finished: bool,
}

impl<S: FrameSource> FramePump<S> {
    /// Wrap a source. Nothing is rendered until the first [`Player::render`].
    pub fn new(source: S) -> Self {
        Self {
            frame: vec![0.0; source.longest_frame() * 2],
            source,
            filled: 0,
            cursor: 0,
            playing: true,
            frames_run: 0,
            elapsed: 0,
            ending: None,
            finished: false,
        }
    }

    /// End the song `length` output frames from its start, fading out over
    /// the `fade` frames after that. Without this it plays for ever.
    pub fn end_after(&mut self, length: u64, fade: u64) {
        self.ending = Some(Ending {
            fade_from: length,
            fade,
        });
    }

    /// Whether the song has reached the end set by [`Self::end_after`]. It
    /// renders silence from then on.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Output frames played since the song started, not counting pauses.
    #[must_use]
    pub fn elapsed_frames(&self) -> u64 {
        self.elapsed
    }

    /// See [`FrameSource::set_voice_muted`]. It takes effect from the next
    /// frame the source runs.
    pub fn set_voice_muted(&mut self, voice: usize, muted: bool) {
        self.source.set_voice_muted(voice, muted);
    }

    /// Move the source, and carry on from `elapsed` output frames.
    #[cfg(feature = "ym")]
    pub(crate) fn jump(&mut self, elapsed: u64, go: impl FnOnce(&mut S)) {
        go(&mut self.source);
        self.filled = 0;
        self.cursor = 0;
        self.elapsed = elapsed;
        self.finished = false;
    }

    /// The source underneath, for the format-specific things a `Player` does
    /// not expose.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// Run one frame and refill the buffer from it.
    fn pump(&mut self) {
        self.source.frame();
        self.frames_run = self.frames_run.saturating_add(1);

        let wanted = self.source.samples_per_frame();
        if self.frame.len() < wanted * 2 {
            self.frame.resize(wanted * 2, 0.0);
        }
        self.filled = self.source.render_frame(&mut self.frame[..wanted * 2]);
        self.cursor = 0;
    }
}

impl<S: FrameSource> FramePump<S> {
    /// [`Player::render`], handing `each` every voice's own sample for every
    /// output frame. It is not called for frames that are only silence.
    pub fn render_with(&mut self, out: &mut [f32], mut each: impl FnMut([f32; VOICES])) -> usize {
        let wanted = out.len() / 2;
        let mut written = 0;
        while self.playing && !self.finished && written < wanted {
            if self.cursor >= self.filled {
                self.pump();
                // A source that yields nothing would spin here forever.
                // Treat it as silence rather than hanging the audio thread.
                if self.filled == 0 {
                    break;
                }
            }

            let take = (self.filled - self.cursor).min(wanted - written);
            let src = self.cursor * 2..(self.cursor + take) * 2;
            let dst = &mut out[written * 2..(written + take) * 2];
            dst.copy_from_slice(&self.frame[src]);

            let voices: [&[f32]; VOICES] =
                std::array::from_fn(|voice| self.source.voice_samples(voice));
            for slot in dst.as_chunks_mut::<2>().0 {
                let gain = self.ending.map_or(Some(1.0), |it| it.gain(self.elapsed));
                let Some(gain) = gain else {
                    self.finished = true;
                    break;
                };
                *slot = slot.map(|sample| sample * gain);
                each(voices.map(|voice| voice.get(self.cursor).map_or(0.0, |it| it * gain)));
                self.cursor += 1;
                self.elapsed += 1;
                written += 1;
            }
        }
        // Exact zeroes for the rest of the request, per the trait's rule: a
        // worklet handed a short buffer clicks, and a stale one screeches.
        out[written * 2..wanted * 2].fill(0.0);
        wanted
    }
}

impl<S: FrameSource> Player for FramePump<S> {
    fn render(&mut self, out: &mut [f32]) -> usize {
        self.render_with(out, |_| {})
    }

    fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    fn position(&self) -> Position {
        Position::Frame {
            song: self.source.song(),
            frame: self.frames_run,
        }
    }
}
