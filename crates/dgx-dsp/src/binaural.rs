//! Direct causal FIR convolution with externally prepared HRTF coefficients.
//! Channel order: FL, FR, FC, LFE, BL, BR, SL, SR (Windows 7.1 surround).
pub struct Binaural<const TAPS: usize> {
    kernels: [[[f64; TAPS]; 2]; 8],
    history: [[f64; TAPS]; 8],
    cursor: usize,
    channels: usize,
}

impl<const TAPS: usize> Binaural<TAPS> {
    /// Prepare outside the audio callback. Coefficients must match the sample rate.
    pub fn new(kernels: [[[f64; TAPS]; 2]; 8], channels: usize) -> Option<Self> {
        if TAPS == 0
            || TAPS > 512
            || !matches!(channels, 6 | 8)
            || kernels
                .iter()
                .flatten()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() > 8.0)
        {
            return None;
        }
        Some(Self {
            kernels,
            history: [[0.0; TAPS]; 8],
            cursor: 0,
            channels,
        })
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
        for channel in &mut self.kernels {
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
            // The ring has two contiguous spans in newest-to-oldest order.
            // Split once per channel instead of branching at every FIR tap.
            let (newest, oldest) = self.history[ch].split_at(self.cursor + 1);
            let (left_new, left_old) = self.kernels[ch][0].split_at(newest.len());
            let (right_new, right_old) = self.kernels[ch][1].split_at(newest.len());
            accumulate(&mut sum, newest, left_new, right_new);
            accumulate(&mut sum, oldest, left_old, right_old);
        }
        for (sample, value) in stereo.iter_mut().zip(sum) {
            *sample = value.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32;
        }
        self.cursor = (self.cursor + 1) % TAPS;
    }
}


// Preserve the original accumulation order for each ear, including across
// the wrap point. No allocation, extra audio block or change to HRTF taps.
#[inline]
fn accumulate(sum: &mut [f64; 2], history: &[f64], left: &[f64], right: &[f64]) {
    for ((x, l), r) in history.iter().rev().zip(left).zip(right) {
        sum[0] += x * l;
        sum[1] += x * r;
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
    fn compare_reference<const N: usize>(channels: usize) {
        let kernels = core::array::from_fn(|ch| {
            core::array::from_fn(|ear| {
                core::array::from_fn(|tap| {
                    ((ch * 13 + ear * 7 + tap * 3) as f64 % 17.0 - 8.0) / 64.0
                })
            })
        });
        let mut dsp = Binaural::<N>::new(kernels, channels).unwrap();
        let frames = N * 3 + 7;
        let mut input = vec![0.0_f32; frames * channels];
        for (i, sample) in input.iter_mut().enumerate() {
            *sample = ((i * 19 % 31) as f32 - 15.0) / 32.0;
        }
        input[channels] = f32::NAN;
        let mut expected = vec![[0.0_f32; 2]; frames];
        for (i, frame) in expected.iter_mut().enumerate() {
            let mut sums = [0.0_f64; 2];
            for (ch, kernel) in kernels.iter().take(channels).enumerate() {
                for tap in 0..N {
                    let x = if tap <= i {
                        let sample = input[(i - tap) * channels + ch];
                        if sample.is_finite() {
                            f64::from(sample)
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };
                    sums[0] += x * kernel[0][tap];
                    sums[1] += x * kernel[1][tap];
                }
            }
            *frame = sums.map(|x| x as f32);
        }
        let mut actual = vec![[0.0_f32; 2]; frames];
        for (i, block) in actual.chunks_mut(7).enumerate() {
            let start = i * 7 * channels;
            let end = start + block.len() * channels;
            assert!(dsp.process_interleaved(&input[start..end], block));
        }
        assert_eq!(actual, expected);
        dsp.reset();
        assert!(dsp.process_interleaved(&input, &mut actual));
        assert_eq!(actual, expected);
    }

    #[test]
    fn ring_split_matches_direct_convolution_across_blocks_and_reset() {
        for channels in [6, 8] {
            compare_reference::<1>(channels);
            compare_reference::<7>(channels);
            compare_reference::<128>(channels);
            compare_reference::<256>(channels);
            compare_reference::<512>(channels);
        }
    }
}
