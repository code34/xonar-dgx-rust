//! Independent virtual-speaker positioning for the measured 5.1/7.1 HRTF bank.
//! A scene is an atomic word: eight seven-bit records (15-degree
//! offset modulo 360 in bits 0..4, distance attenuation in bits 5..6), then
//! enabled and front-pair expansion flags. Angles follow the SOFA convention
//! (positive toward the listener's left). LFE never rotates.
const ENABLE: u64 = 1 << 56;
const EXPAND: u64 = 1 << 57;
const RAMP: u32 = 480; // 10 ms at 48 kHz
type Matrix = [[f32; 8]; 8];
const ANGLES_51: [(usize, i32); 5] = [(2, 0), (0, 30), (4, 110), (5, 250), (1, 330)];
const ANGLES_71: [(usize, i32); 7] = [
    (2, 0),
    (0, 30),
    (6, 90),
    (4, 150),
    (5, 210),
    (7, 270),
    (1, 330),
];
const DISTANCE: [f32; 4] = [1.0, 0.707_945_76, 0.501_187_2, 0.354_813_4];

pub fn valid_scene(word: u64) -> bool {
    word >> 58 == 0
        && (0..8).all(|ch| {
            let code = (word >> (7 * ch)) & 31;
            code < 24 && (ch != 3 || code == 0)
        })
}

fn identity(channels: usize) -> Matrix {
    let mut m = [[0.0; 8]; 8];
    for (i, row) in m.iter_mut().enumerate().take(channels) {
        row[i] = 1.0;
    }
    m
}

// Redistribute only the front pair. Existing discrete center/surround/LFE
// signals are retained; no synthesized LFE. This is not a content detector
// or a Dolby upmixer. Available on the virtual 7.1 graph only.
fn expansion(channels: usize, word: u64) -> Matrix {
    let mut m = identity(channels);
    if channels != 8 || word & EXPAND == 0 {
        return m;
    }
    // Retain full front amplitude. Use convex rows for derived channels
    // so enabling expansion alone does not attenuate the entire scene.
    m[2][2] = 0.6;
    m[2][0] = 0.2;
    m[2][1] = 0.2;
    m[4][4] = 0.7;
    m[4][0] = 0.15;
    m[4][1] = -0.15;
    m[5][5] = 0.7;
    m[5][0] = -0.15;
    m[5][1] = 0.15;
    m[6][6] = 0.8;
    m[6][0] = 0.1;
    m[6][1] = -0.1;
    m[7][7] = 0.8;
    m[7][0] = -0.1;
    m[7][1] = 0.1;
    m
}

fn matrix(channels: usize, word: u64) -> Option<Matrix> {
    if !matches!(channels, 6 | 8) || !valid_scene(word) {
        return None;
    }
    if word & ENABLE == 0 {
        let mut m = expansion(channels, word);
        let bound = m
            .iter()
            .map(|row| row.iter().map(|x| x.abs()).sum::<f32>())
            .fold(1.0, f32::max);
        for value in m.iter_mut().flatten() {
            *value /= bound;
        }
        return Some(m);
    }
    let anchors: &[(usize, i32)] = if channels == 6 {
        &ANGLES_51
    } else {
        &ANGLES_71
    };
    let mut shifted = [[0.0; 8]; 8];
    for &(source, angle) in anchors {
        let code = ((word >> (7 * source)) & 127) as usize;
        let wanted = (angle + (code & 31) as i32 * 15) % 360;
        let gain = DISTANCE[code >> 5];
        for i in 0..anchors.len() {
            let (a, lo) = anchors[i];
            let (b, next) = anchors[(i + 1) % anchors.len()];
            let hi = if next == 0 { 360 } else { next };
            if wanted >= lo && wanted < hi {
                let fraction = (wanted - lo) as f32 / (hi - lo) as f32;
                shifted[a][source] = gain * (1.0 - fraction);
                shifted[b][source] = gain * fraction;
                break;
            }
        }
    }
    shifted[3][3] = DISTANCE[((word >> (7 * 3 + 5)) & 3) as usize];
    let expanded = expansion(channels, word);
    let mut result = [[0.0; 8]; 8];
    for (row, weights) in result.iter_mut().enumerate().take(channels) {
        for (col, value) in weights.iter_mut().enumerate().take(channels) {
            *value = shifted[row]
                .iter()
                .zip(expanded.iter())
                .map(|(a, b)| a * b[col])
                .sum();
        }
    }
    // One common headroom factor ensures no input destination exceeds unity
    // for bounded PCM, even if several speakers are moved to one position.
    let bound = result
        .iter()
        .map(|row| row.iter().map(|x| x.abs()).sum::<f32>())
        .fold(1.0, f32::max);
    for value in result.iter_mut().flatten() {
        *value /= bound;
    }
    Some(result)
}

pub struct SpeakerShifter {
    channels: usize,
    word: u64,
    current: Matrix,
    target: Matrix,
    remaining: u32,
}

impl SpeakerShifter {
    pub fn new(channels: usize) -> Option<Self> {
        let current = matrix(channels, 0)?;
        Some(Self {
            channels,
            word: 0,
            current,
            target: current,
            remaining: 0,
        })
    }

    /// Processing-owner only. Bounded scalar work, no allocation or I/O.
    pub fn update(&mut self, word: u64) -> bool {
        if self.word == word {
            return true;
        }
        let Some(next) = matrix(self.channels, word) else {
            return false;
        };
        self.word = word;
        self.target = next;
        self.remaining = if self.current == self.target { 0 } else { RAMP };
        true
    }

    pub fn settled(&self) -> Option<u64> {
        (self.remaining == 0).then_some(self.word)
    }

    pub fn bypass(&self) -> bool {
        self.remaining == 0 && self.word & (ENABLE | EXPAND) == 0
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.remaining = 0;
    }

    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> bool {
        if input.len() != output.len() || input.len() % self.channels != 0 {
            return false;
        }
        for (source, dest) in input
            .chunks_exact(self.channels)
            .zip(output.chunks_exact_mut(self.channels))
        {
            if self.remaining != 0 {
                for (value, target) in self
                    .current
                    .iter_mut()
                    .flatten()
                    .zip(self.target.iter().flatten())
                {
                    *value += (*target - *value) / self.remaining as f32;
                }
                self.remaining -= 1;
                if self.remaining == 0 {
                    self.current = self.target;
                }
            }
            for (row, value) in dest.iter_mut().enumerate() {
                *value = source
                    .iter()
                    .zip(self.current[row].iter())
                    .map(|(&x, &w)| {
                        if x.is_finite() {
                            f64::from(x) * f64::from(w)
                        } else {
                            0.0
                        }
                    })
                    .sum::<f64>()
                    .clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
                    as f32;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_and_neutral_are_identity() {
        for channels in [6, 8] {
            assert_eq!(matrix(channels, 0), matrix(channels, ENABLE));
            assert_eq!(matrix(channels, ENABLE).unwrap(), identity(channels));
        }
    }

    #[test]
    fn shift_and_distance_use_reference_positions() {
        // FL +60 degrees -> SL, no movement of LFE.
        let m = matrix(8, ENABLE | 4 | (2 << 5)).unwrap();
        // Common bound may reduce the scene because SL already exists.
        assert_eq!(m[0][0], 0.0);
        assert!(m[6][0] > 0.0);
        assert!((m[6][0] / m[6][6] - DISTANCE[2]).abs() < 1e-6);
        assert!(m[3][3] > 0.0);
    }

    #[test]
    fn valid_codes_and_conservative_bound() {
        assert!(!valid_scene(24));
        assert!(!valid_scene(1 << (7 * 3)));
        assert!(!valid_scene(1 << 63));
        for n in 0..24 {
            let m = matrix(8, ENABLE | EXPAND | n | (n << 7)).unwrap();
            assert!(m
                .iter()
                .all(|row| row.iter().map(|v| v.abs()).sum::<f32>() <= 1.000001));
        }
    }

    #[test]
    fn transition_is_bounded_and_settles_without_extra_block() {
        let mut shifter = SpeakerShifter::new(8).unwrap();
        assert!(shifter.update(ENABLE | 4));
        let input = [1.0; 8 * 480];
        let mut out = [0.0; 8 * 480];
        assert!(shifter.process(&input[..8], &mut out[..8]));
        assert_eq!(shifter.settled(), None);
        assert!(shifter.process(&input[8..], &mut out[8..]));
        assert_eq!(shifter.settled(), Some(ENABLE | 4));
        // The intermediate float path intentionally no longer clips.
        // Convex matrix rows bound unit PCM mathematically; allow only
        // small f32 interpolation/rounding error, not actual excess gain.
        let peak = out.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
        assert!(peak <= 1.00001, "transition peak {peak}");
        assert!(shifter.update(0));
        shifter.reset();
        assert!(shifter.bypass());
    }

    #[test]
    fn intermediate_matrix_preserves_float_headroom() {
        let mut shifter = SpeakerShifter::new(8).unwrap();
        assert!(shifter.update(EXPAND));
        shifter.reset();
        let mut out = [0.0; 8];
        assert!(shifter.process(&[1.25, -1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &mut out));
        assert_eq!(&out[..2], &[1.25, -1.5]);
    }

    #[test]
    fn expansion_is_independent_of_position_switch() {
        let mut shifter = SpeakerShifter::new(8).unwrap();
        assert!(shifter.update(EXPAND));
        shifter.reset();
        assert!(!shifter.bypass());
        let mut out = [0.0; 8];
        assert!(shifter.process(&[0.6, -0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &mut out));
        for ch in [0, 1, 2, 4, 5, 6, 7] {
            assert!(out[ch].abs() > 0.001);
        }
        assert_eq!(out[3], 0.0);
        assert!((out[0] - 0.6).abs() < 1e-6 && (out[1] + 0.2).abs() < 1e-6);
    }

    #[test]
    fn front_expansion_keeps_discrete_inputs_and_no_lfe_synthesis() {
        let m = matrix(8, ENABLE | EXPAND).unwrap();
        assert_eq!(m[3][0], 0.0);
        assert_eq!(m[3][1], 0.0);
        assert!(m[3][3] > 0.0 && m[4][4] > 0.0);
        assert!(m[2][0] > 0.0 && m[6][0] > 0.0);
    }
}
