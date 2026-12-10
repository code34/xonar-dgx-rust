//! 4x oversampled peak estimator for telemetry, not a certified BS.1770 meter.
//! A causal 24-tap windowed sinc measures intersample peaks without modifying
//! audio or adding render latency. Persistent history spans callback blocks.
const N: usize = 24;
pub struct TruePeak {
    coefficients: [[f64; N]; 4],
    history: [[f64; 2]; N],
    cursor: usize,
}
impl TruePeak {
    pub fn new() -> Self {
        let coefficients = core::array::from_fn(|phase| {
            let frac = phase as f64 / 4.0;
            let mut taps = core::array::from_fn(|k| {
                let x = k as f64 - 11.0 + frac;
                let sinc = if x.abs() < 1e-12 {
                    1.0
                } else {
                    (core::f64::consts::PI * x).sin() / (core::f64::consts::PI * x)
                };
                let theta = core::f64::consts::TAU * k as f64 / (N - 1) as f64;
                sinc * (0.42 - 0.5 * theta.cos() + 0.08 * (2.0 * theta).cos())
            });
            let sum = taps.iter().sum::<f64>();
            for t in &mut taps {
                *t /= sum;
            }
            taps
        });
        Self {
            coefficients,
            history: [[0.0; 2]; N],
            cursor: 0,
        }
    }
    pub fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.cursor = 0;
    }
    pub fn measure(&mut self, frames: &[[f32; 2]]) -> f32 {
        let mut peak = 0.0_f64;
        for frame in frames {
            self.history[self.cursor] =
                frame.map(|v| if v.is_finite() { f64::from(v) } else { 0.0 });
            for &v in &self.history[self.cursor] {
                peak = peak.max(v.abs());
            }
            // Phase zero is already covered by original sample peaks.
            for phase in &self.coefficients[1..] {
                let mut v = [0.0; 2];
                for (k, &h) in phase.iter().enumerate() {
                    let s = self.history[(self.cursor + N - k) % N];
                    v[0] += h * s[0];
                    v[1] += h * s[1];
                }
                peak = peak.max(v[0].abs()).max(v[1].abs());
            }
            self.cursor = (self.cursor + 1) % N;
        }
        peak.min(f64::from(f32::MAX)) as f32
    }
}
impl Default for TruePeak {
    fn default() -> Self {
        Self::new()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_intersample_peak_on_phase_shifted_sine() {
        let input: Vec<_> = (0..2048)
            .map(|i| {
                let x = (core::f64::consts::FRAC_PI_2 * i as f64 + core::f64::consts::FRAC_PI_4)
                    .sin() as f32;
                [x, -x * 0.5]
            })
            .collect();
        let mut t = TruePeak::new();
        let _ = t.measure(&input[..128]);
        let peak = t.measure(&input[128..]);
        assert!((0.98..1.02).contains(&peak), "{peak}");
        assert!(peak > input.iter().map(|f| f[0].abs()).fold(0.0, f32::max) * 1.3);
    }
    #[test]
    fn independent_of_block_partition_and_silence_reset() {
        let x: Vec<_> = (0..1000)
            .map(|i| [(i as f32 * 0.19).sin() * 0.4, (i as f32 * 0.91).cos() * 0.7])
            .collect();
        let mut a = TruePeak::new();
        let mut b = TruePeak::new();
        let p = a.measure(&x);
        let q = x.chunks(37).map(|c| b.measure(c)).fold(0.0, f32::max);
        assert_eq!(p, q);
        b.reset();
        assert_eq!(b.measure(&[[0.0; 2]; 24]), 0.0);
    }
}
