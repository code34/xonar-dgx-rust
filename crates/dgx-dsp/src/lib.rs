//! Safe, hardware-independent DSP primitives.
#![forbid(unsafe_code)]

pub mod eq;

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
