//! Direct causal FIR convolution with externally prepared HRTF coefficients.
//! Channel order: FL, FR, FC, LFE, BL, BR, SL, SR (Windows 7.1 surround).
pub struct Binaural<const TAPS: usize> {
    kernels: Box<[[[f64; TAPS]; 2]; 8]>,
    history: Box<[[f64; TAPS]; 8]>,
    cursor: usize,
    channels: usize,
}

impl<const TAPS: usize> Binaural<TAPS> {
    /// Prepare outside the audio callback. Coefficients must match the sample rate.
    pub fn new(kernels: [[[f64; TAPS]; 2]; 8], channels: usize) -> Option<Self> {
        Self::from_channels(kernels.into_iter(), channels)
    }

    /// Build one channel at a time directly into heap-backed storage. The
    /// preparation path never materializes the complete coefficient/history
    /// arrays on an audio-engine thread's stack.
    pub(crate) fn from_channels(
        kernels: impl IntoIterator<Item = [[f64; TAPS]; 2]>,
        channels: usize,
    ) -> Option<Self> {
        if TAPS == 0 || TAPS > 512 || !matches!(channels, 6 | 8) {
            return None;
        }
        let mut stored = Vec::new();
        stored.try_reserve_exact(8).ok()?;
        for channel in kernels {
            if stored.len() == 8
                || channel.iter().flatten().any(|x| !x.is_finite() || x.abs() > 8.0)
            {
                return None;
            }
            stored.push(channel);
        }
        let kernels: Box<[[[f64; TAPS]; 2]; 8]> = stored.into_boxed_slice().try_into().ok()?;
        let mut history = Vec::new();
        history.try_reserve_exact(8).ok()?;
        for _ in 0..8 {
            history.push([0.0; TAPS]);
        }
        let history: Box<[[f64; TAPS]; 8]> = history.into_boxed_slice().try_into().ok()?;
        Some(Self { kernels, history, cursor: 0, channels })
    }

    /// Conservative peak bound for unit-amplitude inputs on every active channel.
    /// Use a single shared attenuation for both ears to preserve spatial cues.
    pub fn peak_bound(&self) -> f64 {
        let mut bounds = [0.0_f64; 2];
        for channel in self.kernels.iter().take(self.channels) {
            for (bound, kernel) in bounds.iter_mut().zip(channel) {
                *bound += kernel.iter().map(|x| x.abs()).sum::<f64>();
            }
        }
        bounds[0].max(bounds[1])
    }

    /// Apply a common conservative gain before playback. Call before streaming.
    /// Never boost quiet kernels or independently normalize the two ears.
    pub fn reserve_headroom(&mut self, peak: f64) -> Option<f64> {
        if !(0.0..=1.0).contains(&peak) || peak == 0.0 {
            return None;
        }
        let bound = self.peak_bound();
        let gain = if bound > peak { peak / bound } else { 1.0 };
        for channel in self.kernels.iter_mut() {
            for ear in channel {
                for tap in ear {
                    *tap *= gain;
                }
            }
        }
        Some(gain)
    }

    /// Input uses canonical channel order; unused channels are ignored.
    /// No heap allocation, lookahead, or block accumulation.
    pub fn process(&mut self, input: &[[f32; 8]], output: &mut [[f32; 2]]) -> bool {
        if input.len() != output.len() {
            return false;
        }
        for (frame, stereo) in input.iter().zip(output) {
            self.process_frame(frame, stereo);
        }
        true
    }

    pub fn reset(&mut self) {
        self.history.fill([0.0; TAPS]);
        self.cursor = 0;
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Native interleaved PCM; 5.1 does not require padding to eight channels.
    /// Invalid lengths leave both the output and filter history untouched.
    pub fn process_interleaved(&mut self, input: &[f32], output: &mut [[f32; 2]]) -> bool {
        if output.len().checked_mul(self.channels) != Some(input.len()) {
            return false;
        }
        for (frame, stereo) in input.chunks_exact(self.channels).zip(output) {
            self.process_frame(frame, stereo);
        }
        true
    }

    fn process_frame(&mut self, frame: &[f32], stereo: &mut [f32; 2]) {
        let mut sum = [0.0_f64; 2];
        for (ch, sample) in frame.iter().take(self.channels).enumerate() {
            self.history[ch][self.cursor] = if sample.is_finite() {
                f64::from(*sample)
            } else {
                0.0
            };
            let mut index = self.cursor;
            for tap in 0..TAPS {
                let x = self.history[ch][index];
                for (ear, acc) in sum.iter_mut().enumerate() {
                    *acc += x * self.kernels[ch][ear][tap];
                }
                index = if index == 0 { TAPS - 1 } else { index - 1 };
            }
        }
        for (sample, value) in stereo.iter_mut().zip(sum) {
            *sample = value.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32;
        }
        self.cursor = (self.cursor + 1) % TAPS;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulse_preserves_interaural_delay_across_blocks() {
        let mut kernels = [[[0.0; 4]; 2]; 8];
        kernels[0][0][0] = 1.0;
        kernels[0][1][2] = 0.5;
        let mut dsp = Binaural::new(kernels, 8).unwrap();
        let mut input = [[0.0; 8]; 3];
        input[0][0] = 1.0;
        let mut output = [[0.0; 2]; 3];
        assert!(dsp.process(&input[..1], &mut output[..1]));
        assert!(dsp.process(&input[1..], &mut output[1..]));
        assert_eq!(output, [[1.0, 0.0], [0.0, 0.0], [0.0, 0.5]]);
    }

    #[test]
    fn peak_bound_preserves_interaural_balance() {
        let mut kernels = [[[0.0; 2]; 2]; 8];
        kernels[0][0] = [1.0, -0.5];
        kernels[0][1] = [0.25, 0.25];
        let dsp = Binaural::new(kernels, 6).unwrap();
        assert_eq!(dsp.peak_bound(), 1.5);
    }

    #[test]
    fn headroom_preserves_ear_ratio() {
        let mut kernels = [[[0.0; 1]; 2]; 8];
        kernels[0] = [[2.0], [1.0]];
        let mut dsp = Binaural::new(kernels, 6).unwrap();
        assert_eq!(dsp.reserve_headroom(0.5), Some(0.25));
        let mut input = [[0.0; 8]];
        input[0][0] = 1.0;
        let mut output = [[0.0; 2]];
        assert!(dsp.process(&input, &mut output));
        assert_eq!(output, [[0.5, 0.25]]);
    }

    #[test]
    fn six_channels_ignore_extra_inputs() {
        let kernels = [[[1.0; 1]; 2]; 8];
        let mut dsp = Binaural::new(kernels, 6).unwrap();
        let mut output = [[0.0; 2]];
        assert!(dsp.process(&[[1.0; 8]], &mut output));
        assert_eq!(output, [[6.0; 2]]);
    }
}
