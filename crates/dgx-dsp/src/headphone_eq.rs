//! Prepared parametric headphone correction. Runtime: fixed memory, no
//! frequency analysis, no gain rider. Caller owns live graph transitions.
const MAX: usize = 12;
const RESERVE_DB: f64 = 1.0;
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Peak,
    LowShelf,
    HighShelf,
}
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub kind: Kind,
    pub hz: f64,
    pub db: f64,
    pub q: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    Rate,
    Band,
    TooMany,
    Stability,
    Response,
}

#[derive(Clone, Copy, Debug)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 3],
}
impl Biquad {
    const ID: Self = Self {
        b: [1., 0., 0.],
        a: [1., 0., 0.],
    };
    fn create(fs: f64, band: Band) -> Result<Self, Error> {
        let Band { kind, hz, db, q } = band;
        if !(20. ..=(fs * 0.45).min(20_000.)).contains(&hz)
            || !(-12. ..=6.).contains(&db)
            || !(0.3..=6.).contains(&q)
        {
            return Err(Error::Band);
        }
        if db == 0. {
            return Ok(Self::ID);
        }
        let amp = 10.0_f64.powf(db / 40.);
        let (sin, c) = (std::f64::consts::TAU * hz / fs).sin_cos();
        let alpha = sin / (2. * q);
        let plus = amp + 1.;
        let minus = amp - 1.;
        let beta = 2. * amp.sqrt() * alpha;
        let (b, a) = match kind {
            Kind::Peak => (
                [1. + alpha * amp, -2. * c, 1. - alpha * amp],
                [1. + alpha / amp, -2. * c, 1. - alpha / amp],
            ),
            Kind::LowShelf => (
                [
                    amp * (plus - minus * c + beta),
                    2. * amp * (minus - plus * c),
                    amp * (plus - minus * c - beta),
                ],
                [
                    plus + minus * c + beta,
                    -2. * (minus + plus * c),
                    plus + minus * c - beta,
                ],
            ),
            Kind::HighShelf => (
                [
                    amp * (plus + minus * c + beta),
                    -2. * amp * (minus + plus * c),
                    amp * (plus + minus * c - beta),
                ],
                [
                    plus - minus * c + beta,
                    2. * (minus - plus * c),
                    plus - minus * c - beta,
                ],
            ),
        };
        let norm = a[0];
        let f = Self {
            b: b.map(|v| v / norm),
            a: a.map(|v| v / norm),
        };
        let [_, a1, a2] = f.a;
        if !(a2.abs() < 1. && 1. + a1 + a2 > 0. && 1. - a1 + a2 > 0.) {
            return Err(Error::Stability);
        }
        Ok(f)
    }
}
#[derive(Clone, Copy, Default)]
struct State {
    z1: f64,
    z2: f64,
}
impl State {
    fn sample(&mut self, c: Biquad, x: f64) -> f64 {
        let y = c.b[0] * x + self.z1;
        self.z1 = c.b[1] * x - c.a[1] * y + self.z2;
        self.z2 = c.b[2] * x - c.a[2] * y;
        // Suppress subnormal arithmetic far below the useful dynamic range.
        if self.z1.abs() < 1e-30 {
            self.z1 = 0.
        }
        if self.z2.abs() < 1e-30 {
            self.z2 = 0.
        }
        y
    }
}
// Let s=sin²(w/2). Squared response power is a quadratic in s, evaluated
// as squares so a near-DC cancellation doesn't create negative power.
fn power(c: [f64; 3], s: f64) -> f64 {
    let v = c[0] + c[2];
    let d = c[0] - c[2];
    (v + c[1] - 2. * v * s).powi(2) + 4. * d * d * s * (1. - s)
}
fn extrema(c: [f64; 3], lo: f64, hi: f64) -> (f64, f64) {
    let v = c[0] + c[2];
    let d = c[0] - c[2];
    let quadratic = 4. * (v * v - d * d);
    let linear = 4. * (d * d - v * (v + c[1]));
    let (a, b) = (power(c, lo), power(c, hi));
    let (mut min, mut max) = (a.min(b), a.max(b));
    let p = -linear / (2. * quadratic);
    if p > lo && p < hi {
        let y = power(c, p);
        min = min.min(y);
        max = max.max(y);
    }
    (min, max)
}
// For each small band, bound every stage by max(num)/min(den) over that
// same interval, then multiply. This bounds sinusoidal gain, not the
// worst possible intersample peak of arbitrary music.
fn enclosure(c: &[Biquad], lo: f64, hi: f64, best: &mut f64, depth: u32) -> Result<f64, Error> {
    let mid = (lo + hi) * 0.5;
    let (mut band_max, mut midpoint) = (1., 1.);
    for biq in c {
        let (den, _) = extrema(biq.a, lo, hi);
        let (_, num) = extrema(biq.b, lo, hi);
        if den <= 0. {
            return Err(Error::Response);
        }
        band_max *= num / den;
        midpoint *= power(biq.b, mid) / power(biq.a, mid);
    }
    *best = best.max(midpoint);
    if !band_max.is_finite() {
        return Err(Error::Response);
    }
    // Subdivide steep regions rather than imposing a coarse sampled bound,
    // which can waste several dB of usable headroom around high-Q bass filters.
    if band_max <= *best * 1.005 {
        return Ok(band_max);
    }
    if depth == 24 {
        return Err(Error::Response);
    }
    let left = enclosure(c, lo, mid, best, depth + 1)?;
    let right = enclosure(c, mid, hi, best, depth + 1)?;
    Ok(left.max(right))
}
fn upper(c: &[Biquad]) -> Result<f64, Error> {
    let (mut top, mut best, mut lo) = (1.0_f64, 1.0_f64, 0.);
    let bins = 128;
    for i in 1..=bins {
        let hi = (std::f64::consts::FRAC_PI_2 * f64::from(i) / f64::from(bins))
            .sin()
            .powi(2);
        top = top.max(enclosure(c, lo, hi, &mut best, 0)?);
        lo = hi;
    }
    Ok(10. * top.log10())
}
pub struct Prepared {
    c: [[Biquad; MAX]; 2],
    count: [usize; 2],
    mem: [[State; MAX]; 2],
    attenuation_db: f64,
    g: f64,
}
impl Prepared {
    /// Prepare outside the audio callback. Strength zero is exact bypass.
    pub fn new(rate: u32, left: &[Band], right: &[Band], percent: u8) -> Result<Self, Error> {
        if !matches!(rate, 44100 | 48000 | 96000) {
            return Err(Error::Rate);
        }
        if percent > 100 {
            return Err(Error::Band);
        }
        if left.len() > MAX || right.len() > MAX {
            return Err(Error::TooMany);
        }
        let mut p = Self {
            c: [[Biquad::ID; MAX]; 2],
            count: [0; 2],
            mem: [[State::default(); MAX]; 2],
            attenuation_db: 0.,
            g: 1.,
        };
        for (e, bands) in [left, right].iter().enumerate() {
            for b in bands.iter().copied() {
                let _ = Biquad::create(f64::from(rate), b)?;
                let b = Band {
                    db: b.db * f64::from(percent) / 100.,
                    ..b
                };
                if b.db != 0. {
                    p.c[e][p.count[e]] = Biquad::create(f64::from(rate), b)?;
                    p.count[e] += 1;
                }
            }
        }
        if p.count != [0, 0] {
            p.attenuation_db =
                upper(&p.c[0][..p.count[0]])?.max(upper(&p.c[1][..p.count[1]])?) + RESERVE_DB;
            p.g = 10.0_f64.powf(-p.attenuation_db / 20.);
        }
        Ok(p)
    }
    pub fn attenuation_db(&self) -> f64 {
        self.attenuation_db
    }
    pub fn reset(&mut self) {
        self.mem = [[State::default(); MAX]; 2];
    }
    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        if self.count == [0, 0] {
            return;
        }
        for frame in frames {
            for (e, y) in frame.iter_mut().enumerate() {
                let mut x = if y.is_finite() {
                    f64::from(*y) * self.g
                } else {
                    0.
                };
                for k in 0..self.count[e] {
                    x = self.mem[e][k].sample(self.c[e][k], x);
                }
                *y = x as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn band(kind: Kind, hz: f64, db: f64, q: f64) -> Band {
        Band { kind, hz, db, q }
    }
    fn response_db(f: &Prepared, e: usize, hz: f64, rate: u32) -> f64 {
        let s = (std::f64::consts::PI * hz / f64::from(rate)).sin().powi(2);
        f.c[e][..f.count[e]]
            .iter()
            .map(|b| 10. * (power(b.b, s) / power(b.a, s)).log10())
            .sum()
    }
    #[test]
    fn anchors_at_all_rates() {
        for rate in [44100, 48000, 96000] {
            let filters = [Band {
                kind: Kind::Peak,
                hz: 733.,
                db: 2.,
                q: 0.92,
            }];
            let f = Prepared::new(rate, &filters, &[], 100).unwrap();
            assert!((response_db(&f, 0, 733., rate) - 2.).abs() < 1e-9);
            assert_eq!(response_db(&f, 1, 733., rate), 0.);
            let low =
                Prepared::new(rate, &[band(Kind::LowShelf, 100., 3., 0.707)], &[], 100).unwrap();
            let high =
                Prepared::new(rate, &[band(Kind::HighShelf, 5000., -3., 0.707)], &[], 100).unwrap();
            assert!((response_db(&low, 0, 0., rate) - 3.).abs() < 1e-7);
            assert!((response_db(&high, 0, f64::from(rate) / 2., rate) + 3.).abs() < 1e-7);
        }
    }
    #[test]
    fn headroom_encloses_dense_response() {
        for rate in [44100, 48000, 96000] {
            for strength in [25, 50, 100] {
                let l = [
                    band(Kind::LowShelf, 55., 4., 0.71),
                    band(Kind::Peak, 27., 6., 5.),
                    band(Kind::Peak, 3100., -5., 2.8),
                    band(Kind::HighShelf, 9000., 2., 0.7),
                ];
                let r = [
                    band(Kind::Peak, 725., 5., 4.),
                    band(Kind::Peak, 890., 2., 4.),
                ];
                let p = Prepared::new(rate, &l, &r, strength).unwrap();
                let mut observed = 0.0_f64;
                for j in 0..=32768 {
                    let hz = f64::from(rate) * 0.5 * f64::from(j) / 32768.;
                    for e in 0..2 {
                        observed = observed.max(response_db(&p, e, hz, rate))
                    }
                }
                assert!(p.attenuation_db() >= observed + 0.99999);
                assert!(
                    p.attenuation_db() < observed + 1.6,
                    "loss too conservative: {} vs {}",
                    p.attenuation_db(),
                    observed
                );
            }
        }
    }
    #[test]
    fn exact_bypass_block_invariance_and_channel_isolation() {
        let b = [band(Kind::Peak, 733., 2., 0.92)];
        let mut src = vec![[0.0; 2]; 2048];
        src[0][0] = 0.5;
        let mut zero = src.clone();
        Prepared::new(48000, &b, &[], 0).unwrap().process(&mut zero);
        assert_eq!(src, zero);
        let mut block = src.clone();
        let mut chunks = src;
        let mut p = Prepared::new(48000, &b, &[], 100).unwrap();
        p.process(&mut block);
        p.reset();
        for frames in chunks.chunks_mut(31) {
            p.process(frames);
        }
        assert_eq!(block, chunks);
        assert!(block
            .iter()
            .all(|pair| pair[1] == 0. && pair[0].is_finite()));
        assert!(block[1][0] != 0.);
    }
    #[test]
    fn rejects_invalid_spec() {
        let good = band(Kind::Peak, 733., 2., 0.92);
        assert_eq!(
            Prepared::new(192000, &[good], &[], 100).err(),
            Some(Error::Rate)
        );
        for b in [
            Band {
                q: f64::NAN,
                ..good
            },
            Band { hz: 48000., ..good },
            Band { db: 7., ..good },
        ] {
            assert_eq!(
                Prepared::new(48000, &[], &[b], 100).err(),
                Some(Error::Band)
            );
        }
        assert_eq!(
            Prepared::new(48000, &[good; 13], &[], 100).err(),
            Some(Error::TooMany)
        );
    }
}
