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
