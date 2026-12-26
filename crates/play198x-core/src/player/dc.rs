//! The DC-blocking filter the chip players share.

/// Target -3dB cutoff for the DC-blocking high-pass both signal paths run
/// through (see [`DcBlocker`]). Real hardware AC-couples the amplifier, so a
/// held level decays to silence instead of sitting as a constant offset;
/// this is the digital equivalent. Chosen deliberately,
/// not copied from a canned `R`: a 1-bit beeper engine has no practical use
/// below roughly 50Hz (the resolution and the audibility both fall apart
/// down there), so 35Hz sits well clear of anything a tune would use as a
/// tone, while being high enough that the filter settles within about one
/// output frame (20ms) rather than leaving a real click's decay tail
/// hanging into the next frame or two.
const DC_BLOCKER_CUTOFF_HZ: f32 = 35.0;

/// The one-pole DC-blocking high-pass both the beeper and the AY chip run
/// through: `y[n] = x[n] - x[n-1] + R*y[n-1]`.
///
/// One implementation, two instances. The two signals need the same filter
/// and must not share its state — a filter is a memory of what it has
/// already seen, so mixing two sources through one instance would make each
/// one's transients appear in the other's output.
pub(crate) struct DcBlocker {
    /// The pole, `R`, derived from the caller's `sample_rate` so the cutoff
    /// (see [`DC_BLOCKER_CUTOFF_HZ`]) — and so the decay time — stays the
    /// same whatever rate this player runs at, and floored at 0 so a
    /// nonsense rate cannot put it outside the region where this filter
    /// converges. See [`DcBlocker::new`]. A fixed literal would tie the
    /// cutoff to whichever rate happened to be used when it was chosen, and
    /// this player takes an arbitrary caller-supplied one (44.1kHz and 48kHz
    /// are both realistic), so the two would otherwise sound subtly
    /// different.
    r: f32,
    /// `x[n-1]`: the previous input sample.
    prev_x: f32,
    /// `y[n-1]`: the previous output. Carried across frame boundaries, never
    /// reset per frame — resetting it would reintroduce a step at every
    /// frame edge, audible as a click at 50Hz.
    prev_y: f32,
}

impl DcBlocker {
    /// `R = 1 - 2*pi*fc/fs` for a one-pole high-pass's -3dB point at `fc`,
    /// held inside the region where that filter is stable.
    ///
    /// `y[n] = x[n] - x[n-1] + R*y[n-1]` converges only while `|R| < 1`. `R`
    /// can never exceed 1 for a positive rate, so the bound that matters is
    /// the lower one: `R > -1` needs `fs > pi*fc`, about 110Hz at this
    /// cutoff. Below that the filter does not merely sound wrong, it grows
    /// without limit — at `fs = 0` a tune driving the speaker reaches an
    /// infinite peak by its eighteenth frame, and `render`'s clamp cannot
    /// help because `inf` clamps to 1.0 and takes the whole mix with it.
    ///
    /// Clamped at 0 rather than at the -1 stability edge, which is two
    /// judgements rather than one. `R` goes negative below `2*pi*fc` (about
    /// 220Hz), where the filter alternates sign each sample instead of
    /// decaying — technically stable and nothing like the intended
    /// behaviour. And a floor at the edge of stability is a floor with no
    /// margin: `R = -0.999` converges so slowly it is indistinguishable
    /// from divergence over any frame count anyone would render. `R = 0`
    /// leaves `y[n] = x[n] - x[n-1]`, which still blocks DC and cannot
    /// diverge, so a nonsense rate degrades to a plain difference rather
    /// than to infinity.
    ///
    /// This is the floor that matters, and it is not the one on
    /// `AyPlayer::new`'s `sample_rate`: that one stops a division by zero
    /// and keeps a frame's sample count non-zero, and it leaves `R` at
    /// -218.9.
    pub(crate) fn new(sample_rate: u32) -> Self {
        let r = 1.0 - (2.0 * std::f32::consts::PI * DC_BLOCKER_CUTOFF_HZ) / sample_rate as f32;
        Self {
            // `max` and not `clamp`: `R` has no upper bound to enforce, and
            // this also catches the `NaN` that `0.0 / 0.0` would produce,
            // because `f32::max` returns the other operand for a NaN.
            r: r.max(0.0),
            prev_x: 0.0,
            prev_y: 0.0,
        }
    }

    #[cfg(feature = "ay")]
    /// Forget everything seen so far, without changing the cutoff. Used to
    /// start playback from a filter that has seen nothing — see
    /// [`AyPlayer::discard_init_output`].
    pub(crate) fn reset(&mut self) {
        self.prev_x = 0.0;
        self.prev_y = 0.0;
    }

    pub(crate) fn filter(&mut self, x: f32) -> f32 {
        let y = x - self.prev_x + self.r * self.prev_y;
        self.prev_x = x;
        self.prev_y = y;
        y
    }
}
