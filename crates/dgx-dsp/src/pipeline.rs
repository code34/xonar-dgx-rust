use crate::{binaural::Binaural, eq::StereoEq, OutputStage};

/// Supported Windows WAVEFORMATEXTENSIBLE layouts. The two 5.1 masks
/// share the conventional 110-degree surround pair in the 5.1 profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurroundLayout {
    FiveOne,
    SevenOne,
}

impl SurroundLayout {
    pub fn from_windows_mask(channels: usize, mask: u32) -> Option<Self> {
        match (channels, mask) {
            (6, 0x3f | 0x60f) => Some(Self::FiveOne),
            (8, 0x63f) => Some(Self::SevenOne),
            _ => None,
        }
    }

    pub const fn channels(self) -> usize {
        match self {
            Self::FiveOne => 6,
            Self::SevenOne => 8,
        }
    }
}

pub struct HeadphonePipeline<const TAPS: usize> {
    binaural: Binaural<TAPS>,
    eq: StereoEq,
    output: OutputStage,
}

impl<const TAPS: usize> HeadphonePipeline<TAPS> {
    pub fn new(binaural: Binaural<TAPS>, eq: StereoEq, output: OutputStage) -> Self {
        Self {
            binaural,
            eq,
            output,
        }
    }

    pub fn reset(&mut self) {
        self.binaural.reset();
        self.eq.reset();
    }

    /// Caller supplies the output buffer. Returns the overload count.
    pub fn process(&mut self, input: &[[f32; 8]], output: &mut [[f32; 2]]) -> Option<usize> {
        if !self.binaural.process(input, output) {
            return None;
        }
        self.eq.process(output);
        Some(self.output.process(output))
    }

    /// Live graph intermediate: no clipping before the shared EQ/limiter.
    pub fn process_interleaved_unclipped(
        &mut self,
        layout: SurroundLayout,
        input: &[f32],
        output: &mut [[f32; 2]],
    ) -> bool {
        if layout.channels() != self.binaural.channels()
            || !self.binaural.process_interleaved(input, output)
        {
            return false;
        }
        self.eq.process(output);
        self.output.process_unclipped(output);
        true
    }

    /// Process native 5.1/7.1 PCM without copying or padding channels.
    /// The caller must negotiate 48 kHz float PCM and a supported channel mask.
    pub fn process_interleaved(
        &mut self,
        layout: SurroundLayout,
        input: &[f32],
        output: &mut [[f32; 2]],
    ) -> Option<usize> {
        if layout.channels() != self.binaural.channels()
            || !self.binaural.process_interleaved(input, output)
        {
            return None;
        }
        self.eq.process(output);
        Some(self.output.process(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eq::Band;

    fn pipeline(channels: usize) -> HeadphonePipeline<4> {
        let mut kernels = [[[0.0; 4]; 2]; 8];
        kernels[0][0][0] = 0.5;
        kernels[0][1][2] = 0.25;
        kernels[3][0][0] = 0.25;
        kernels[3][1][0] = 0.25;
        let band = Band {
            hz: 1000.0,
            q: 1.0,
            db: 0.0,
        };
        HeadphonePipeline::new(
            Binaural::new(kernels, channels).unwrap(),
            StereoEq::new(48000.0, [band; 10]).unwrap(),
            OutputStage::new(0.0).unwrap(),
        )
    }

    #[test]
    fn complete_chain_preserves_delay_and_bass() {
        for channels in [6, 8] {
            let mut dsp = pipeline(channels);
            let mut input = [[0.0; 8]; 4];
            input[0][0] = 1.0;
            input[0][3] = 1.0;
            let mut output = [[0.0; 2]; 4];
            assert_eq!(dsp.process(&input[..1], &mut output[..1]), Some(0));
            assert_eq!(dsp.process(&input[1..], &mut output[1..]), Some(0));
            assert_eq!(output, [[0.75, 0.25], [0.0; 2], [0.0, 0.25], [0.0; 2]]);
        }
    }

    #[test]
    fn intermediate_convolution_preserves_peaks_for_final_limiter() {
        let mut dsp = pipeline(8);
        let mut input = [0.0; 8];
        input[0] = 3.0;
        input[3] = 2.0;
        let mut out = [[0.0; 2]];
        assert!(dsp.process_interleaved_unclipped(SurroundLayout::SevenOne, &input, &mut out));
        assert_eq!(out[0], [2.0, 0.5]);
    }

    #[test]
    fn validates_windows_channel_masks() {
        assert_eq!(
            SurroundLayout::from_windows_mask(6, 0x3f),
            Some(SurroundLayout::FiveOne)
        );
        assert_eq!(
            SurroundLayout::from_windows_mask(6, 0x60f),
            Some(SurroundLayout::FiveOne)
        );
        assert_eq!(
            SurroundLayout::from_windows_mask(8, 0x63f),
            Some(SurroundLayout::SevenOne)
        );
        assert_eq!(SurroundLayout::from_windows_mask(8, 0xff), None);
        assert_eq!(SurroundLayout::from_windows_mask(6, 0x63f), None);
        assert_eq!(SurroundLayout::from_windows_mask(6, 0), None);
    }

    #[test]
    fn interleaved_matches_canonical_and_rejects_bad_layout() {
        for layout in [SurroundLayout::FiveOne, SurroundLayout::SevenOne] {
            let channels = layout.channels();
            let mut reference = pipeline(channels);
            let mut native = pipeline(channels);
            let mut input = [[0.0; 8]; 4];
            input[0][0] = 1.0;
            input[1][3] = 0.5;
            let packed: Vec<f32> = input
                .iter()
                .flat_map(|frame| frame[..channels].iter().copied())
                .collect();
            let mut expected = [[0.0; 2]; 4];
            let mut actual = [[0.0; 2]; 4];
            let wrong = if channels == 6 {
                SurroundLayout::SevenOne
            } else {
                SurroundLayout::FiveOne
            };
            assert_eq!(
                native.process_interleaved(wrong, &packed, &mut actual),
                None
            );
            assert_eq!(
                native.process_interleaved(layout, &packed[..1], &mut actual),
                None
            );
            assert_eq!(reference.process(&input, &mut expected), Some(0));
            assert_eq!(
                native.process_interleaved(layout, &packed[..channels], &mut actual[..1]),
                Some(0)
            );
            assert_eq!(
                native.process_interleaved(layout, &packed[channels..], &mut actual[1..]),
                Some(0)
            );
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn rejects_mismatched_buffers() {
        let mut dsp = pipeline(8);
        let mut output = [[0.0; 2]; 2];
        assert_eq!(dsp.process(&[[0.0; 8]], &mut output), None);
    }
}
