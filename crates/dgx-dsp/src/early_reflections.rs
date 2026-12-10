//! Candidate 48 kHz, pre-HRTF early reflections. Not a measured room.
//! Each reflected path has a virtual speaker direction, so the existing
//! renderer can supply timing and level differences between the ears.
const SIZE: usize = 1024;
const MASK: usize = SIZE - 1;
const RAMP: u16 = 480;
const EARLY: usize = 312; // 6.5 ms
const LATE: usize = 648; // 13.5 ms

pub struct EarlyReflections {
    history: Box<[[f32; 8]]>,
    cursor: usize,
    channels: usize,
    gain: f32,
    low: [f32; 8],
    high: [f32; 8],
    target: f32,
    mix: f32,
    left: u16,
}

impl EarlyReflections {
    pub fn new(channels: usize) -> Option<Self> {
        Self::with_gain(channels, 1.)
    }

    /// Set a fixed reflected-path gain off the audio callback.
    /// No gain change to dry arrivals. Limit the experiment to +6 dB.
    pub fn with_gain(channels: usize, gain: f32) -> Option<Self> {
        if (channels != 6 && channels != 8) || !(0. ..=2.).contains(&gain) {
            return None;
        }
        let mut history = Vec::new();
        history.try_reserve_exact(SIZE).ok()?;
        history.resize(SIZE, [0.; 8]);
        Some(Self {
            history: history.into_boxed_slice(),
            cursor: 0,
            channels,
            gain,
            low: [0.; 8],
            high: [0.; 8],
            target: 0.,
            mix: 0.,
            left: 0,
        })
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        let target = if enabled { 1. } else { 0. };
        if target != self.target {
            self.target = target;
            self.left = RAMP;
        }
    }

    pub fn settled(&self) -> bool {
        self.left == 0
    }

    pub fn reset(&mut self) {
        self.history.fill([0.; 8]);
        self.low.fill(0.);
        self.high.fill(0.);
        self.cursor = 0;
        self.mix = self.target;
        self.left = 0;
    }

    /// Interleaved Windows FL, FR, FC, LFE, BL, BR[, SL, SR].
    /// In-place; the history sees only dry input, not its own reflections.
    /// No allocation, no lookahead, no block-size dependency.
    pub fn process(&mut self, frames: &mut [f32]) -> bool {
        if !frames.len().is_multiple_of(self.channels) {
            return false;
        }
        let left_side = if self.channels == 8 { 6 } else { 4 };
        let right_side = left_side + 1;
        for frame in frames.chunks_exact_mut(self.channels) {
            for (i, &sample) in frame.iter().enumerate() {
                if i == 3 {
                    continue;
                } // no LFE in the reflected signal
                let sample = if sample.is_finite() {
                    sample.clamp(-4., 4.)
                } else {
                    0.
                };
                // Difference of 6 kHz and 180 Hz one-pole low-passes:
                // damp room arrivals, preserve dry spectrum and bass.
                self.high[i] = zap(self.high[i] + 0.54406 * (sample - self.high[i]));
                self.low[i] = zap(self.low[i] + 0.023286 * (sample - self.low[i]));
                self.history[self.cursor][i] = self.high[i] - self.low[i];
            }
            if self.left != 0 {
                self.mix += (self.target - self.mix) / f32::from(self.left);
                self.left -= 1;
            }
            if self.mix != 0. && self.gain != 0. {
                let level = self.mix * self.gain;
                let near = self.history[self.cursor.wrapping_sub(EARLY) & MASK];
                let far = self.history[self.cursor.wrapping_sub(LATE) & MASK];
                let mut wet = [0.; 8];
                wet[left_side] += 0.092 * near[0] + 0.031 * near[2];
                wet[right_side] += 0.092 * near[1] + 0.031 * near[2];
                wet[5] += 0.051 * far[0] + 0.019 * far[2];
                wet[4] += 0.051 * far[1] + 0.019 * far[2];
                wet[0] += 0.064 * near[4] + 0.066 * near[6] + 0.036 * far[5];
                wet[1] += 0.064 * near[5] + 0.066 * near[7] + 0.036 * far[4];
                if self.channels == 8 {
                    wet[5] += 0.039 * far[6];
                    wet[4] += 0.039 * far[7];
                }
                for (i, v) in frame.iter_mut().enumerate() {
                    if wet[i] != 0. {
                        *v += wet[i] * level;
                    }
                }
            }
            self.cursor = (self.cursor + 1) & MASK;
        }
        true
    }
}

fn zap(value: f32) -> f32 {
    if value.abs() < 1e-20 {
        0.
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn impulse(channels: usize, ch: usize) -> Vec<f32> {
        let mut x = vec![0.; channels * 1200];
        x[ch] = 1.;
        x
    }

    #[test]
    fn direct_arrival_and_lfe_are_unchanged() {
        assert!(EarlyReflections::new(2).is_none());
        for channels in [6, 8] {
            let mut r = EarlyReflections::new(channels).unwrap();
            let x = impulse(channels, 0);
            let mut y = x.clone();
            assert!(r.process(&mut y));
            assert_eq!(x, y);
            assert!(!r.process(&mut [0.; 3]));
            r.set_enabled(true);
            r.reset();
            assert!(r.process(&mut y));
            assert_eq!(&x[..EARLY * channels], &y[..EARLY * channels]);
            assert!(y[EARLY * channels + if channels == 8 { 6 } else { 4 }] > 0.04);
            let x = impulse(channels, 3);
            r.reset();
            let mut y = x.clone();
            assert!(r.process(&mut y));
            assert_eq!(x, y);
        }
    }

    #[test]
    fn reflection_azimuth_mirrors_and_center_stays_symmetric() {
        let swap = [1, 0, 2, 3, 5, 4, 7, 6];
        let mut a = EarlyReflections::new(8).unwrap();
        let mut b = EarlyReflections::new(8).unwrap();
        a.set_enabled(true);
        a.reset();
        b.set_enabled(true);
        b.reset();
        let mut l = impulse(8, 0);
        let mut r = impulse(8, 1);
        assert!(a.process(&mut l) && b.process(&mut r));
        for (l, r) in l.chunks_exact(8).zip(r.chunks_exact(8)) {
            for (i, j) in swap.into_iter().enumerate() {
                assert_eq!(l[i], r[j]);
            }
        }
        let mut c = impulse(8, 2);
        a.reset();
        assert!(a.process(&mut c));
        let e = |x: &[f32]| x[8..].iter().map(|v| v * v).sum::<f32>();
        assert!(e(&c) < 0.27 * e(&l), "center reflection should be quieter");
        for frame in c.chunks_exact(8) {
            for (i, j) in swap.into_iter().enumerate() {
                assert_eq!(frame[i], frame[j]);
            }
        }
    }

    #[test]
    fn pre_hrtf_reflection_produces_interaural_cues_unlike_mono_control() {
        use crate::{
            eq::Band,
            pipeline::SurroundLayout,
            prepared::{PreparedHeadphone, PROFILE_BYTES},
        };
        let mut profile = vec![0_u8; PROFILE_BYTES];
        let hrir = [
            (0, 0, 0, 0.6_f64),
            (0, 1, 0, 0.6),
            (6, 0, 0, 0.65),
            (6, 1, 9, 0.27),
            (5, 0, 9, 0.27),
            (5, 1, 0, 0.65),
        ];
        // Deliberately synthetic: a frontal source is centered, while
        // reflected side/back arrivals have different level and timing.
        for (src, ear, tap, value) in hrir {
            let at = ((src * 2 + ear) * 512 + tap) * 8;
            profile[at..at + 8].copy_from_slice(&value.to_le_bytes());
        }
        let mut h = PreparedHeadphone::new(
            48000,
            SurroundLayout::SevenOne,
            &profile,
            [Band {
                hz: 1000.,
                q: 1.,
                db: 0.,
            }; 10],
            0.,
        )
        .unwrap();
        let direct = impulse(8, 0);
        let mut bounced = direct.clone();
        let mut r = EarlyReflections::new(8).unwrap();
        r.set_enabled(true);
        r.reset();
        r.process(&mut bounced);
        let mut dry = [[0.; 2]; 1200];
        let mut room = [[0.; 2]; 1200];
        assert!(h.process_unclipped(&direct, &mut dry));
        h.reset();
        assert!(h.process_unclipped(&bounced, &mut room));
        assert_eq!(&dry[..EARLY], &room[..EARLY]);
        let wet = &room[EARLY..];
        let energy: f32 = wet.iter().map(|[l, r]| l * l + r * r).sum();
        let difference: f32 = wet.iter().map(|[l, r]| (l - r) * (l - r)).sum();
        let collapsed: f32 = wet.iter().map(|[l, r]| (l + r) * (l + r) * 0.5).sum();
        let dry_energy: f32 = dry.iter().map(|[l, r]| l * l + r * r).sum();
        let reflected_share = energy / dry_energy;
        assert!(
            (0.0005..0.03).contains(&reflected_share),
            "share: {reflected_share}"
        );
        assert!(difference / energy > 0.20);
        eprintln!("synthetic HRTF: reflected/dry energy {reflected_share:.5}, interaural difference energy / reflected energy {:.5}", difference/energy);
        // Equal-energy control: collapse both ears to the same waveform
        // then rescale with one scalar; it necessarily has zero difference.
        let gain = (energy / collapsed).sqrt();
        let control_energy: f32 = wet
            .iter()
            .map(|[l, r]| {
                let mono = (l + r) * 0.5 * gain;
                2. * mono * mono
            })
            .sum();
        assert!((control_energy / energy - 1.).abs() < 1e-5);
    }

    #[test]
    fn transitions_are_block_invariant_and_off_is_bit_exact() {
        let mut a = EarlyReflections::new(8).unwrap();
        let mut b = EarlyReflections::new(8).unwrap();
        let input: Vec<_> = (0..4003 * 8)
            .map(|i| (i as f32 * 0.131).sin() * 0.06)
            .collect();
        for enabled in [true, false, true, false] {
            a.set_enabled(enabled);
            b.set_enabled(enabled);
            let mut together = input.clone();
            let mut split = input.clone();
            assert!(a.process(&mut together));
            for chunk in split.chunks_mut(97 * 8) {
                assert!(b.process(chunk));
            }
            assert_eq!(split, together);
            if !enabled {
                assert_eq!(split[480 * 8..], input[480 * 8..]);
            }
        }
    }
}
