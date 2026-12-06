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
