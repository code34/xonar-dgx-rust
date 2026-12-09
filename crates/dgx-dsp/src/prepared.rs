//! Prepared DSP context: allocation is confined to setup, not processing.
use crate::{
    binaural::Binaural,
    eq::{Band, StereoEq},
    pipeline::{HeadphonePipeline, SurroundLayout},
    OutputStage,
};

pub const PROFILE_BYTES: usize = 8 * 2 * 512 * 8;
pub const PROFILE_BYTES_96: usize = 8 * 2 * 1024 * 8;
pub const fn profile_bytes(rate:u32)->usize {match rate {48000=>PROFILE_BYTES,96000=>PROFILE_BYTES_96,_=>0}}

enum Engine {
    Short(Box<HeadphonePipeline<128>>),
    Medium(Box<HeadphonePipeline<256>>),
    Long(Box<HeadphonePipeline<512>>),
    Extended(Box<HeadphonePipeline<1024>>),
}

pub struct PreparedHeadphone {
    layout: SurroundLayout,
    engine: Engine,
    front_reference_gain: f32,
}

impl PreparedHeadphone {
    /// Accept rate-matched 48 or 96 kHz profile formats.
    /// Zero-padding may be removed, but no nonzero coefficient is truncated.
    pub fn new(
        rate: u32,
        layout: SurroundLayout,
        profile: &[u8],
        bands: [Band; 10],
        output_headroom_db: f32,
    ) -> Option<Self> {
        let bytes=profile_bytes(rate);
        if bytes==0 || profile.len()!=bytes {
            return None;
        }
        let stride=bytes/128;
        let mut last_nonzero = 0;
        for (i, bytes) in profile.as_chunks::<8>().0.iter().enumerate() {
            let tap = f64::from_le_bytes(*bytes);
            if !tap.is_finite() || tap.abs() > 8.0 {
                return None;
            }
            if tap != 0.0 {
                last_nonzero = last_nonzero.max(i % stride + 1);
            }
        }
        if last_nonzero == 0 {
            return None;
        }
        let eq = StereoEq::new(rate as f32, bands)?;
        let output = OutputStage::new(output_headroom_db)?;
        let (engine, normalization) = match last_nonzero {
            1..=128 => {
                let (dsp, gain) = prepare::<128>(profile, stride, layout, eq, output)?;
                (Engine::Short(Box::new(dsp)), gain)
            }
            129..=256 => {
                let (dsp, gain) = prepare::<256>(profile, stride, layout, eq, output)?;
                (Engine::Medium(Box::new(dsp)), gain)
            }
            257..=512 => {
                let (dsp, gain) = prepare::<512>(profile, stride, layout, eq, output)?;
                (Engine::Long(Box::new(dsp)), gain)
            }
            _ => {
                let (dsp,gain)=prepare::<1024>(profile,stride,layout,eq,output)?;
                (Engine::Extended(Box::new(dsp)),gain)
            }
        };
        // Frontal L/R independent pink-weighted excitation, compared with
        // unity stereo. Fixed reference, never a content-dependent AGC.
        let coefficients = profile.as_chunks::<8>().0;
        let mut energy = 0.0_f64;
        for bin in 0..96 {
            let hz = 100.0 * 100.0_f64.powf(f64::from(bin) / 95.0);
            let omega = 2.0 * core::f64::consts::PI * hz / rate as f64;
            for kernel in 0..4 {
                let mut re = 0.0;
                let mut im = 0.0;
                for tap in 0..last_nonzero {
                    let h = f64::from_le_bytes(coefficients[kernel * stride + tap]);
                    let (s, c) = (omega * tap as f64).sin_cos();
                    re += h * c;
                    im += h * s;
                }
                energy += re * re + im * im;
            }
        }
        let rms = (energy / 192.0).sqrt() * normalization;
        let front_bound = frontal_pair_bound(coefficients, stride, last_nonzero) * normalization;
        let front_reference_gain = if rms > 1e-8 && front_bound > 1e-8 {
            // Match the average frontal energy to the dry reference.
            // Retain a generous +6 dB peak allowance above the previous
            // coherent-sine bound; final output protection owns peaks.
            // This is a fixed calibration, never content-dependent AGC.
            (1.0 / rms).min(1.9 / front_bound).clamp(0.25, 64.0) as f32
        } else {
            1.0
        };
        Some(Self {
            layout,
            engine,
            front_reference_gain,
        })
    }

    /// Fixed reference recovery, calculated off the audio thread.
    pub fn front_reference_gain(&self) -> f32 {
        self.front_reference_gain
    }

    pub fn reset(&mut self) {
        match &mut self.engine {
            Engine::Short(dsp) => dsp.reset(),
            Engine::Medium(dsp) => dsp.reset(),
            Engine::Long(dsp) => dsp.reset(),
            Engine::Extended(dsp)=>dsp.reset(),
        }
    }

    pub fn taps(&self) -> usize {
        match &self.engine {
            Engine::Short(_) => 128,
            Engine::Medium(_) => 256,
            Engine::Long(_) => 512,
            Engine::Extended(_)=>1024,
        }
    }

    pub fn channels(&self) -> usize {
        self.layout.channels()
    }

    pub fn process_unclipped(&mut self, input: &[f32], output: &mut [[f32; 2]]) -> bool {
        match &mut self.engine {
            Engine::Short(dsp) => dsp.process_interleaved_unclipped(self.layout, input, output),
            Engine::Medium(dsp) => dsp.process_interleaved_unclipped(self.layout, input, output),
            Engine::Long(dsp) => dsp.process_interleaved_unclipped(self.layout, input, output),
            Engine::Extended(dsp)=>dsp.process_interleaved_unclipped(self.layout,input,output),
        }
    }

    pub fn process(&mut self, input: &[f32], output: &mut [[f32; 2]]) -> Option<usize> {
        match &mut self.engine {
            Engine::Short(dsp) => dsp.process_interleaved(self.layout, input, output),
            Engine::Medium(dsp) => dsp.process_interleaved(self.layout, input, output),
            Engine::Long(dsp) => dsp.process_interleaved(self.layout, input, output),
            Engine::Extended(dsp)=>dsp.process_interleaved(self.layout,input,output),
        }
    }
}

// Upper bound on |H_FL,ear| + |H_FR,ear| across 0..Nyquist.
// Remove each FIR's peak-tap delay when bounding its magnitude slope:
// |d|H|/dω| <= sum |h[n]| |n-center|. A nearest-grid-point correction
// bounds inter-bin maxima. This is a sinusoidal bound, NOT an
// arbitrary-waveform or true-peak guarantee. Only at graph preparation.
fn frontal_pair_bound(source: &[[u8; 8]], stride:usize, taps: usize) -> f64 {
    const GRID: usize = 1024;
    let slopes: [f64; 4] = core::array::from_fn(|kernel| {
        let h = &source[kernel * stride..kernel * stride + taps];
        let center = h
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                f64::from_le_bytes(**a)
                    .abs()
                    .total_cmp(&f64::from_le_bytes(**b).abs())
            })
            .map_or(0, |(i, _)| i);
        h.iter()
            .enumerate()
            .map(|(i, value)| f64::from_le_bytes(*value).abs() * i.abs_diff(center) as f64)
            .sum()
    });
    let mut peaks = [0.0_f64; 2];
    for bin in 0..=GRID {
        let omega = core::f64::consts::PI * bin as f64 / GRID as f64;
        let (step_s, step_c) = omega.sin_cos();
        let mut ear = [0.0; 2];
        for kernel in 0..4 {
            let mut re = 0.0;
            let mut im = 0.0;
            let (mut s, mut c) = (0.0, 1.0);
            for bytes in &source[kernel * stride..kernel * stride + taps] {
                let h = f64::from_le_bytes(*bytes);
                re += h * c;
                im += h * s;
                (s, c) = (s * step_c + c * step_s, c * step_c - s * step_s);
            }
            ear[kernel % 2] += re.hypot(im);
        }
        for (peak, response) in peaks.iter_mut().zip(ear) {
            *peak = peak.max(response);
        }
    }
    let margin = core::f64::consts::PI / (2.0 * GRID as f64);
    (peaks[0] + (slopes[0] + slopes[2]) * margin).max(peaks[1] + (slopes[1] + slopes[3]) * margin)
        + 1e-10
}

fn prepare<const TAPS: usize>(
    source: &[u8],
    stride: usize,
    layout: SurroundLayout,
    eq: StereoEq,
    output: OutputStage,
) -> Option<(HeadphonePipeline<TAPS>, f64)> {
    let coefficients = source.as_chunks::<8>().0;
    let kernels = (0..16).flat_map(|ear| {
        (0..TAPS).map(move |tap| f64::from_le_bytes(coefficients[ear * stride + tap]))
    });
    let mut binaural = Binaural::<TAPS>::from_coefficients(kernels, layout.channels())?;
    let normalization = binaural.reserve_headroom(0.95)?;
    Some((HeadphonePipeline::new(binaural, eq, output), normalization))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: Band = Band {
        hz: 1000.0,
        q: 1.0,
        db: 0.0,
    };

    #[test]
    fn front_reference_matches_average_frontal_energy() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for kernel in [0, 3] {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        let dsp =
            PreparedHeadphone::new(48000, SurroundLayout::SevenOne, &profile, [FLAT; 10], 0.0)
                .unwrap();
        assert!((dsp.front_reference_gain() - 2.0).abs() < 1e-6);
    }

    #[test]
    fn frontal_frequency_bound_covers_interbin_maxima() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for (tap, value) in [(0, 0.3_f64), (73, -0.5), (179, 0.2)] {
            profile[tap * 8..(tap + 1) * 8].copy_from_slice(&value.to_le_bytes());
        }
        let source = profile.as_chunks::<8>().0;
        let bound = frontal_pair_bound(source, 512, 256);
        for bin in 0..=8192 {
            let w = core::f64::consts::PI * f64::from(bin) / 8192.0;
            let re = 0.3 - 0.5 * (w * 73.0).cos() + 0.2 * (w * 179.0).cos();
            let im = -0.5 * (w * 73.0).sin() + 0.2 * (w * 179.0).sin();
            assert!(re.hypot(im) <= bound);
        }
    }

    #[test]
    fn padding_removed_without_removing_delayed_signal() {
        for (delay, taps) in [(0, 128), (200, 256), (511, 512)] {
            let mut profile = vec![0_u8; PROFILE_BYTES];
            profile[delay * 8..(delay + 1) * 8].copy_from_slice(&0.5_f64.to_le_bytes());
            let mut dsp =
                PreparedHeadphone::new(48000, SurroundLayout::SevenOne, &profile, [FLAT; 10], 0.0)
                    .unwrap();
            assert_eq!(dsp.taps(), taps);
            let mut input = vec![0.0; 512 * 8];
            input[0] = 1.0;
            let mut output = [[0.0; 2]; 512];
            assert_eq!(dsp.process(&input, &mut output), Some(0));
            assert_eq!(output[delay], [0.5, 0.0]);
            assert_eq!(output.iter().map(|frame| frame[0]).sum::<f32>(), 0.5);
        }
    }

    #[test]
    fn prepares_full_length_profile_on_small_stack() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        profile[511 * 8..512 * 8].copy_from_slice(&0.5_f64.to_le_bytes());
        std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || {
                let mut dsp = PreparedHeadphone::new(
                    48000,
                    SurroundLayout::SevenOne,
                    &profile,
                    [FLAT; 10],
                    0.0,
                )
                .unwrap();
                assert_eq!(dsp.taps(), 512);
                let mut input = vec![0.0; 512 * 8];
                input[0] = 1.0;
                let mut output = vec![[0.0; 2]; 512];
                assert_eq!(dsp.process(&input, &mut output), Some(0));
                assert_eq!(output[511], [0.5, 0.0]);
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn rejects_wrong_rate_or_empty_profile() {
        let profile = vec![0_u8; PROFILE_BYTES];
        assert!(
            PreparedHeadphone::new(44100, SurroundLayout::SevenOne, &profile, [FLAT; 10], 0.0)
                .is_none()
        );
        assert!(
            PreparedHeadphone::new(48000, SurroundLayout::SevenOne, &profile, [FLAT; 10], 0.0)
                .is_none()
        );
    }
}
