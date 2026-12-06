use crate::{binaural::Binaural, eq::StereoEq, OutputStage};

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

    /// Caller supplies the output buffer. Returns the overload count.
    pub fn process(&mut self, input: &[[f32; 8]], output: &mut [[f32; 2]]) -> Option<usize> {
        if !self.binaural.process(input, output) {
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
    fn rejects_mismatched_buffers() {
        let mut dsp = pipeline(8);
        let mut output = [[0.0; 2]; 2];
        assert_eq!(dsp.process(&[[0.0; 8]], &mut output), None);
    }
}
