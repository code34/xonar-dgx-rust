//! Safe, hardware-independent DSP primitives.
#![forbid(unsafe_code)]

pub mod adaptive_expansion;
pub mod aec;
pub mod binaural;
pub mod early_reflections;
pub mod eq;
pub mod pipeline;
pub mod prepared;
pub mod room;
pub mod speaker_shifter;
pub mod true_peak;

/// Apply linear gain. Clipping policy is intentionally left to the caller.
pub fn apply_gain(samples: &mut [f32], gain: f32) {
    for sample in samples {
        *sample *= gain;
    }
}

pub fn db_to_gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_gain_to_all_samples() {
        let mut data = [0.25, -0.5, 1.0];
        apply_gain(&mut data, 2.0);
        assert_eq!(data, [0.5, -1.0, 2.0]);
    }

    #[test]
    fn zero_db_is_unity() {
        assert!((db_to_gain(0.0) - 1.0).abs() < f32::EPSILON);
    }
}

/// Fixed headroom in dB, calculated outside the audio callback.
/// This is not a limiter: transient peaks may still exceed full scale.
#[derive(Clone, Copy, Debug)]
pub struct OutputStage {
    gain: f64,
}

impl OutputStage {
    pub fn new(headroom_db: f32) -> Option<Self> {
        if !(0.0..=120.0).contains(&headroom_db) {
            return None;
        }
        Some(Self {
            gain: 10.0_f64.powf(-f64::from(headroom_db) / 20.0),
        })
    }

    /// Intermediate floating-point gain: preserve finite peaks above full scale
    /// until the final linked protection stage. No additional quantization.
    pub(crate) fn process_unclipped(&self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            for sample in frame {
                let x = f64::from(*sample) * self.gain;
                *sample = if x.is_finite() {
                    x.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32
                } else {
                    0.0
                };
            }
        }
    }

    /// Apply fixed attenuation and report samples exceeding full scale.
    /// Final hard clipping is an emergency guard, not normal operation.
    pub fn process(&self, frames: &mut [[f32; 2]]) -> usize {
        let mut clipped = 0;
        for frame in frames {
            for sample in frame {
                let x = f64::from(*sample) * self.gain;
                if !x.is_finite() {
                    *sample = 0.0;
                    clipped += 1;
                } else {
                    if x.abs() > 1.0 {
                        clipped += 1;
                    }
                    *sample = x.clamp(-1.0, 1.0) as f32;
                }
            }
        }
        clipped
    }
}

#[cfg(test)]
mod output_tests {
    use super::*;

    #[test]
    fn intermediate_stage_preserves_overrange_waveform() {
        let mut frames = [[1.25, -2.0], [0.125, -0.5]];
        let original = frames;
        OutputStage::new(0.0)
            .unwrap()
            .process_unclipped(&mut frames);
        assert_eq!(frames, original);
    }

    #[test]
    fn unity_preserves_valid_pcm() {
        let mut frames = [[0.25, -0.75], [1.0, -1.0]];
        let original = frames;
        assert_eq!(OutputStage::new(0.0).unwrap().process(&mut frames), 0);
        assert_eq!(frames, original);
    }

    #[test]
    fn attenuation_preserves_waveform() {
        let mut frames = [[2.0, -1.0]];
        assert_eq!(OutputStage::new(20.0).unwrap().process(&mut frames), 0);
        assert!((frames[0][0] - 0.2).abs() < 1e-6);
        assert!((frames[0][1] + 0.1).abs() < 1e-6);
    }

    #[test]
    fn reports_overload_and_invalid_samples() {
        let mut frames = [[2.0, -2.0], [f32::NAN, f32::INFINITY]];
        assert_eq!(OutputStage::new(0.0).unwrap().process(&mut frames), 4);
        assert_eq!(frames, [[1.0, -1.0], [0.0, 0.0]]);
        assert!(OutputStage::new(f32::NAN).is_none());
    }
}

pub mod headphone_eq;
