//! Turning a sound chip's output into samples without letting through what is
//! too high to hear.
//!
//! Tunes often rest a channel by giving it a frequency far above hearing. An
//! average over each sample only makes such a tone quieter, and what is left
//! of it comes out as a whine somewhere below half the sample rate.

use std::f32::consts::PI;

/// How many averages make one sample.
pub(crate) const OVERSAMPLING: u32 = 4;
/// The filter's length in averages. At 48 kHz this is flat to 19 kHz, and
/// takes 75 dB off everything from 26 kHz up.
const LENGTH: usize = 128;
/// The middle of the filter's slope, as a share of the highest frequency that
/// the samples can hold.
const CUTOFF: f32 = 0.9;

/// Brings `N` channels at once down to a sample rate: first to averages, and
/// then through a low-pass filter.
pub(crate) struct Downsampler<const N: usize> {
    /// Readings a second.
    input_rate: u32,
    /// One over that.
    share: f32,
    /// Averages a second.
    average_rate: u32,
    /// How far the next reading is from the next average to the one after, out
    /// of `input_rate`.
    phase: u32,
    /// The next average and the one after: each channel's sum so far, and the
    /// weight of what is in it.
    sums: [([f32; N], f32); 2],
    weights: [f32; LENGTH],
    averages: [[f32; N]; LENGTH],
    /// Where the next average goes, over the oldest.
    next: usize,
    /// Averages still to come before the next sample.
    wanted: u32,
}

impl<const N: usize> Downsampler<N> {
    /// Takes `input_rate` readings a second. `sample_rate` can be no more than
    /// that over [`OVERSAMPLING`].
    pub(crate) fn new(input_rate: u32, sample_rate: u32) -> Self {
        // A windowed sinc, with Blackman's window.
        let mut weights = std::array::from_fn(|at| {
            let turn = 2.0 * PI * (at as f32 + 0.5) / LENGTH as f32;
            let window = 0.42 - 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos();
            let from_middle = at as f32 + 0.5 - LENGTH as f32 / 2.0;
            let angle = PI * from_middle * CUTOFF / OVERSAMPLING as f32;
            window * angle.sin() / angle
        });
        let sum: f32 = weights.iter().sum();
        for weight in &mut weights {
            *weight /= sum;
        }
        Self {
            input_rate,
            share: 1.0 / input_rate as f32,
            average_rate: sample_rate * OVERSAMPLING,
            phase: 0,
            sums: [([0.0; N], 0.0); 2],
            weights,
            averages: [[0.0; N]; LENGTH],
            next: 0,
            wanted: OVERSAMPLING,
        }
    }

    /// Take a reading. Every so often that completes a sample.
    pub(crate) fn push(&mut self, reading: [f32; N]) -> Option<[f32; N]> {
        // Share each reading between the averages on each side of it, by how
        // near it is. Counted whole in one, a tone too high to hear would leave
        // a new one behind.
        let later = self.phase as f32 * self.share;
        for ((sums, total), share) in self.sums.iter_mut().zip([1.0 - later, later]) {
            for (sum, level) in sums.iter_mut().zip(reading) {
                *sum += level * share;
            }
            *total += share;
        }
        self.phase += self.average_rate;
        if self.phase < self.input_rate {
            return None;
        }
        self.phase -= self.input_rate;
        let [(sums, total), after] = self.sums;
        self.sums = [after, ([0.0; N], 0.0)];
        self.averages[self.next] = sums.map(|sum| sum / total);
        self.next = (self.next + 1) % LENGTH;
        self.wanted -= 1;
        if self.wanted > 0 {
            return None;
        }
        self.wanted = OVERSAMPLING;
        Some(self.filtered())
    }

    fn filtered(&self) -> [f32; N] {
        let (newer, older) = self.averages.split_at(self.next);
        let mut sample = [0.0; N];
        for (weight, average) in self.weights.iter().zip(older.iter().chain(newer)) {
            for (sum, level) in sample.iter_mut().zip(average) {
                *sum += weight * level;
            }
        }
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT_RATE: u32 = 2_000_000;
    const RATE: u32 = 48_000;

    /// How loud a square wave comes out, from 1. Its first harmonic alone is
    /// 1.27. It is high and then low for `half` readings each.
    fn level(half: usize) -> f32 {
        let mut sampler = Downsampler::new(INPUT_RATE, RATE);
        let samples: Vec<f32> = (0..INPUT_RATE as usize / 20)
            .filter_map(|at| sampler.push([if at / half % 2 == 0 { 1.0 } else { -1.0 }]))
            .map(|[sample]| sample)
            .collect();
        assert!(samples.len().abs_diff(RATE as usize / 20) <= 1);
        let settled = &samples[LENGTH..];
        settled.iter().fold(0.0, |most, it| it.abs().max(most))
    }

    #[test]
    fn keeps_what_can_be_heard_and_drops_the_rest() {
        // 9, 13 and 17.5 kHz.
        for half in [111, 77, 57] {
            let level = level(half);
            assert!((1.15..1.3).contains(&level), "{half}: {level}");
        }
        // 30 to 143 kHz.
        for half in [33, 16, 15, 8, 7] {
            let level = level(half);
            assert!(level < 0.005, "{half}: {level}");
        }
    }
}
