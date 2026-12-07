//! Experimental mono-reference adaptive echo subtraction.
//! A host must align the render reference with the microphone, handle clock
//! drift, detect double-talk and decide when adaptation is allowed. This is
//! not yet an installed capture APO or a production AEC implementation.

pub struct EchoCanceller {
    weights: Box<[f32]>,
    history: Box<[f32]>,
    cursor: usize,
    energy: f32,
}

impl EchoCanceller {
    pub fn new(taps: usize) -> Option<Self> {
        if !(16..=8192).contains(&taps) {
            return None;
        }
        let mut weights = Vec::new();
        let mut history = Vec::new();
        weights.try_reserve_exact(taps).ok()?;
        history.try_reserve_exact(taps).ok()?;
        weights.resize(taps, 0.0);
        history.resize(taps, 0.0);
        Some(Self {
            weights: weights.into_boxed_slice(),
            history: history.into_boxed_slice(),
            cursor: 0,
            energy: 0.0,
        })
    }

    pub fn reset(&mut self) {
        self.weights.fill(0.0);
        self.history.fill(0.0);
        self.cursor = 0;
        self.energy = 0.0;
    }

    /// Aligned normalized float PCM; no allocation or lookahead. Adapt only
    /// when the host establishes far-end activity without near-end speech.
    /// A disconnected reference should be bypassed/reset by the host.
    pub fn process(
        &mut self,
        reference: &[f32],
        microphone: &[f32],
        output: &mut [f32],
        adapt: bool,
    ) -> bool {
        if reference.len() != microphone.len() || reference.len() != output.len() {
            return false;
        }
        for ((&r, &m), out) in reference.iter().zip(microphone).zip(output) {
            let r = if r.is_finite() {
                r.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let m = if m.is_finite() {
                m.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let old = self.history[self.cursor];
            self.history[self.cursor] = r;
            self.energy = (self.energy + r * r - old * old).max(0.0);
            let (newest, oldest) = self.history.split_at(self.cursor + 1);
            let ordered = newest.iter().rev().chain(oldest.iter().rev());
            let estimate = self
                .weights
                .iter()
                .zip(ordered.clone())
                .map(|(&w, &x)| w * x)
                .sum::<f32>();
            let error = m - estimate;
            if adapt && self.energy > 0.0001 && error.is_finite() {
                let step = (0.25 * error / (self.energy + 0.001)).clamp(-1.0, 1.0);
                for (w, &x) in self.weights.iter_mut().zip(ordered) {
                    *w = (*w + step * x).clamp(-2.0, 2.0);
                }
            }
            *out = if error.is_finite() {
                error.clamp(-1.0, 1.0)
            } else {
                m
            };
            self.cursor += 1;
            if self.cursor == self.history.len() {
                self.cursor = 0;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_delayed_echo_and_preserves_near_end_with_frozen_adaptation() {
        let n = 16000;
        let mut state = 1_u32;
        let reference: Vec<f32> = (0..n)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                ((state >> 8) as f32 / 16777216.0 - 0.5) * 0.5
            })
            .collect();
        let echo: Vec<f32> = (0..n)
            .map(|i| {
                if i >= 23 {
                    reference[i - 23] * 0.6
                } else {
                    0.0
                }
            })
            .collect();
        let mut aec = EchoCanceller::new(64).unwrap();
        let mut output = vec![0.0; n];
        let split = 12000;
        assert!(aec.process(
            &reference[..split],
            &echo[..split],
            &mut output[..split],
            true
        ));
        let residual: f32 = output[split - 1000..split].iter().map(|x| x * x).sum();
        let original: f32 = echo[split - 1000..split].iter().map(|x| x * x).sum();
        assert!(residual < original * 0.01);
        let voice = 0.08;
        let mic: Vec<f32> = echo[split..].iter().map(|x| x + voice).collect();
        assert!(aec.process(&reference[split..], &mic, &mut output[split..], false));
        let error: f32 = output[split..].iter().map(|x| (x - voice).abs()).sum();
        assert!(error / ((n - split) as f32) < 0.005);
        aec.reset();
        assert!(!aec.process(&[0.0], &[], &mut [0.0], true));
        assert!(EchoCanceller::new(0).is_none());
    }
}
