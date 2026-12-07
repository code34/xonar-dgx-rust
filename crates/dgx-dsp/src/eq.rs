//! Stereo ten-band peaking equalizer.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub hz: f32,
    pub q: f32,
    pub db: f32,
}

#[derive(Clone, Copy, Debug)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}
impl Filter {
    const IDENTITY: Self = Self {
        b: [1.0, 0.0, 0.0],
        a: [0.0; 2],
        z: [[0.0; 2]; 2],
    };
    fn new(rate: f32, band: Band) -> Option<Self> {
        if !rate.is_finite()
            || !(8000.0..=192000.0).contains(&rate)
            || !band.hz.is_finite()
            || band.hz < 10.0
            || band.hz >= rate * 0.49
            || !(0.1..=20.0).contains(&band.q)
            || !(-18.0..=18.0).contains(&band.db)
        {
            return None;
        }
        if band.db == 0.0 {
            return Some(Self::IDENTITY);
        }
        let w = 2.0 * core::f64::consts::PI * f64::from(band.hz) / f64::from(rate);
        let alpha = w.sin() / (2.0 * f64::from(band.q));
        let amp = 10.0_f64.powf(f64::from(band.db) / 40.0);
        let a0 = 1.0 + alpha / amp;
        let c = -2.0 * w.cos() / a0;
        Some(Self {
            b: [(1.0 + alpha * amp) / a0, c, (1.0 - alpha * amp) / a0],
            a: [c, (1.0 - alpha / amp) / a0],
            z: [[0.0; 2]; 2],
        })
    }
    fn tick(&mut self, channel: usize, x: f64) -> f64 {
        let z = &mut self.z[channel];
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        for v in z {
            if v.abs() < 1e-30 {
                *v = 0.0;
            }
        }
        y
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StereoEq {
    filters: [Filter; 10],
}
impl StereoEq {
    /// Construct off the real-time thread. Invalid settings are rejected.
    pub fn new(rate: f32, bands: [Band; 10]) -> Option<Self> {
        let mut filters = [Filter::IDENTITY; 10];
        for (filter, band) in filters.iter_mut().zip(bands) {
            *filter = Filter::new(rate, band)?;
        }
        Some(Self { filters })
    }
    pub fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.z = [[0.0; 2]; 2];
        }
    }

    /// In-place stereo frames. No allocation, locks, or lookahead.
    /// Caller is responsible for headroom and parameter transitions.
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut x = if sample.is_finite() {
                    f64::from(*sample)
                } else {
                    0.0
                };
                for filter in &mut self.filters {
                    x = filter.tick(channel, x);
                }
                *sample = x.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32;
            }
        }
    }
}

/// Immutable preset coefficients, allocated and computed off the audio thread.
/// Selection copies ten stable filters; it performs no allocation or trigonometry.
pub struct EqPresetBank {
    bands: Vec<[Filter; 25]>,
}
impl EqPresetBank {
    pub fn new(rate: f32, frequencies: [f32; 10], q: f32) -> Option<Self> {
        let mut bands = Vec::with_capacity(10);
        for hz in frequencies {
            let mut presets = [Filter::IDENTITY; 25];
            for (i, filter) in presets.iter_mut().enumerate() {
                *filter = Filter::new(
                    rate,
                    Band {
                        hz,
                        q,
                        db: i as f32 - 12.0,
                    },
                )?;
            }
            bands.push(presets);
        }
        Some(Self { bands })
    }

    pub fn select(&self, gains: [i8; 10]) -> Option<StereoEq> {
        if gains.iter().any(|g| !(-12..=12).contains(g)) {
            return None;
        }
        Some(StereoEq {
            filters: core::array::from_fn(|i| self.bands[i][(gains[i] + 12) as usize]),
        })
    }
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
    fn flat_is_transparent() {
        let mut eq = StereoEq::new(48000.0, [FLAT; 10]).unwrap();
        let mut frames = [[0.5, -0.25], [0.0, 1.0]];
        let original = frames;
        eq.process(&mut frames);
        assert_eq!(frames, original);
    }
    #[test]
    fn rejects_invalid() {
        assert!(StereoEq::new(
            48000.0,
            [Band {
                q: f32::NAN,
                ..FLAT
            }; 10]
        )
        .is_none());
        assert!(StereoEq::new(
            48000.0,
            [Band {
                hz: 24000.0,
                ..FLAT
            }; 10]
        )
        .is_none());
    }
    #[test]
    fn impulse_is_finite_and_channels_independent() {
        let mut eq = StereoEq::new(48000.0, [Band { db: 6.0, ..FLAT }; 10]).unwrap();
        let mut frames = [[0.0; 2]; 4096];
        frames[0][0] = 0.001;
        eq.process(&mut frames);
        assert!(frames.iter().all(|f| f[0].is_finite() && f[1] == 0.0));
    }
}

/// Crossfade between two independently stable filter banks.
/// Prepare the target off the audio thread; transfer ownership at a block boundary.
#[derive(Debug)]
pub struct SmoothEq {
    current: StereoEq,
    target: Option<StereoEq>,
    remaining: u32,
    total: u32,
}

impl SmoothEq {
    pub fn new(current: StereoEq) -> Self {
        Self {
            current,
            target: None,
            remaining: 0,
            total: 0,
        }
    }

    pub fn is_transitioning(&self) -> bool {
        self.target.is_some()
    }

    pub fn reset(&mut self) {
        if let Some(target) = self.target.take() {
            self.current = target;
        }
        self.current.reset();
        self.remaining = 0;
        self.total = 0;
    }

    /// Reject overlapping transitions; the caller can retry at the next block.
    /// Both banks must have been prepared for the same sample rate.
    pub fn transition(&mut self, target: StereoEq, frames: u32) -> bool {
        if self.target.is_some() || frames == 0 {
            return false;
        }
        self.target = Some(target);
        self.remaining = frames;
        self.total = frames;
        true
    }

    /// No allocations or additional buffering period.
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            if let Some(target) = self.target.as_mut() {
                let mut next = [*frame];
                self.current.process(core::slice::from_mut(frame));
                target.process(&mut next);
                let mix = f64::from(self.total - self.remaining + 1) / f64::from(self.total);
                for (sample, new) in frame.iter_mut().zip(next[0]) {
                    *sample = (f64::from(*sample) * (1.0 - mix) + f64::from(new) * mix) as f32;
                }
                self.remaining -= 1;
                if self.remaining == 0 {
                    self.current = *target;
                    self.target = None;
                }
            } else {
                self.current.process(core::slice::from_mut(frame));
            }
        }
    }
}

#[cfg(test)]
mod transition_tests {
    use super::*;

    #[test]
    fn transition_finishes_across_blocks() {
        let band = Band {
            hz: 1000.0,
            q: 1.0,
            db: 0.0,
        };
        let flat = StereoEq::new(48000.0, [band; 10]).unwrap();
        let mut smooth = SmoothEq::new(flat);
        assert!(smooth.transition(flat, 480));
        assert!(!smooth.transition(flat, 480));
        let mut frames = [[0.25, -0.5]; 240];
        smooth.process(&mut frames);
        assert_eq!(frames, [[0.25, -0.5]; 240]);
        assert!(smooth.target.is_some());
        smooth.process(&mut frames);
        assert!(smooth.target.is_none());
        assert_eq!(frames, [[0.25, -0.5]; 240]);
    }
}
