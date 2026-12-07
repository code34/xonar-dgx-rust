//! Prepared DSP context: allocation is confined to setup, not processing.
use crate::{
    binaural::Binaural,
    eq::{Band, StereoEq},
    pipeline::{HeadphonePipeline, SurroundLayout},
    OutputStage,
};

pub const PROFILE_BYTES: usize = 8 * 2 * 512 * 8;

enum Engine {
    Short(Box<HeadphonePipeline<128>>),
    Medium(Box<HeadphonePipeline<256>>),
    Long(Box<HeadphonePipeline<512>>),
}

pub struct PreparedHeadphone {
    layout: SurroundLayout,
    engine: Engine,
    front_reference_gain: f32,
}

impl PreparedHeadphone {
    /// Accept only the measured 48 kHz profile format.
    /// Zero-padding may be removed, but no nonzero coefficient is truncated.
    pub fn new(
        rate: u32,
        layout: SurroundLayout,
        profile: &[u8],
        bands: [Band; 10],
        output_headroom_db: f32,
    ) -> Option<Self> {
        if rate != 48000 || profile.len() != PROFILE_BYTES {
            return None;
        }
        let mut last_nonzero = 0;
        for (i, bytes) in profile.as_chunks::<8>().0.iter().enumerate() {
            let tap = f64::from_le_bytes(*bytes);
            if !tap.is_finite() || tap.abs() > 8.0 {
                return None;
            }
            if tap != 0.0 {
                last_nonzero = last_nonzero.max(i % 512 + 1);
            }
        }
        if last_nonzero == 0 {
            return None;
        }
        let eq = StereoEq::new(48000.0, bands)?;
        let output = OutputStage::new(output_headroom_db)?;
        let (engine, normalization) = match last_nonzero {
            1..=128 => {
                let (dsp, gain) = prepare::<128>(profile, layout, eq, output)?;
                (Engine::Short(Box::new(dsp)), gain)
            }
            129..=256 => {
                let (dsp, gain) = prepare::<256>(profile, layout, eq, output)?;
                (Engine::Medium(Box::new(dsp)), gain)
            }
            _ => {
                let (dsp, gain) = prepare::<512>(profile, layout, eq, output)?;
                (Engine::Long(Box::new(dsp)), gain)
            }
        };
        // Frontal L/R independent pink-weighted excitation, compared with
        // unity stereo. Fixed reference, never a content-dependent AGC.
        let coefficients = profile.as_chunks::<8>().0;
        let mut energy = 0.0_f64;
        for bin in 0..96 {
            let hz = 100.0 * 100.0_f64.powf(f64::from(bin) / 95.0);
            let omega = 2.0 * core::f64::consts::PI * hz / 48000.0;
            for kernel in 0..4 {
                let mut re = 0.0;
                let mut im = 0.0;
                for tap in 0..last_nonzero {
                    let h = f64::from_le_bytes(coefficients[kernel * 512 + tap]);
                    let (s, c) = (omega * tap as f64).sin_cos();
                    re += h * c;
                    im += h * s;
                }
                energy += re * re + im * im;
            }
        }
        let rms = (energy / 192.0).sqrt() * normalization;
        let front_reference_gain = if rms > 1e-8 {
            (1.0 / rms).clamp(1.0, 4.0) as f32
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
        }
    }

    pub fn taps(&self) -> usize {
        match &self.engine {
            Engine::Short(_) => 128,
            Engine::Medium(_) => 256,
            Engine::Long(_) => 512,
        }
    }

    pub fn channels(&self) -> usize {
        self.layout.channels()
    }

    pub fn process(&mut self, input: &[f32], output: &mut [[f32; 2]]) -> Option<usize> {
        match &mut self.engine {
            Engine::Short(dsp) => dsp.process_interleaved(self.layout, input, output),
            Engine::Medium(dsp) => dsp.process_interleaved(self.layout, input, output),
            Engine::Long(dsp) => dsp.process_interleaved(self.layout, input, output),
        }
    }
}

fn prepare<const TAPS: usize>(
    source: &[u8],
    layout: SurroundLayout,
    eq: StereoEq,
    output: OutputStage,
) -> Option<(HeadphonePipeline<TAPS>, f64)> {
    let coefficients = source.as_chunks::<8>().0;
    let kernels = (0..16).flat_map(|ear| {
        (0..TAPS).map(move |tap| f64::from_le_bytes(coefficients[ear * 512 + tap]))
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
    fn front_reference_uses_common_gain_and_caps_recovery() {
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
