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
        let engine = match last_nonzero {
            1..=128 => Engine::Short(Box::new(prepare::<128>(profile, layout, eq, output)?)),
            129..=256 => Engine::Medium(Box::new(prepare::<256>(profile, layout, eq, output)?)),
            _ => Engine::Long(Box::new(prepare::<512>(profile, layout, eq, output)?)),
        };
        Some(Self { layout, engine })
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
) -> Option<HeadphonePipeline<TAPS>> {
    let coefficients = source.as_chunks::<8>().0;
    let kernels = (0..16).flat_map(|ear| {
        (0..TAPS).map(move |tap| f64::from_le_bytes(coefficients[ear * 512 + tap]))
    });
    let mut binaural = Binaural::<TAPS>::from_coefficients(kernels, layout.channels())?;
    binaural.reserve_headroom(0.95)?;
    Some(HeadphonePipeline::new(binaural, eq, output))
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
