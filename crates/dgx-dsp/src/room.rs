//! Independent room cues after headphone rendering. Not Dolby filters.
//! Sparse stereo early/late reflections, no lookahead or added block delay.
const SIZE: usize = 16384; // 341 ms at 48 kHz
const RAMP: u32 = 480; // 10 ms

// (delay in samples, same-ear gain, opposite-ear gain).
// Deliberately bounded linear room models, not measured BRIRs.
const SMALL: [(usize, f32, f32); 4] = [
    (251, 0.035, 0.040), (487, 0.030, -0.020),
    (911, -0.015, 0.020), (1637, 0.010, 0.010),
];
const MEDIUM: [(usize, f32, f32); 7] = [
    (397, 0.045, 0.055), (719, 0.035, -0.035),
    (1291, -0.030, 0.035), (2089, 0.025, 0.020),
    (3253, -0.020, 0.015), (4591, 0.012, -0.012),
    (6079, 0.008, 0.008),
];
// Large does not mean long, loud discrete repeats. A distributed, low-level
// reflection field is more appropriate for a clear listening room.
// Each group spans multiple arrivals; the direct signal is dominant.
const LARGE: [(usize, f32, f32); 19] = [
    (521, 0.036, 0.032), (663, -0.024, 0.028),
    (827, 0.029, -0.025), (1019, 0.024, 0.020),
    (1247, -0.019, 0.022), (1493, 0.017, -0.019),
    (1777, 0.014, 0.016), (2099, -0.014, 0.013),
    (2459, 0.011, -0.012), (2879, 0.009, 0.010),
    (3319, -0.008, 0.008), (3797, 0.006, -0.007),
    (4337, 0.005, 0.006), (4937, -0.004, 0.004),
    (5623, 0.003, -0.003), (6397, 0.002, 0.002),
    (7253, -0.0015, 0.0015), (8209, 0.001, -0.001),
    (9311, 0.0007, 0.0007),
];

pub struct Room {
    history: Vec<[f32; 2]>,
    rate_scale:usize,
    cursor: usize,
    mode: usize,
    weights: [f32; 4],
    remaining: u32,
    clarity: f32,
    clarity_target: f32,
    clarity_remaining: u32,
    balanced_mix: f32,
    balanced_target: f32,
    balanced_remaining: u32,
    replace_early: f32,
    replace_target: f32,
    replace_remaining: u32,
}

impl Room {
    pub fn new() -> Option<Self> {Self::at_rate(48000)}
    pub fn at_rate(rate:u32)->Option<Self> {
        if !matches!(rate,48000|96000){return None;}
        let rate_scale=rate as usize/48000;
        let mut history = Vec::new();
        history.try_reserve_exact(SIZE*rate_scale).ok()?;
        history.resize(SIZE*rate_scale, [0.0; 2]);
        Some(Self { history, rate_scale, cursor: 0, mode: 0,
            weights: [1.0, 0.0, 0.0, 0.0], remaining: 0,
            clarity: 0.0, clarity_target: 0.0, clarity_remaining: 0,
            balanced_mix:0.0, balanced_target:0.0, balanced_remaining:0,
            replace_early: 0.0, replace_target: 0.0, replace_remaining: 0 })
    }

    /// Retain the original lateral coefficient, with corrected centered
    /// reflections. Smoothly switch between balanced and widened character.
    pub fn set_legacy_large(&mut self, legacy:bool) {
        let target=if legacy {1.0}else{0.0};
        if self.balanced_target!=target {
            self.balanced_target=target;
            self.balanced_remaining=RAMP*self.rate_scale as u32;
        }
    }

    pub fn select(&mut self, mode: usize) {
        if mode < 4 && mode != self.mode {
            self.mode = mode;
            self.remaining = RAMP*self.rate_scale as u32;
        }
    }

    /// Reduce masking by late reflections without boosting any frequency band.
    /// A fixed, linear room response at either settled setting.
    pub fn set_precision(&mut self, enabled: bool) {
        let target = if enabled { 1.0 } else { 0.0 };
        if target != self.clarity_target {
            self.clarity_target = target;
            self.clarity_remaining = RAMP*self.rate_scale as u32;
        }
    }

    /// For an upstream directional early stage, replace the nearest
    /// post-HRTF arrivals; never alter the default room topology.
    pub fn replace_early(&mut self, enabled:bool) {
        self.replace_early_amount(if enabled {1.0} else {0.0});
    }
    pub fn replace_early_amount(&mut self, amount:f32) {
        let target=if amount.is_finite(){amount.clamp(0.0,1.0)}else{0.0};
        if target != self.replace_target {
            self.replace_target = target;
            self.replace_remaining = RAMP*self.rate_scale as u32;
        }
    }

    pub fn settled(&self) -> bool {
        self.remaining == 0 && self.clarity_remaining == 0 && self.replace_remaining == 0 && self.balanced_remaining == 0
    }

    pub fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.cursor = 0;
        self.remaining = 0;
        self.balanced_mix=self.balanced_target;
        self.balanced_remaining=0;
        self.clarity = self.clarity_target;
        self.clarity_remaining = 0;
        self.replace_early = self.replace_target;
        self.replace_remaining = 0;
        self.weights = core::array::from_fn(|i| if i == self.mode { 1.0 } else { 0.0 });
    }

    fn reflection(&self, dry: [f32; 2], taps: &[(usize, f32, f32)]) -> [f32; 2] {
        let mut wet = [0.0; 2];
        let mut energy = 0.0;
        // Size ordering must hold for centered and lateral material, not only
        // for the length of the last reflection. Reduce the over-loud medium
        // room and preserve the early common-mode cues in the large room.
        let reflection_gain = match taps.len() { 4 => 1.8, 7 => 2.2, _ => 3.2 };
        for &(delay, same, cross) in taps {
            // Preserve early directional cues more strongly than the late
            // diffuse field. No transient synthesis, AGC or extra latency.
            // Continuous delay-dependent decay instead of three abrupt bands.
            // Keep the first 15 ms intact, smoothly reduce subsequent energy,
            // and approach -32 dB by 100 ms. No attenuation of the dry signal
            // beyond the existing common energy normalization.
            let t = ((delay as f32 - 720.0) / 4080.0).clamp(0.0, 1.0);
            let smooth = t*t*(3.0-2.0*t);
            let precision_scale = 1.0 - 0.975*smooth;
            let mut reflection_gain = reflection_gain * (1.0 + self.clarity * (precision_scale - 1.0));
            if self.replace_early != 0.0 {
                // Slots before 16 ms are supplied by the directional stage;
                // allow the old tail back smoothly from 16 to 30 ms.
                let t = ((delay as f32 - 768.0) / 672.0).clamp(0.0, 1.0);
                reflection_gain *= 1.0 - self.replace_early * (1.0 - t*t*(3.0-2.0*t));
            }
            let l = self.history[self.cursor.wrapping_sub(delay*self.rate_scale) & (self.history.len()-1)];
            // Slightly different right-ear arrival times avoid a perfectly
            // correlated artificial echo while retaining mirror symmetry in gain.
            let r = self.history[self.cursor.wrapping_sub((delay+23)*self.rate_scale) & (self.history.len()-1)];
            // Preserve centered early reflections but keep their late tail quiet.
            // This is a linear mid/side
            // operation, not a vocal detector; no pumping or extra latency.
            let (same,cross)=if taps.len()==LARGE.len() {
                let voice_t = ((delay as f32 - 720.0) / 720.0).clamp(0.0,1.0);
                let mid=(same+cross)*(1.2-1.05*voice_t*voice_t*(3.0-2.0*voice_t));
                // Strengthen lateral early energy independently of the
                // common-mode voice tail. Continuous taper, no EQ or AGC.
                let side_t=((delay as f32-1440.0)/1440.0).clamp(0.0,1.0);
                let side=(same-cross)*(1.0+(1.0-self.balanced_mix)*1.1*(1.0-side_t*side_t*(3.0-2.0*side_t)));
                ((mid+side)*0.5,(mid-side)*0.5)
            } else { (same,cross) };
            wet[0] += reflection_gain * (same * l[0] + cross * l[1]);
            wet[1] += reflection_gain * (same * r[1] + cross * r[0]);
            energy += reflection_gain * reflection_gain * (same * same + cross * cross);
        }
        // Equal-energy reference for decorrelated signals. Peaks can exceed
        // unity and are handled once by the final output stage, not here.
        let normalization = 1.0 / (1.0_f32 + energy).sqrt();
        [(dry[0] + wet[0]) * normalization, (dry[1] + wet[1]) * normalization]
    }

    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let dry = frame.map(|v| if v.is_finite() { v } else { 0.0 });
            self.history[self.cursor] = dry;
            if self.balanced_remaining != 0 {
                self.balanced_mix+=(self.balanced_target-self.balanced_mix)/self.balanced_remaining as f32;
                self.balanced_remaining-=1;
            }
            if self.clarity_remaining != 0 {
                self.clarity += (self.clarity_target - self.clarity) / self.clarity_remaining as f32;
                self.clarity_remaining -= 1;
            }
            if self.replace_remaining != 0 {
                self.replace_early += (self.replace_target - self.replace_early) / self.replace_remaining as f32;
                self.replace_remaining -= 1;
            }
            if self.remaining != 0 {
                for (i, w) in self.weights.iter_mut().enumerate() {
                    let target = if i == self.mode { 1.0 } else { 0.0 };
                    *w += (target - *w) / self.remaining as f32;
                }
                self.remaining -= 1;
            }
            if self.mode != 0 || self.remaining != 0 {
                let mut out = [dry[0] * self.weights[0], dry[1] * self.weights[0]];
                for (i, taps) in [&SMALL[..], &MEDIUM[..], &LARGE[..]].iter().enumerate() {
                    if self.weights[i + 1] != 0.0 {
                        let wet = self.reflection(dry, taps);
                        out[0] += wet[0] * self.weights[i + 1];
                        out[1] += wet[1] * self.weights[i + 1];
                    }
                }
                *frame = out;
            }
            self.cursor = (self.cursor + 1) & (self.history.len()-1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balanced_room_retains_original_side_coefficient() {
        let mut room=Room::new().unwrap();
        room.set_legacy_large(true);room.select(3);room.reset();
        let mut x=vec![[0.0;2];SIZE];x[0]=[1.0,0.0];room.process(&mut x);
        let e:f32=x[1..].iter().map(|f| f[0]*f[0]+f[1]*f[1]).sum();
        let ratio=e/(x[0][0]*x[0][0]);
        assert!((0.025..0.25).contains(&ratio));
        // Exact coefficient for the first left impulse: same+cross common
        // scaled by 1.2, original difference unchanged.
        let expected=3.2*((0.036+0.032)*1.2+(0.036-0.032))*0.5;
        assert!((x[521][0]/x[0][0]-expected).abs()<1e-6);
    }
    #[test]
    fn early_replacement_removes_close_arrivals_but_keeps_late_taps() {
        let render = |substitute| {
            let mut room = Room::new().unwrap();
            room.select(3);
            room.replace_early(substitute);
            room.reset();
            let mut x = [[0.;2];4096];
            x[0] = [1.,0.];
            room.process(&mut x);
            x
        };
        let original = render(false);
        let replaced = render(true);
        assert!(original[521][0].abs() > 0.01);
        assert_eq!(&replaced[1..768], &[[0.;2];767]);
        assert!((original[1493][0]/original[0][0]-replaced[1493][0]/replaced[0][0]).abs()<1e-6);
        let mut room=Room::new().unwrap();
        room.replace_early(true);
        let mut bypass=[[0.2,0.3];480];
        room.process(&mut bypass);
        assert_eq!(bypass,[[0.2,0.3];480]);
        assert!(room.settled());
    }

    #[test]
    fn native_96_preserves_room_time_and_amplitude() {
        let run=|rate,n| {
            let mut r=Room::at_rate(rate).unwrap();r.select(3);r.set_precision(true);r.reset();
            let mut x=vec![[0.0;2];n];x[0]=[0.5,-0.5];r.process(&mut x);x
        };
        let a=run(48000,SIZE);let b=run(96000,2*SIZE);
        for (i,f) in a.iter().enumerate(){assert_eq!(*f,b[i*2]);assert_eq!(b[i*2+1],[0.0;2]);}
    }
    #[test]
    fn disabled_is_transparent() {
        let mut room = Room::new().unwrap();
        let mut x = [[0.3, -0.7]; 256];
        room.process(&mut x);
        assert_eq!(x, [[0.3, -0.7]; 256]);
    }
    #[test]
    fn profiles_have_distinct_reflections_and_direct_arrival() {
        let mut tails = Vec::new();
        let mut reflected_energy = Vec::new();
        for mode in 1..=3 {
            let mut room = Room::new().unwrap();
            room.select(mode);
            room.reset();
            let mut x = vec![[0.0; 2]; SIZE];
            x[0] = [1.0, 0.0];
            room.process(&mut x);
            assert!(x[0][0] > 0.5);
            assert!(x.iter().all(|f| f.iter().all(|v| v.abs() <= 1.0)));
            assert!(x[1..].iter().any(|f| f[1] != 0.0));
            let e: f32 = x[1..].iter().map(|f| f[0]*f[0]+f[1]*f[1]).sum();
            reflected_energy.push(e/(x[0][0]*x[0][0]));
            tails.push(x.iter().rposition(|f| *f != [0.0; 2]).unwrap());
        }
        assert!(tails[0] < tails[1] && tails[1] < tails[2]);
        assert!(reflected_energy[0] < reflected_energy[1]);
        assert!(reflected_energy[1] < reflected_energy[2]);
        assert!((0.08..0.35).contains(&reflected_energy[2]), "large room energy: {:?}", reflected_energy);
    }
    #[test]
    fn precision_increases_direct_to_late_energy_without_moving_first_arrival() {
        let impulse = |precision| {
            let mut room = Room::new().unwrap();
            room.select(3);
            room.set_precision(precision);
            room.reset();
            let mut x = vec![[0.0; 2]; SIZE];
            x[0] = [0.25, 0.0];
            room.process(&mut x);
            x
        };
        let normal = impulse(false);
        let sharp = impulse(true);
        assert!(sharp[0][0] > normal[0][0]);
        assert_eq!(sharp[0][1], 0.0);
        let energy = |x: &[[f32;2]]| x.iter().map(|f| f[0]*f[0]+f[1]*f[1]).sum::<f32>();
        let late_ratio = |x: &[[f32;2]]| energy(&x[4800..]) / (x[0][0]*x[0][0]);
        assert!(late_ratio(&sharp) < late_ratio(&normal)*0.001);
        assert!((sharp[521][0]/sharp[0][0]-normal[521][0]/normal[0][0]).abs()<1e-6);
        assert!(energy(&sharp[1..1440]) > 0.0);
        let mut room = Room::new().unwrap();
        room.set_precision(true);
        let mut flat = [[0.2,-0.1];480];
        room.process(&mut flat);
        assert!(room.settled());
        assert_eq!(flat, [[0.2,-0.1];480]); // no room, bit-exact bypass
    }

    #[test]
    fn large_room_keeps_centered_voice_dry_and_avoids_strong_late_echoes() {
        let impulse=|right:f32| {
            let mut room=Room::new().unwrap();
            room.select(3); room.reset();
            let mut x=vec![[0.0;2];SIZE]; x[0]=[0.5,right]; room.process(&mut x); x
        };
        let center=impulse(0.5);
        let side=impulse(-0.5);
        let energy=|x:&[[f32;2]]| x.iter().map(|f| f[0]*f[0]+f[1]*f[1]).sum::<f32>();
        let direct=energy(&center[..1]);
        assert!(energy(&center[1..])/direct < 0.12);
        assert!(energy(&center[1..]) < energy(&side[1..])*0.35);
        assert!(center[0][0]>0.43 && center[0][0]==center[0][1]);
        // No individual reflected voice impulse after 30 ms above -34 dB
        // relative to the direct voice (amplitude ratio).
        assert!(center[1440..].iter().flatten().all(|v| v.abs()/center[0][0].abs()<0.02));
    }

    #[test]
    fn large_room_has_more_lateral_early_energy_than_medium_even_in_precision() {
        for precision in [false,true] {
            let ratio=|mode| {
                let mut room=Room::new().unwrap();
                room.select(mode); room.set_precision(precision); room.reset();
                let mut x=vec![[0.0;2];SIZE]; x[0]=[0.5,-0.5]; room.process(&mut x);
                let e=|f:&[[f32;2]]| f.iter().map(|v|v[0]*v[0]+v[1]*v[1]).sum::<f32>();
                e(&x[1..1440])/e(&x[..1])
            };
            assert!(ratio(3)>ratio(2)*1.8,"lateral early energy: large {} medium {}",ratio(3),ratio(2));
        }
    }

    #[test]
    fn size_order_is_monotonic_for_center_side_and_single_ear() {
        for rate in [48000, 96000] {
            for precision in [false, true] {
                for balanced in [false, true] {
                    for right in [0.5, -0.5, 0.0] {
                        let ratio = |mode| {
                            let mut room=Room::at_rate(rate).unwrap();
                            room.set_legacy_large(balanced);
                            room.select(mode); room.set_precision(precision); room.reset();
                            let mut x=vec![[0.0;2];SIZE*(rate/48000) as usize];
                            x[0]=[0.5,right];room.process(&mut x);
                            let e=|f:&[[f32;2]]| f.iter().map(|v|v[0]*v[0]+v[1]*v[1]).sum::<f32>();
                            e(&x[1..])/e(&x[..1])
                        };
                        let (small, medium, large) = (ratio(1),ratio(2),ratio(3));
                        assert!(small < medium && medium < large,
                            "{rate} Hz precision={precision} balanced={balanced} right={right}: {small} {medium} {large}");
                    }
                }
            }
        }
    }

    #[test]
    fn transition_is_bounded_and_reset_clears_history() {
        let mut room = Room::new().unwrap();
        room.select(3);
        let mut x = [[1.0, -1.0]; 480];
        room.process(&mut x[..1]);
        assert!(!room.settled());
        room.process(&mut x[1..]);
        assert!(room.settled());
        room.select(0);
        room.process(&mut x);
        assert!(room.settled());
        room.select(3);
        room.reset();
        let mut silence = [[0.0; 2]; 480];
        room.process(&mut silence);
        assert_eq!(silence, [[0.0; 2]; 480]);
    }
}
