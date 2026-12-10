//! Direct causal FIR convolution with externally prepared HRTF coefficients.
//! Channel order: FL, FR, FC, LFE, BL, BR, SL, SR (Windows 7.1 surround).
// Independent accumulators expose a packed f64 multiply/add loop to LLVM
// without unsafe code, target-specific intrinsics or changing the old engine.
// Both slices have equal lengths. Newest sample is the last history element.
#[inline]
fn dot_reverse(history:&[f64],kernel:&[f64])->f64 {
    debug_assert_eq!(history.len(),kernel.len());
    let (h4,tail)=kernel.as_chunks::<4>();
    let (oldest,bulk)=history.split_at(tail.len());
    let (x4,empty)=bulk.as_chunks::<4>();
    debug_assert!(empty.is_empty());
    let mut acc=[0.0_f64;4];
    for (x,h) in x4.iter().rev().zip(h4) {
        acc[0]+=x[3]*h[0];
        acc[1]+=x[2]*h[1];
        acc[2]+=x[1]*h[2];
        acc[3]+=x[0]*h[3];
    }
    let mut sum=(acc[0]+acc[1])+(acc[2]+acc[3]);
    for (&x,&h) in oldest.iter().rev().zip(tail) {sum+=x*h;}
    sum
}

pub struct Binaural<const TAPS: usize> {
    kernels: Box<[f64]>,
    history: Box<[f64]>,
    cursor: usize,
    channels: usize,
    remaining_signal: [usize; 8],
    active_taps:[usize;16],
}

impl<const TAPS: usize> Binaural<TAPS> {
    /// Prepare outside the audio callback. Coefficients must match the sample rate.
    pub fn new(kernels: [[[f64; TAPS]; 2]; 8], channels: usize) -> Option<Self> {
        Self::from_coefficients(kernels.iter().flatten().flatten().copied(), channels)
    }

    /// Build scalar by scalar in heap storage; no aggregate stack temporary.
    pub(crate) fn from_coefficients(
        coefficients: impl IntoIterator<Item = f64>,
        channels: usize,
    ) -> Option<Self> {
        if TAPS == 0 || TAPS > 1024 || !matches!(channels, 6 | 8) {
            return None;
        }
        let count = 16 * TAPS;
        let mut stored = Vec::new();
        stored.try_reserve_exact(count).ok()?;
        for tap in coefficients {
            if stored.len() == count || !tap.is_finite() || tap.abs() > 8.0 {
                return None;
            }
            stored.push(tap);
        }
        if stored.len() != count {
            return None;
        }
        // Preserve the established <=512-tap execution order. On the
        // extended engine, omit only exactly zero padded tails (including
        // the one-tap LFE path), not quiet measured coefficients.
        let active_taps=core::array::from_fn(|k| if TAPS<=512 {TAPS} else {
            stored[k*TAPS..(k+1)*TAPS].iter().rposition(|v|*v!=0.0).map_or(0,|i|i+1)
        });
        let mut history = Vec::new();
        history.try_reserve_exact(8 * TAPS).ok()?;
        history.resize(8 * TAPS, 0.0);
        Some(Self {
            kernels: stored.into_boxed_slice(),
            history: history.into_boxed_slice(),
            cursor: 0,
            channels,
            remaining_signal: [0; 8],
            active_taps,
        })
    }

    /// Conservative peak bound for unit-amplitude inputs on every active channel.
    /// Use a single shared attenuation for both ears to preserve spatial cues.
    pub fn peak_bound(&self) -> f64 {
        let mut bounds = [0.0_f64; 2];
        for channel in self.kernels.chunks_exact(2 * TAPS).take(self.channels) {
            for (bound, kernel) in bounds.iter_mut().zip(channel.as_chunks::<TAPS>().0) {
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
        for tap in self.kernels.iter_mut() {
            *tap *= gain;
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
        self.history.fill(0.0);
        self.remaining_signal.fill(0);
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
            let value = if sample.is_finite() { f64::from(*sample) } else { 0.0 };
            self.history[ch * TAPS + self.cursor] = value;
            // Skip exactly silent histories only. The last nonzero input
            // remains audible for all TAPS samples, across callback boundaries.
            if value != 0.0 {
                self.remaining_signal[ch] = self.active_taps[ch*2].max(self.active_taps[ch*2+1]);
            } else {
                self.remaining_signal[ch] = self.remaining_signal[ch].saturating_sub(1);
            }
            if self.remaining_signal[ch] == 0 { continue; }
            // Two contiguous spans of the cyclic history, newest first.
            // Retain the original per-ear accumulation order without a wrap
            // branch or coefficient indexing inside the convolution loop.
            let history = &self.history[ch * TAPS..(ch + 1) * TAPS];
            let (newest, oldest) = history.split_at(self.cursor + 1);
            for (ear, acc) in sum.iter_mut().enumerate() {
                let k=ch*2+ear;
                let kernel=&self.kernels[k*TAPS..k*TAPS+self.active_taps[k]];
                if TAPS>512 {
                    let first=kernel.len().min(newest.len());
                    let (h1,h2)=kernel.split_at(first);
                    *acc+=dot_reverse(&newest[newest.len()-first..],h1);
                    *acc+=dot_reverse(&oldest[oldest.len()-h2.len()..],h2);
                } else {
                    for (&x, &h) in newest.iter().rev().chain(oldest.iter().rev()).zip(kernel) {
                        *acc += x * h;
                    }
                }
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
    fn four_lane_reverse_dot_matches_scalar_for_all_remainders() {
        for n in 0..1030 {
            let x:Vec<f64>=(0..n).map(|i|(i as f64*0.137).sin()).collect();
            let h:Vec<f64>=(0..n).map(|i|(i as f64*0.037).cos()*0.02).collect();
            let expected:f64=x.iter().rev().zip(&h).map(|(a,b)|a*b).sum();
            assert!((dot_reverse(&x,&h)-expected).abs()<1e-10);
        }
    }

    #[test]
    fn extended_fir_skips_only_exact_padding_and_retains_delayed_samples() {
        let taps=(0..16*1024).map(|i|if i==600 {0.5} else if i==1024+601 {0.25} else {0.});
        let mut b=Binaural::<1024>::from_coefficients(taps,8).unwrap();
        let mut input=vec![[0.0;8];2100]; input[0][0]=1.;input[1100][0]=0.5;
        let mut out=vec![[0.0;2];2100];
        for (x,y) in input.chunks(97).zip(out.chunks_mut(97)){assert!(b.process(x,y));}
        assert_eq!(out[600],[0.5,0.]);assert_eq!(out[601],[0.,0.25]);
        assert_eq!(out[1700],[0.25,0.]);assert_eq!(out[1701],[0.,0.125]);
        assert_eq!(out.iter().filter(|v|**v!=[0.;2]).count(),4);
    }

    #[test]
    fn ring_matches_direct_convolution_across_wraps() {
        const N: usize = 7;
        for channels in [6, 8] {
            let kernels = core::array::from_fn(|ch| {
                core::array::from_fn(|ear| {
                    core::array::from_fn(|tap| ((ch + 1 + ear + tap) as f64) / 128.0)
                })
            });
            let input: [[f32; 8]; 31] = core::array::from_fn(|i| {
                core::array::from_fn(|ch| (((i * 13 + ch * 7) % 17) as f32 - 8.0) / 16.0)
            });
            let mut dsp = Binaural::<N>::new(kernels, channels).unwrap();
            let mut output = [[0.0; 2]; 31];
            for (frames, stereo) in input.chunks(4).zip(output.chunks_mut(4)) {
                assert!(dsp.process(frames, stereo));
            }
            for (i, stereo) in output.iter().enumerate() {
                for (ear, sample) in stereo.iter().enumerate() {
                    let mut expected = 0.0;
                    for (ch, kernel) in kernels.iter().take(channels).enumerate() {
                        for (tap, &h) in kernel[ear].iter().enumerate() {
                            if i >= tap {
                                expected += f64::from(input[i - tap][ch]) * h;
                            }
                        }
                    }
                    assert_eq!(*sample, expected as f32);
                }
            }
        }
    }

    #[test]
    fn silent_channels_skip_only_after_complete_fir_tail() {
        let mut kernels = [[[0.0; 8]; 2]; 8];
        kernels[0][0][7] = 0.5;
        kernels[7][1][0] = 0.25;
        let mut dsp = Binaural::new(kernels, 8).unwrap();
        let mut input = [[0.0; 8]; 19];
        input[0][0] = 1.0;
        input[9][7] = 1.0;
        input[12][0] = 0.5;
        let mut output = [[0.0; 2]; 19];
        for (i,o) in input.chunks(3).zip(output.chunks_mut(3)) { assert!(dsp.process(i,o)); }
        for (i,frame) in output.iter().enumerate() {
            assert_eq!(frame[0], if i==7 {0.5} else {0.0});
            assert_eq!(frame[1], if i==9 {0.25} else {0.0});
        }
        let mut tail = [[0.0;2];2];
        assert!(dsp.process(&[[0.0;8];2],&mut tail));
        assert_eq!(tail, [[0.25,0.0],[0.0,0.0]]);
        dsp.reset();
        assert_eq!(dsp.remaining_signal,[0;8]);
    }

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
