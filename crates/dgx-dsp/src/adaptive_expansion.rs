//! Conservative, content-dependent stereo expansion for a virtual 7.1 graph.
//! Keeps the front pair intact, never synthesizes LFE, never attenuates
//! existing discrete channels. No FFT, lookahead, allocation or extra delay.
const RAMP: u32 = 480;
const DISCRETE_HOLD: u32 = 48000;
// Two-pole Butterworth high-pass, designed once for the 48 kHz APO.
// Its phase response affects only the synthesized channels, never L/R.
struct HighPass {
    b0: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl HighPass {
    fn new(hz: f32) -> Self {
        let w = core::f32::consts::TAU * hz / 48000.0;
        let (sin, cos) = w.sin_cos();
        let a0 = 1.0 + sin * core::f32::consts::FRAC_1_SQRT_2;
        Self {
            b0: (1.0 + cos) / (2.0 * a0),
            a1: -2.0 * cos / a0,
            a2: (2.0 - a0) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = (-2.0 * self.b0 * x - self.a1 * y) + self.z2;
        self.z2 = self.b0 * x - self.a2 * y;
        // Flush inaudible residuals so long silences cannot introduce
        // subnormal processing overhead in the audio callback.
        if self.z1.abs() < 1e-20 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-20 {
            self.z2 = 0.0;
        }
        y
    }
    fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

pub struct AdaptiveExpansion {
    enabled: bool,
    mix: f32,
    remaining: u32,
    mid_energy: f32,
    side_energy: f32,
    discrete_hold: u32,
    reentry: f32,
    center_hp: HighPass,
    surround_hp: HighPass,
    legacy_full_band: bool,
}
impl AdaptiveExpansion {
    pub fn new() -> Self {
        Self {
            enabled: false,
            mix: 0.0,
            remaining: 0,
            mid_energy: 0.0,
            side_energy: 0.0,
            discrete_hold: 0,
            reentry: 1.0,
            center_hp: HighPass::new(95.),
            surround_hp: HighPass::new(155.),
            legacy_full_band: false,
        }
    }
    /// Select the original full-band 0.1.25 expansion before processing.
    pub fn set_legacy_full_band(&mut self, legacy: bool) {
        self.legacy_full_band = legacy;
    }
    pub fn set_enabled(&mut self, enabled: bool) {
        if !self.legacy_full_band && enabled && self.bypass() {
            self.center_hp.clear();
            self.surround_hp.clear();
            self.mid_energy = 0.0;
            self.side_energy = 0.0;
            self.discrete_hold = 0;
            self.reentry = 1.0;
        }
        if enabled != self.enabled {
            self.enabled = enabled;
            self.remaining = RAMP;
        }
    }
    pub fn settled(&self) -> bool {
        self.remaining == 0
    }
    pub fn bypass(&self) -> bool {
        !self.enabled && self.remaining == 0
    }
    pub fn reset(&mut self) {
        self.mix = if self.enabled { 1.0 } else { 0.0 };
        self.remaining = 0;
        self.mid_energy = 0.0;
        self.side_energy = 0.0;
        self.discrete_hold = 0;
        self.reentry = 1.0;
        self.center_hp.clear();
        self.surround_hp.clear();
    }
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> bool {
        if input.len() != output.len() || input.len() % 8 != 0 {
            return false;
        }
        for (src, dst) in input.chunks_exact(8).zip(output.chunks_exact_mut(8)) {
            dst.copy_from_slice(src);
            if self.remaining != 0 {
                let target = if self.enabled { 1.0 } else { 0.0 };
                self.mix += (target - self.mix) / self.remaining as f32;
                self.remaining -= 1;
            }
            // Never upmix over a currently discrete surround signal; retain
            // this decision through short pauses to avoid pumping the stage.
            if src[2..].iter().any(|v| v.is_finite() && v.abs() > 1e-5) {
                self.discrete_hold = DISCRETE_HOLD;
                self.reentry = 0.0;
            } else if self.discrete_hold > 0 {
                self.discrete_hold -= 1;
            } else {
                self.reentry = (self.reentry + 1.0 / 4800.0).min(1.0);
            }
            let l = if src[0].is_finite() {
                src[0].clamp(-8.0, 8.0)
            } else {
                0.0
            };
            let r = if src[1].is_finite() {
                src[1].clamp(-8.0, 8.0)
            } else {
                0.0
            };
            let mid = (l + r) * 0.5;
            let side = (l - r) * 0.5;
            let (mid, side) = if self.legacy_full_band {
                (mid, side)
            } else {
                (self.center_hp.tick(mid), self.surround_hp.tick(side))
            };
            // Relative side energy measures stereo width over ~20ms.
            self.mid_energy += (mid * mid - self.mid_energy) / 960.0;
            self.side_energy += (side * side - self.side_energy) / 960.0;
            if self.discrete_hold != 0 || self.mix == 0.0 {
                continue;
            }
            let width = self.side_energy / (self.mid_energy + self.side_energy + 1e-12);
            let scale = self.mix * self.reentry;
            let ambience = side * scale * (0.2 + 0.6 * width);
            dst[2] += mid * 0.2 * scale;
            dst[4] += ambience * 0.5;
            dst[5] -= ambience * 0.5;
            dst[6] += ambience * 0.32;
            dst[7] -= ambience * 0.32;
        }
        true
    }
}
impl Default for AdaptiveExpansion {
    fn default() -> Self {
        Self::new()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_does_not_spread_and_side_signal_expands() {
        let mut a = AdaptiveExpansion::new();
        a.set_enabled(true);
        a.reset();
        let mono = [0.2, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut out = [0.0; 8];
        assert!(a.process(&mono, &mut out));
        assert_eq!(&out[..2], &mono[..2]);
        assert!(out[2] > 0.0);
        assert!(out[3..].iter().all(|v| *v == 0.0));
        let stereo = [0.2, -0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert!(a.process(&stereo, &mut out));
        assert_eq!(&out[..2], &stereo[..2]);
        for ch in [2, 4, 5, 6, 7] {
            assert!(out[ch].abs() > 1e-4);
        }
        assert_eq!(out[3], 0.0);
    }
    #[test]
    fn synthesized_channels_keep_sub_out_and_preserve_full_band_front() {
        fn ratio(hz: f32, side: bool, split: bool) -> f64 {
            let input: Vec<f32> = (0..24000)
                .flat_map(|i| {
                    let t = 0.2 * (core::f32::consts::TAU * hz * i as f32 / 48000.).sin();
                    [t, if side { -t } else { t }, 0., 0., 0., 0., 0., 0.]
                })
                .collect();
            let mut a = AdaptiveExpansion::new();
            a.set_enabled(true);
            a.reset();
            let mut out = vec![0.0; input.len()];
            if split {
                for (i, o) in input.chunks(97 * 8).zip(out.chunks_mut(97 * 8)) {
                    assert!(a.process(i, o));
                }
            } else {
                assert!(a.process(&input, &mut out));
            }
            for (i, o) in input.chunks_exact(8).zip(out.chunks_exact(8)) {
                assert_eq!(&i[..2], &o[..2]);
                assert_eq!(o[3], 0.);
            }
            let ch = if side { 4 } else { 2 };
            let energy = |buf: &[f32], c: usize| {
                buf[12000 * 8..]
                    .chunks_exact(8)
                    .map(|x| f64::from(x[c]).powi(2))
                    .sum::<f64>()
            };
            (energy(&out, ch) / energy(&input, 0)).sqrt()
        }
        for side in [false, true] {
            let low = ratio(35., side, false);
            let high = ratio(1000., side, false);
            assert!(high > 0.15 && low / high < 0.15, "{low} / {high}");
            assert_eq!(high, ratio(1000., side, true));
        }
    }

    #[test]
    fn legacy_expansion_preserves_full_band_rear_and_discrete_guard() {
        let mut a = AdaptiveExpansion::new();
        a.set_legacy_full_band(true);
        a.set_enabled(true);
        a.reset();
        let mut out = [0.0; 8];
        let stereo = [0.2, -0.2, 0., 0., 0., 0., 0., 0.];
        assert!(a.process(&stereo, &mut out));
        assert_eq!(&out[..2], &stereo[..2]);
        assert!((out[4] - 0.08).abs() < 1e-6);
        assert_eq!(out[3], 0.);
        let discrete = [0.2, -0.2, 0., 0., 0.05, 0., 0., 0.];
        assert!(a.process(&discrete, &mut out));
        assert_eq!(out, discrete);
        for _ in 0..48000 {
            assert!(a.process(&stereo, &mut out));
            assert_eq!(out, stereo);
        }
        // The 0.1.25 f32 ramp accumulates a tiny rounding error.
        // Allow the following frames to reach its exact saturation at unity.
        for _ in 0..4816 {
            assert!(a.process(&stereo, &mut out));
        }
        assert!((out[4] - 0.08).abs() < 1e-6);
    }

    #[test]
    fn discrete_source_remains_exact_and_short_pauses_do_not_upmix() {
        let mut a = AdaptiveExpansion::new();
        a.set_enabled(true);
        a.reset();
        let input = [0.2, -0.4, 0.3, 0.4, 0.6, -0.2, 0.1, -0.1];
        let mut out = [0.0; 8];
        assert!(a.process(&input, &mut out));
        assert_eq!(input, out);
        let pause = [0.2, -0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert!(a.process(&pause, &mut out));
        assert_eq!(pause, out);
    }
    #[test]
    fn ramp_finishes_in_ten_ms_and_disable_is_identity() {
        let mut a = AdaptiveExpansion::new();
        a.set_enabled(true);
        let input = [0.2, -0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0].repeat(480);
        let mut out = vec![0.0; input.len()];
        assert!(a.process(&input, &mut out));
        assert!(a.settled());
        a.set_enabled(false);
        assert!(a.process(&input, &mut out));
        assert!(a.bypass());
        assert!(a.process(&input, &mut out));
        assert_eq!(input, out);
    }
}
