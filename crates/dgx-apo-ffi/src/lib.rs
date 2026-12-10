//! User-mode ABI for the Windows APO. No kernel dependencies.
#![allow(unsafe_code)]

use dgx_dsp::{
    adaptive_expansion::AdaptiveExpansion,
    early_reflections::EarlyReflections,
    eq::{Band, EqPresetBank, SmoothEq, StereoEq},
    headphone_eq::{self, Prepared as HeadphoneEq},
    pipeline::SurroundLayout,
    prepared::{PreparedHeadphone, PROFILE_BYTES},
    room::Room,
    speaker_shifter::{valid_scene, SpeakerShifter},
    true_peak::TruePeak,
    OutputStage,
};
use std::{mem, ptr, slice};

pub struct DgxContext {
    dsp: Option<PreparedHeadphone>,
    alternates: [Option<PreparedHeadphone>; 3],
    alternate_scratch: Vec<[f32; 2]>,
    profile_active: usize,
    profile_next: usize,
    profile_warm: u32,
    profile_ramp: u32,
    channels: usize,
    headphone_eq: Option<HeadphoneEq>,
    headphone_mix: u32,
    headphone_target: u32,
    stereo_output: OutputStage,
    eq: Option<Box<StereoEq>>,
    max_frames: usize,
    makeup: Option<StereoMakeup>,
    live: Option<Box<LiveDsp>>,
    scene: Option<SpeakerShifter>,
    scene_word: u64,
    scene_scratch: Vec<f32>,
    stereo_scratch: Vec<f32>,
    adaptive: AdaptiveExpansion,
    expansion_scratch: Vec<f32>,
    legacy_expansion: bool,
    room: Room,
    directional_room: Option<(EarlyReflections, Vec<f32>)>,
    meter_scene: bool,
    scene_peaks: [f32; 8],
    scene_channels: u32,
    true_peak: TruePeak,
    measured_true_peak: f32,
}

// Linked sample-peak protection, no lookahead or processing allocations.
struct StereoMakeup {
    gain: f32,
    envelope: f32,
    hold: u32,
    limited_frames: u32,
}

impl StereoMakeup {
    const CEILING: f32 = 0.99; // sample peak, not a true-peak guarantee
    const RELEASE: f32 = 0.00010416; // 200 ms at 48 kHz
    const HOLD_FRAMES: u32 = 1440; // 30 ms; avoid tracking individual waveform peaks

    fn new(db: f32) -> Option<Self> {
        if !(0.0..=24.0).contains(&db) {
            return None;
        }
        let gain = 10.0_f32.powf(db / 20.0);
        Some(Self {
            gain,
            envelope: gain,
            hold: 0,
            limited_frames: 0,
        })
    }

    fn reset(&mut self) {
        self.envelope = self.gain;
        self.hold = 0;
        self.limited_frames = 0;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            if !frame[0].is_finite() || !frame[1].is_finite() {
                *frame = [0.0; 2];
                continue;
            }
            let peak = frame[0].abs().max(frame[1].abs());
            let target = if peak * self.gain > Self::CEILING {
                Self::CEILING / peak
            } else {
                self.gain
            };
            if target < self.gain && target <= self.envelope {
                self.envelope = target;
                self.hold = Self::HOLD_FRAMES;
            } else if self.hold != 0 {
                self.hold -= 1;
            } else {
                self.envelope += (target - self.envelope) * Self::RELEASE;
            }
            if self.envelope < self.gain {
                self.limited_frames = self.limited_frames.saturating_add(1);
            }
            for sample in frame {
                *sample = (*sample * self.envelope).clamp(-Self::CEILING, Self::CEILING);
            }
        }
    }
}

const EQ_FREQUENCIES: [f32; 10] = [
    31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const TRANSITION_FRAMES: u32 = 480; // 10 ms at 48 kHz, no lookahead

#[derive(Clone, Copy)]
struct LiveSettings {
    bands: [i8; 10],
    db: usize,
    strength: f32,
}

fn decode_live(packed: u64, _channels: usize) -> Option<LiveSettings> {
    // 0 is the legacy full-HRTF setting; 1..101 encode 0..100%.
    let spatial = (packed >> 56) & 127; // bit 63 disables dynamic limiting
    if spatial > 101 {
        return None;
    }
    let strength = if spatial == 0 {
        1.0
    } else {
        (spatial - 1) as f32 * 0.01
    };
    let mut bands = [0; 10];
    for (i, band) in bands.iter_mut().enumerate() {
        let code = ((packed >> (5 * i)) & 31) as i8;
        if code > 24 {
            return None;
        }
        *band = code - 12;
    }
    let db = ((packed >> 50) & 31) as usize;
    if db > 24 {
        return None;
    }
    if packed & (1 << 55) != 0 {
        return Some(LiveSettings {
            bands: [0; 10],
            db: 0,
            strength: 0.0,
        });
    }
    Some(LiveSettings {
        bands,
        db,
        strength,
    })
}

struct LiveDsp {
    bank: EqPresetBank,
    eq: SmoothEq,
    packed: u64,
    bands: [i8; 10],
    gain_table: [f32; 145],
    front_reference_gain: f32,
    gain: f32,
    target_gain: f32,
    ceiling: f32,
    target_ceiling: f32,
    limiter_mix: f32,
    target_limiter_mix: f32,
    ramp: u32,
    limiter: f32,
    hold: u32,
    downmix_guard: bool,
    direct_mix: f32,
    target_direct_mix: f32,
    active: bool,
    limited_frames: u32,
    block_reduction: f32,
    eq_headroom_db: u32,
}

impl LiveDsp {
    fn new(channels: usize, packed: u64, front_reference_gain: f32) -> Option<Self> {
        let config = decode_live(packed, channels)?;
        let bank = EqPresetBank::new(48000.0, EQ_FREQUENCIES, 1.4)?;
        let eq = SmoothEq::new(bank.select(config.bands)?);
        let gain_table = core::array::from_fn(|i| 10.0_f32.powf((i as f32 - 120.0) / 20.0));
        let active = config.db != 0
            || config.bands != [0; 10]
            || (packed & (1 << 55) == 0 && front_reference_gain > 1.0);
        let headroom = bank.headroom_db(config.bands)?;
        let gain = gain_table[120 + config.db - headroom];
        let ceiling = if active { StereoMakeup::CEILING } else { 1.0 };
        Some(Self {
            bank,
            eq,
            packed,
            bands: config.bands,
            gain_table,
            front_reference_gain,
            gain,
            target_gain: gain,
            ceiling,
            target_ceiling: ceiling,
            limiter_mix: if packed >> 63 == 0 { 1.0 } else { 0.0 },
            target_limiter_mix: if packed >> 63 == 0 { 1.0 } else { 0.0 },
            ramp: 0,
            limiter: 1.0,
            hold: 0,
            downmix_guard: false,
            direct_mix: 1.0 - config.strength,
            target_direct_mix: 1.0 - config.strength,
            active,
            limited_frames: 0,
            block_reduction: 0.0,
            eq_headroom_db: headroom as u32,
        })
    }

    // Audio-thread only; an overlapping EQ transition is retried next buffer.
    // All coefficient and gain calculations were completed at preparation.
    fn update(&mut self, channels: usize, packed: u64) -> bool {
        if self.packed == packed {
            return true;
        }
        let Some(config) = decode_live(packed, channels) else {
            return false;
        };
        if self.eq.is_transitioning() {
            return true;
        }
        if config.bands != self.bands {
            let Some(target) = self.bank.select(config.bands) else {
                return false;
            };
            if !self.eq.transition(target, TRANSITION_FRAMES) {
                return true;
            }
            self.bands = config.bands;
        }
        self.active = config.db != 0
            || config.bands != [0; 10]
            || (packed & (1 << 55) == 0 && self.front_reference_gain > 1.0);
        let Some(headroom) = self.bank.headroom_db(config.bands) else {
            return false;
        };
        self.eq_headroom_db = headroom as u32;
        self.target_gain = self.gain_table[120 + config.db - headroom];
        self.target_ceiling = if self.active {
            StereoMakeup::CEILING
        } else {
            1.0
        };
        self.target_limiter_mix = if packed >> 63 == 0 { 1.0 } else { 0.0 };
        self.target_direct_mix = 1.0 - config.strength;
        self.ramp = TRANSITION_FRAMES;
        self.packed = packed;
        true
    }

    fn bypass(&self) -> bool {
        // Even at neutral settings, a 5.1/7.1 matrix can exceed full scale.
        !self.downmix_guard
            && !self.active
            && !self.eq.is_transitioning()
            && self.ramp == 0
            && self.limiter >= 0.99999
    }

    fn reset(&mut self) {
        self.eq.reset();
        self.gain = self.target_gain;
        self.ceiling = self.target_ceiling;
        self.limiter_mix = self.target_limiter_mix;
        self.ramp = 0;
        self.limiter = 1.0;
        self.hold = 0;
        self.downmix_guard = false;
        self.direct_mix = self.target_direct_mix;
        self.limited_frames = 0;
        self.block_reduction = 0.0;
    }

    // Mix in a conventional non-spatial downmix, keeping the binaural history
    // running. The same 10 ms control ramp is used in both paths.
    fn mix_direct(&mut self, input: &[f32], output: &mut [[f32; 2]], channels: usize) {
        // Latch for the whole block: the dry ramp may reach zero halfway through it.
        self.downmix_guard =
            channels > 2 && (self.direct_mix != 0.0 || self.target_direct_mix != 0.0);
        // Restore measured frontal reference level with one fixed scalar.
        // Direct remains independent; no per-ear or per-content normalization.
        for frame in output.iter_mut() {
            for sample in frame {
                *sample *= self.front_reference_gain;
            }
        }
        if self.direct_mix == 0.0 && self.target_direct_mix == 0.0 {
            return;
        }
        let mut left = self.ramp;
        for (frame, stereo) in input.chunks_exact(channels).zip(output.iter_mut()) {
            if left != 0 {
                self.direct_mix += (self.target_direct_mix - self.direct_mix) / left as f32;
                left -= 1;
            }
            let direct = downmix(frame);
            if self.direct_mix == 1.0 {
                // Floating-point interpolation at unity can still differ by
                // an ULP. A settled Direct path takes the dry sample itself.
                *stereo = direct;
            } else if self.direct_mix != 0.0 {
                for (sample, dry) in stereo.iter_mut().zip(direct) {
                    *sample += (dry - *sample) * self.direct_mix;
                }
            }
        }
    }

    #[cfg(test)]
    fn process(&mut self, frames: &mut [[f32; 2]]) {
        self.process_with_room(frames, false);
    }

    fn process_with_room(&mut self, frames: &mut [[f32; 2]], room_active: bool) {
        self.block_reduction = 0.0;
        if self.bypass() && !room_active {
            return;
        }
        if self.bands != [0; 10] || self.eq.is_transitioning() {
            self.eq.process(frames);
        }
        for frame in frames {
            let transitioning = self.ramp != 0;
            if transitioning {
                let left = self.ramp as f32;
                self.gain += (self.target_gain - self.gain) / left;
                self.ceiling += (self.target_ceiling - self.ceiling) / left;
                self.limiter_mix += (self.target_limiter_mix - self.limiter_mix) / left;
                self.ramp -= 1;
            }
            if !frame[0].is_finite() || !frame[1].is_finite() {
                *frame = [0.0; 2];
                continue;
            }
            let protect = self.active || transitioning || room_active || self.downmix_guard;
            let peak = frame[0].abs().max(frame[1].abs()) * self.gain;
            let ceiling = if room_active {
                self.ceiling.min(StereoMakeup::CEILING)
            } else {
                self.ceiling
            };
            let target = if protect && peak > ceiling {
                ceiling / peak
            } else {
                1.0
            };
            if target < 1.0 && target <= self.limiter {
                self.limiter = target;
                self.hold = StereoMakeup::HOLD_FRAMES;
            } else if self.hold != 0 {
                self.hold -= 1;
            } else {
                self.limiter += (target - self.limiter) * StereoMakeup::RELEASE;
            }
            if self.limiter < 0.99999 && self.limiter_mix > 0.0 {
                self.limited_frames = self.limited_frames.saturating_add(1);
            } else if target == 1.0 {
                self.limiter = 1.0;
            }
            let applied = 1.0 + (self.limiter - 1.0) * self.limiter_mix;
            self.block_reduction = self.block_reduction.max((1.0 - applied).clamp(0.0, 1.0));
            // Off means no dynamic gain reduction. Final hard saturation is
            // still necessary; excessive input then clips rather than pumps.
            let final_ceiling = ceiling + (1.0 - ceiling) * (1.0 - self.limiter_mix);
            for sample in frame {
                let value = *sample * self.gain * applied;
                *sample = if protect {
                    value.clamp(-final_ceiling, final_ceiling)
                } else {
                    value.clamp(-1.0, 1.0)
                };
            }
        }
    }
}

// WAVEFORMATEXTENSIBLE canonical order: FL FR FC LFE BL BR [SL SR].
// Preserve FL/FR at unity, keeping the relative center/LFE/surround
// coefficients. The final output stage protects against actual overload.
fn downmix(frame: &[f32]) -> [f32; 2] {
    const SURROUND: f32 = core::f32::consts::FRAC_1_SQRT_2;
    let clean = |i: usize| {
        let v = frame[i];
        if v.is_finite() {
            v.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    };
    if frame.len() == 2 {
        return [clean(0), clean(1)];
    }
    let center = SURROUND * clean(2) + 0.5 * clean(3);
    let mut left = clean(0) + center + SURROUND * clean(4);
    let mut right = clean(1) + center + SURROUND * clean(5);
    if frame.len() == 8 {
        left += SURROUND * clean(6);
        right += SURROUND * clean(7);
    }
    [left, right]
}

fn aligned<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// Prepare outside the audio callback. Copies profile and EQ settings.
/// # Safety
/// Profile must be readable for profile_len bytes; gains for ten f32 values.
/// All pointers must remain valid during this call.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_create(
    rate: u32,
    channels: u32,
    mask: u32,
    max_frames: u32,
    profile: *const u8,
    profile_len: usize,
    gains: *const f32,
    headroom_db: f32,
) -> *mut DgxContext {
    if rate != 48000 || !aligned(gains) || !(1..=16384).contains(&max_frames) {
        return ptr::null_mut();
    }
    let gains = unsafe { slice::from_raw_parts(gains, 10) };
    let frequencies = [
        31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
    ];
    let bands = core::array::from_fn(|i| Band {
        hz: frequencies[i],
        q: 1.4,
        db: gains[i],
    });
    let Some(stereo_output) = OutputStage::new(headroom_db) else {
        return ptr::null_mut();
    };
    let Some(eq) = StereoEq::new(rate as f32, bands) else {
        return ptr::null_mut();
    };
    let eq = gains.iter().any(|&db| db != 0.0).then(|| Box::new(eq));
    let native_stereo = channels == 2 && mask == 3;
    let dsp = if native_stereo && profile.is_null() && profile_len == 0 {
        None // legacy standalone stereo-only callers
    } else {
        if profile_len != PROFILE_BYTES || profile.is_null() {
            return ptr::null_mut();
        }
        let layout = if native_stereo {
            Some(SurroundLayout::SevenOne)
        } else {
            SurroundLayout::from_windows_mask(channels as usize, mask)
        };
        let Some(layout) = layout else {
            return ptr::null_mut();
        };
        let profile = unsafe { slice::from_raw_parts(profile, profile_len) };
        let flat = bands.map(|band| Band { db: 0.0, ..band });
        let Some(dsp) = PreparedHeadphone::new(rate, layout, profile, flat, headroom_db) else {
            return ptr::null_mut();
        };
        Some(dsp)
    };
    let makeup = eq.as_ref().and_then(|_| StereoMakeup::new(0.0));
    let render_channels = if native_stereo && dsp.is_some() {
        8
    } else {
        channels as usize
    };
    let scene = SpeakerShifter::new(render_channels);
    let mut stereo_scratch = Vec::new();
    if native_stereo && dsp.is_some() {
        let count = max_frames as usize * 8;
        if stereo_scratch.try_reserve_exact(count).is_err() {
            return ptr::null_mut();
        }
        stereo_scratch.resize(count, 0.0);
    }
    let mut expansion_scratch = Vec::new();
    // Reserve for both stereo and eight-channel graphs. Compatibility
    // mode detects front-only material even when Windows has padded it.
    if render_channels == 8 && dsp.is_some() {
        let count = max_frames as usize * 8;
        if expansion_scratch.try_reserve_exact(count).is_err() {
            return ptr::null_mut();
        }
        expansion_scratch.resize(count, 0.0);
    }
    let Some(room) = Room::new() else {
        return ptr::null_mut();
    };
    let mut scene_scratch = Vec::new();
    if scene.is_some() {
        let count = max_frames as usize * render_channels;
        if scene_scratch.try_reserve_exact(count).is_err() {
            return ptr::null_mut();
        }
        scene_scratch.resize(count, 0.0);
    }
    Box::into_raw(Box::new(DgxContext {
        dsp,
        alternates: [None, None, None],
        alternate_scratch: Vec::new(),
        profile_active: 0,
        profile_next: 0,
        profile_warm: 0,
        profile_ramp: 0,
        channels: channels as usize,
        headphone_eq: None,
        headphone_mix: 0,
        headphone_target: TRANSITION_FRAMES,
        stereo_output,
        eq,
        max_frames: max_frames as usize,
        makeup,
        live: None,
        scene,
        scene_word: 0,
        scene_scratch,
        stereo_scratch,
        adaptive: AdaptiveExpansion::new(),
        expansion_scratch,
        legacy_expansion: false,
        room,
        directional_room: None,
        meter_scene: false,
        scene_peaks: [0.0; 8],
        scene_channels: 0,
        true_peak: TruePeak::new(),
        measured_true_peak: 0.0,
    }))
}

/// Bounded, versioned by this function name, with fixed-width C representation.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DgxHeadphoneBand {
    kind: u32, // 0 peak, 1 low shelf, 2 high shelf
    hz: f32,
    gain_db: f32,
    q: f32,
}
fn decode_headphone_band(x: DgxHeadphoneBand) -> Option<headphone_eq::Band> {
    let kind = match x.kind {
        0 => headphone_eq::Kind::Peak,
        1 => headphone_eq::Kind::LowShelf,
        2 => headphone_eq::Kind::HighShelf,
        _ => return None,
    };
    Some(headphone_eq::Band {
        kind,
        hz: f64::from(x.hz),
        db: f64::from(x.gain_db),
        q: f64::from(x.q),
    })
}

/// Prepare a correction off the audio thread, only during exclusive setup.
/// Both zero counts disable it. On failure, keep the previous preparation.
/// # Safety
/// Caller owns a valid context with processing stopped. Nonempty arrays
/// must be valid and readable for their stated count, disjoint from context.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_prepare_headphone_eq_v1(
    context: *mut DgxContext,
    left: *const DgxHeadphoneBand,
    nl: u32,
    right: *const DgxHeadphoneBand,
    nr: u32,
    amount: u32,
) -> i32 {
    if !aligned(context)
        || nl > 12
        || nr > 12
        || amount > 100
        || (nl > 0 && !aligned(left))
        || (nr > 0 && !aligned(right))
    {
        return -1;
    }
    let coeff = |ptr: *const DgxHeadphoneBand, n: u32| -> Option<Vec<headphone_eq::Band>> {
        if n == 0 {
            return Some(Vec::new());
        }
        unsafe { slice::from_raw_parts(ptr, n as usize) }
            .iter()
            .copied()
            .map(decode_headphone_band)
            .collect()
    };
    let (Some(l), Some(r)) = (coeff(left, nl), coeff(right, nr)) else {
        return -1;
    };
    let Ok(prepared) = HeadphoneEq::new(48000, &l, &r, amount as u8) else {
        return -1;
    };
    let ctx = unsafe { &mut *context };
    ctx.headphone_eq = if prepared.attenuation_db() == 0. {
        None
    } else {
        Some(prepared)
    };
    ctx.headphone_mix = 0;
    ctx.headphone_target = TRANSITION_FRAMES;
    0
}

/// Change the wet/dry strength of a prepared full correction, without allocation.
/// # Safety
/// Exclusively owned context, on audio processing owner.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_set_headphone_strength_v1(
    context: *mut DgxContext,
    amount: u32,
) -> i32 {
    if !aligned(context) || amount > 100 {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    if amount != 0 && ctx.headphone_eq.is_none() {
        return -1;
    }
    ctx.headphone_target = TRANSITION_FRAMES * amount / 100;
    0
}

/// Enable a bounded gain stage after DSP, before streaming only.
/// # Safety
/// Context must be a live, exclusively owned handle. No concurrent processing.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_set_makeup_gain(context: *mut DgxContext, db: f32) -> i32 {
    if !aligned(context) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    if db == 0.0 && ctx.eq.is_none() {
        ctx.makeup = None;
        return 0;
    }
    let Some(makeup) = StereoMakeup::new(db) else {
        return -1;
    };
    ctx.makeup = Some(makeup);
    0
}

/// Prepare live EQ/gain/bypass controls at graph lock, outside the audio thread.
/// # Safety
/// Exclusively owned valid context; no concurrent calls.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_enable_live(context: *mut DgxContext, packed: u64) -> i32 {
    if !aligned(context) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    let reference = ctx
        .dsp
        .as_ref()
        .map_or(1.0, PreparedHeadphone::front_reference_gain);
    let Some(live) = LiveDsp::new(ctx.channels, packed, reference) else {
        return -1;
    };
    ctx.live = Some(Box::new(live));
    ctx.eq = None;
    ctx.makeup = None;
    0
}

/// Apply the atomic control snapshot at a block boundary; no I/O, allocation,
/// locks, or coefficient calculation. Only the processing owner calls this.
/// # Safety
/// Exclusively owned valid context; no concurrent calls.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_update_live(context: *mut DgxContext, packed: u64) -> i32 {
    if !aligned(context) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    let Some(live) = &mut ctx.live else {
        return -1;
    };
    if live.update(ctx.channels, packed) {
        0
    } else {
        -1
    }
}

/// Return the actual settled snapshot, not merely the requested snapshot.
/// Call after a successful non-empty audio block, on the processing owner.
/// # Safety
/// Exclusively owned valid context; no concurrent calls.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_live_settled(context: *const DgxContext) -> u64 {
    if !aligned(context) {
        return u64::MAX;
    }
    let ctx = unsafe { &*context };
    ctx.live.as_ref().map_or(u64::MAX, |live| {
        if live.ramp == 0 && !live.eq.is_transitioning() {
            live.packed
        } else {
            u64::MAX
        }
    })
}

/// Prepare a second measured HRTF outside the callback. Same 48 kHz layout.
/// # Safety
/// Exclusively owned context before streaming, profile valid for len bytes.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_prepare_alternate(
    context: *mut DgxContext,
    profile: *const u8,
    len: usize,
) -> i32 {
    unsafe { dgx_apo_prepare_profile(context, 1, profile, len) }
}

/// Add a measured anatomical profile, slot 1..=3. Control-thread only.
/// # Safety
/// Exclusively owned context before enabling live processing; profile valid for len bytes.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_prepare_profile(
    context: *mut DgxContext,
    index: u32,
    profile: *const u8,
    len: usize,
) -> i32 {
    if !aligned(context) || profile.is_null() || len != PROFILE_BYTES || !(1..=3).contains(&index) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    let slot = index as usize - 1;
    if ctx.live.is_some() || ctx.alternates[slot].is_some() {
        return -1;
    }
    let Some(primary) = ctx.dsp.as_ref() else {
        return -1;
    };
    let layout = if primary.channels() == 6 {
        SurroundLayout::FiveOne
    } else {
        SurroundLayout::SevenOne
    };
    let flat = [Band {
        hz: 1000.0,
        q: 1.0,
        db: 0.0,
    }; 10];
    let data = unsafe { slice::from_raw_parts(profile, len) };
    let Some(alternate) = PreparedHeadphone::new(48000, layout, data, flat, 0.0) else {
        return -1;
    };
    if ctx.alternate_scratch.is_empty() {
        if ctx
            .alternate_scratch
            .try_reserve_exact(ctx.max_frames)
            .is_err()
        {
            return -1;
        }
        ctx.alternate_scratch.resize(ctx.max_frames, [0.0; 2]);
    }
    ctx.alternates[slot] = Some(alternate);
    0
}

/// Opt into the experimental early/late room in a prepared live graph.
/// This only prepares the model; the existing room selector enables it.
/// # Safety
/// Exclusive context ownership off the audio callback, before enabling live DSP.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_prepare_directional_room_v1(
    context: *mut DgxContext,
    gain: f32,
) -> i32 {
    if !aligned(context) || !(0.5..=2.).contains(&gain) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    if ctx.live.is_some() || ctx.directional_room.is_some() {
        return -1;
    }
    let Some(dsp) = ctx.dsp.as_ref() else {
        return -1;
    };
    let Some(model) = EarlyReflections::with_gain(dsp.channels(), gain) else {
        return -1;
    };
    let wanted = ctx.max_frames * dsp.channels();
    let mut buffer = Vec::new();
    if buffer.try_reserve_exact(wanted).is_err() {
        return -1;
    }
    buffer.resize(wanted, 0.);
    ctx.directional_room = Some((model, buffer));
    0
}

/// Restore original 0.1.25 room character before enabling live processing.
/// # Safety
/// Exclusively owned context before enabling live processing.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_set_room_character_v1(
    context: *mut DgxContext,
    legacy: u32,
) -> i32 {
    if !aligned(context) || legacy > 1 {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    if ctx.live.is_some() || ctx.directional_room.is_some() {
        return -1;
    }
    ctx.room.set_legacy_large(legacy == 1);
    0
}

/// Configure expansion policy before streaming. 0 = strict native stereo
/// with bass protection; 1 = original full-band adaptive 0.1.25 policy.
/// # Safety
/// Exclusively owned context before enabling live processing.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_set_expansion_policy_v1(
    context: *mut DgxContext,
    legacy: u32,
) -> i32 {
    if !aligned(context) || legacy > 1 {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    if ctx.live.is_some() {
        return -1;
    }
    ctx.legacy_expansion = legacy == 1;
    ctx.adaptive.set_legacy_full_band(ctx.legacy_expansion);
    0
}

/// Update the independent virtual-speaker word at a block boundary.
/// No heap allocation or device/registry I/O.
/// # Safety
/// Exclusively owned valid context; no concurrent calls.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_update_scene(context: *mut DgxContext, word: u64) -> i32 {
    const SPEAKER_MASK: u64 = (1 << 58) - 1;
    if !aligned(context) || !valid_scene(word & SPEAKER_MASK) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    let target = (word >> 62) as usize;
    if target != 0 && (ctx.alternates[target - 1].is_none() || ctx.live.is_none()) {
        return -1;
    }
    if let Some(scene) = &mut ctx.scene {
        if !scene.update(word & SPEAKER_MASK & !(1 << 57)) {
            return -1;
        }
    }
    // Finish an existing crossfade before accepting another target. At
    // most two FIR engines execute, even during rapid repeated requests.
    if ctx.profile_active == ctx.profile_next && target != ctx.profile_active {
        if target == 0 {
            if let Some(d) = &mut ctx.dsp {
                d.reset();
            }
        } else if let Some(d) = &mut ctx.alternates[target - 1] {
            d.reset();
        }
        ctx.profile_next = target;
        ctx.profile_warm = 512;
        ctx.profile_ramp = TRANSITION_FRAMES;
    }
    ctx.adaptive.set_enabled(
        !ctx.expansion_scratch.is_empty()
            && (ctx.channels == 2 || ctx.legacy_expansion)
            && word & (1 << 57) != 0,
    );
    ctx.scene_word = word;
    0
}

/// Return the settled scene snapshot or UINT64_MAX during a transition.
/// A native stereo graph records settings but does not apply the 5.1/7.1 shifter.
/// # Safety
/// Exclusively owned valid context; no concurrent calls.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_scene_settled(context: *const DgxContext) -> u64 {
    if !aligned(context) {
        return u64::MAX;
    }
    let ctx = unsafe { &*context };
    if ctx.profile_active != (ctx.scene_word >> 62) as usize
        || ctx.profile_warm != 0
        || ctx.profile_ramp != 0
        || !ctx.adaptive.settled()
        || !ctx.room.settled()
        || ctx
            .directional_room
            .as_ref()
            .is_some_and(|(m, _)| !m.settled())
        || ctx
            .scene
            .as_ref()
            .is_some_and(|scene| scene.settled().is_none())
    {
        u64::MAX
    } else {
        ctx.scene_word
    }
}

/// Enable scene peak telemetry on the audio owner; no allocation or I/O.
/// # Safety
/// Context must be exclusively owned and valid.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_set_scene_metering(context: *mut DgxContext, enabled: u32) {
    if aligned(context) {
        let ctx = unsafe { &mut *context };
        if ctx.meter_scene != (enabled != 0) {
            ctx.true_peak.reset();
            ctx.measured_true_peak = 0.0;
        }
        ctx.meter_scene = enabled != 0;
    }
}
/// Copy eight measured post-matrix peaks and return the actual virtual count.
/// # Safety
/// Context must be exclusively owned; peaks must be writable for eight floats.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_scene_peaks(context: *const DgxContext, peaks: *mut f32) -> u32 {
    if !aligned(context) || !aligned(peaks) {
        return 0;
    }
    let ctx = unsafe { &*context };
    unsafe {
        ptr::copy_nonoverlapping(ctx.scene_peaks.as_ptr(), peaks, 8);
    }
    ctx.scene_channels
}

/// Three scalar metrics: linear true peak, limiter gain loss fraction, and EQ headroom in dB.
/// # Safety
/// Context exclusively owned; values writable for three f32s.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_quality_metrics(context: *const DgxContext, values: *mut f32) {
    if !aligned(context) || !aligned(values) {
        return;
    }
    let ctx = unsafe { &*context };
    unsafe {
        *values = ctx.measured_true_peak;
        *values.add(1) = ctx.live.as_ref().map_or(0.0, |l| l.block_reduction);
        *values.add(2) = ctx.live.as_ref().map_or(0.0, |l| l.eq_headroom_db as f32);
    }
}

/// Read gain-reduction telemetry from the processing owner or after streaming has stopped.
/// # Safety
/// Context must be a live, exclusively owned handle. No concurrent processing.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_limited_frames(context: *const DgxContext) -> u32 {
    if !aligned(context) {
        return 0;
    }
    let ctx = unsafe { &*context };
    if let Some(live) = &ctx.live {
        live.limited_frames
    } else {
        ctx.makeup.as_ref().map_or(0, |stage| stage.limited_frames)
    }
}

/// One call per buffer. Returns overload count, or -1 on invalid arguments.
/// # Safety
/// Context must be a live handle from create, exclusively owned by caller.
/// Input must be initialized and readable; output may be uninitialized but
/// must be writable. Both buffers must be disjoint from context and each
/// other. No concurrent processing, destruction or mutation of the context.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_process(
    context: *mut DgxContext,
    input: *const f32,
    output: *mut f32,
    frames: u32,
) -> i32 {
    if !aligned(context) {
        return -1;
    }
    if frames == 0 {
        return 0;
    }
    if !aligned(input) || !aligned(output) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    let frames = frames as usize;
    if frames > ctx.max_frames {
        return -1;
    }
    let in_len = frames * ctx.channels;
    let out_len = frames * 2;
    let Some(in_end) = (input as usize).checked_add(in_len * mem::size_of::<f32>()) else {
        return -1;
    };
    let Some(out_end) = (output as usize).checked_add(out_len * mem::size_of::<f32>()) else {
        return -1;
    };
    if (input as usize) < out_end && (output as usize) < in_end {
        return -1;
    }
    // The host may supply uninitialized output storage. Initialize it before
    // forming a Rust reference to f32 values; no allocation or lock is used.
    unsafe { ptr::write_bytes(output, 0, out_len) };
    let input = unsafe { slice::from_raw_parts(input, in_len) };
    let output = unsafe { slice::from_raw_parts_mut(output.cast::<[f32; 2]>(), frames) };
    let use_spatial = ctx.channels != 2 || ctx.live.is_some();
    ctx.scene_peaks.fill(0.0);
    ctx.scene_channels = 0;
    let overloads = if let Some(dsp) = ctx.dsp.as_mut().filter(|_| use_spatial) {
        let render_input = if ctx.channels == 2 {
            let scratch = &mut ctx.stereo_scratch[..frames * 8];
            for (src, dst) in input.chunks_exact(2).zip(scratch.chunks_exact_mut(8)) {
                dst.fill(0.0);
                dst[..2].copy_from_slice(src);
            }
            &scratch[..]
        } else {
            input
        };
        let expanded_input = if !ctx.adaptive.bypass() && dsp.channels() == 8 {
            let scratch = &mut ctx.expansion_scratch[..render_input.len()];
            if !ctx.adaptive.process(render_input, scratch) {
                return -1;
            }
            &scratch[..]
        } else {
            render_input
        };
        let spatial_input = if let Some(scene) = &mut ctx.scene {
            if scene.bypass() {
                expanded_input
            } else {
                let scratch = &mut ctx.scene_scratch[..expanded_input.len()];
                if !scene.process(expanded_input, scratch) {
                    return -1;
                }
                scratch
            }
        } else {
            expanded_input
        };
        if ctx.meter_scene {
            let n = dsp.channels();
            ctx.scene_channels = n as u32;
            for frame in spatial_input.chunks_exact(n) {
                for (peak, &v) in ctx.scene_peaks.iter_mut().zip(frame) {
                    if v.is_finite() {
                        *peak = peak.max(v.abs());
                    }
                }
            }
        }
        let direct = ctx
            .live
            .as_ref()
            .is_some_and(|live| live.packed & (1 << 55) != 0);
        let room_mode = if direct {
            0
        } else {
            ((ctx.scene_word >> 58) & 3) as usize
        };
        // At zero HRTF strength, the upstream directional path is entirely
        // inaudible. Do not remove the audible post-HRTF room arrivals.
        let spatial_strength = ctx.live.as_ref().map_or(0.0, |l| 1.0 - l.target_direct_mix);
        let directional =
            room_mode != 0 && spatial_strength > 0.0 && ctx.directional_room.is_some();
        let spatial_input = if let Some((early, buffer)) = &mut ctx.directional_room {
            let buffer = &mut buffer[..spatial_input.len()];
            buffer.copy_from_slice(spatial_input);
            early.set_enabled(directional);
            if !early.process(buffer) {
                return -1;
            }
            &buffer[..]
        } else {
            spatial_input
        };
        let overloads = if ctx.live.is_some() {
            let reference = dsp.front_reference_gain();
            let active = ctx.profile_active;
            let next = ctx.profile_next;
            // Relative reference level is fixed per profile and shared by
            // both ears. No normalization from individual audio blocks.
            if active == 0 {
                if !dsp.process_unclipped(spatial_input, output) {
                    return -1;
                }
            } else {
                let Some(engine) = &mut ctx.alternates[active - 1] else {
                    return -1;
                };
                if !engine.process_unclipped(spatial_input, output) {
                    return -1;
                }
                let ratio = engine.front_reference_gain() / reference;
                for f in output.iter_mut() {
                    for v in f {
                        *v *= ratio;
                    }
                }
            }
            if next != active {
                let other = &mut ctx.alternate_scratch[..frames];
                let engine = if next == 0 {
                    &mut *dsp
                } else {
                    let Some(e) = &mut ctx.alternates[next - 1] else {
                        return -1;
                    };
                    e
                };
                if !engine.process_unclipped(spatial_input, other) {
                    return -1;
                }
                let ratio = engine.front_reference_gain() / reference;
                for (a, b) in output.iter_mut().zip(other.iter()) {
                    let mix = if ctx.profile_warm != 0 {
                        ctx.profile_warm -= 1;
                        0.0
                    } else if ctx.profile_ramp != 0 {
                        ctx.profile_ramp -= 1;
                        1.0 - ctx.profile_ramp as f32 / TRANSITION_FRAMES as f32
                    } else {
                        1.0
                    };
                    for (v, w) in a.iter_mut().zip(b) {
                        *v += (*w * ratio - *v) * mix;
                    }
                }
                if ctx.profile_warm == 0 && ctx.profile_ramp == 0 {
                    ctx.profile_active = next;
                }
            }
            0 // final output stage owns overload protection
        } else {
            let Some(n) = dsp.process(spatial_input, output) else {
                return -1;
            };
            n
        };
        if let Some(live) = &mut ctx.live {
            live.mix_direct(input, output, ctx.channels);
        }
        ctx.room.select(room_mode);
        ctx.room
            .replace_early_amount(if directional { spatial_strength } else { 0.0 });
        ctx.room
            .set_precision(!direct && ctx.scene_word & (1 << 61) != 0);
        ctx.room.process(output);
        overloads
    } else {
        ctx.room.select(0);
        for (frame, stereo) in input.as_chunks::<2>().0.iter().zip(output.iter_mut()) {
            *stereo = *frame;
        }
        if ctx.live.as_ref().is_some_and(|live| live.bypass()) {
            0
        } else {
            ctx.stereo_output.process(output)
        }
    };
    let mut correction_active = false;
    if let Some(eq) = &mut ctx.headphone_eq {
        let direct = ctx.live.as_ref().is_some_and(|l| l.packed & (1 << 55) != 0);
        let target = if direct { 0 } else { ctx.headphone_target };
        // Advance the blend per sample, so callback size cannot change its duration.
        // Keep the correction history warm while the dry signal passes unchanged.
        correction_active = ctx.headphone_mix != 0 || target != 0;
        for frame in output.iter_mut() {
            if ctx.headphone_mix < target {
                ctx.headphone_mix += 1;
            } else if ctx.headphone_mix > target {
                ctx.headphone_mix -= 1;
            }
            let mut wet = *frame;
            eq.process(std::slice::from_mut(&mut wet));
            if ctx.headphone_mix == TRANSITION_FRAMES {
                *frame = wet;
            } else if ctx.headphone_mix != 0 {
                let t = ctx.headphone_mix as f32 / TRANSITION_FRAMES as f32;
                for (dry, w) in frame.iter_mut().zip(wet) {
                    *dry += t * (w - *dry);
                }
            }
        }
    }
    if let Some(live) = &mut ctx.live {
        let room_active = ctx.scene_word & (3 << 58) != 0 && live.packed & (1 << 55) == 0;
        live.process_with_room(
            output,
            room_active || !ctx.room.settled() || correction_active,
        );
    } else {
        if let Some(eq) = &mut ctx.eq {
            eq.process(output);
        }
        if let Some(stage) = &mut ctx.makeup {
            stage.process(output);
        }
    }
    // Room energy normalization may allow peaks above unity; keep one final
    // protection boundary even with an otherwise inactive live DSP.
    for frame in output.iter_mut() {
        for v in frame {
            *v = v.clamp(-1.0, 1.0);
        }
    }
    if ctx.meter_scene
        && (ctx.scene_channels == 0 || ctx.live.as_ref().is_some_and(|l| l.direct_mix >= 0.99999))
    {
        ctx.scene_peaks.fill(0.0);
        ctx.scene_channels = 2;
        for frame in output.iter() {
            for (p, &v) in ctx.scene_peaks.iter_mut().zip(frame) {
                if v.is_finite() {
                    *p = p.max(v.abs());
                }
            }
        }
    }
    ctx.measured_true_peak = if ctx.meter_scene {
        ctx.true_peak.measure(output)
    } else {
        0.0
    };
    overloads as i32
}

/// Clear history without allocation. The processing thread must be stopped.
/// # Safety
/// Context must be a live, exclusively owned handle from create.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_reset(context: *mut DgxContext) -> i32 {
    if !aligned(context) {
        return -1;
    }
    let ctx = unsafe { &mut *context };
    if let Some(dsp) = &mut ctx.dsp {
        dsp.reset();
    }
    for alternate in ctx.alternates.iter_mut().flatten() {
        alternate.reset();
    }
    ctx.profile_active = (ctx.scene_word >> 62) as usize;
    ctx.profile_next = ctx.profile_active;
    ctx.profile_ramp = 0;
    ctx.profile_warm = 0;
    if let Some(scene) = &mut ctx.scene {
        scene.reset();
    }
    ctx.room.reset();
    if let Some((early, _)) = &mut ctx.directional_room {
        early.reset();
    }
    ctx.adaptive.reset();
    ctx.true_peak.reset();
    ctx.measured_true_peak = 0.0;
    if let Some(eq) = &mut ctx.headphone_eq {
        eq.reset();
    }
    ctx.headphone_mix = 0;
    if let Some(eq) = &mut ctx.eq {
        eq.reset();
    }
    if let Some(stage) = &mut ctx.makeup {
        stage.reset();
    }
    if let Some(live) = &mut ctx.live {
        live.reset();
    }
    0
}

/// Destroy only after the audio engine has stopped calling process.
/// # Safety
/// Non-null handle must come from create and must not have been destroyed.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_destroy(context: *mut DgxContext) {
    if !context.is_null() {
        drop(unsafe { Box::from_raw(context) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headphone_eq_keeps_each_multichannel_source_rendering() {
        let gains = [0.0; 10];
        let b = [DgxHeadphoneBand {
            kind: 0,
            hz: 733.,
            gain_db: 1.5,
            q: 1.,
        }];
        let mut profile = vec![0u8; PROFILE_BYTES];
        for ch in 0..8 {
            for ear in 0..2 {
                let peak = if ear == ch % 2 { 0.5_f64 } else { 0.16_f64 };
                let start = (ch * 2 + ear) * 4096;
                profile[start..start + 8].copy_from_slice(&peak.to_le_bytes());
            }
        }
        let frames = 1536usize;
        for (n, mask) in [(6usize, 0x3f), (8usize, 0x63f)] {
            unsafe {
                let ctx = dgx_apo_create(
                    48000,
                    n as u32,
                    mask,
                    frames as u32,
                    profile.as_ptr(),
                    profile.len(),
                    gains.as_ptr(),
                    0.,
                );
                assert!(!ctx.is_null());
                assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
                assert_eq!(
                    dgx_apo_prepare_headphone_eq_v1(ctx, b.as_ptr(), 1, b.as_ptr(), 1, 50),
                    0
                );
                let mut out = vec![0.0; frames * 2];
                for channel in 0..n {
                    let mut input = vec![0.0; frames * n];
                    for i in 0..frames {
                        input[i * n + channel] =
                            0.03 * (std::f32::consts::TAU * 733. * i as f32 / 48000.).sin();
                    }
                    let _ = dgx_apo_reset(ctx);
                    assert!(
                        dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), frames as u32) >= 0
                    );
                    let rms = |e: usize| {
                        out[1024 * 2..]
                            .chunks_exact(2)
                            .map(|p| f64::from(p[e]).powi(2))
                            .sum::<f64>()
                            .sqrt()
                    };
                    let a = rms(channel % 2);
                    let z = rms(1 - channel % 2);
                    assert!(
                        z > 0.001 && (a / z - 0.5 / 0.16).abs() < 2e-5,
                        "channel {channel}, {a} / {z}"
                    );
                }
                dgx_apo_destroy(ctx);
            }
        }
    }

    #[test]
    fn zero_hrtf_preserves_room_even_with_directional_option() {
        let n = 2048;
        let mut profile = vec![0u8; PROFILE_BYTES];
        for kernel in [0, 3] {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        let gains = [0.0; 10];
        let flat = packed([0; 10], 0, false) | (1 << 56);
        unsafe {
            let make = || {
                dgx_apo_create(
                    48000,
                    2,
                    3,
                    n as u32,
                    profile.as_ptr(),
                    profile.len(),
                    gains.as_ptr(),
                    0.,
                )
            };
            let a = make();
            let b = make();
            assert!(!a.is_null() && !b.is_null());
            assert_eq!(dgx_apo_prepare_directional_room_v1(b, 1.5), 0);
            let mut input = vec![0.0; n * 2];
            let mut left = vec![0.0; n * 2];
            let mut right = vec![0.0; n * 2];
            for ctx in [a, b] {
                assert_eq!(dgx_apo_enable_live(ctx, flat), 0);
                assert_eq!(dgx_apo_update_scene(ctx, 3 << 58), 0);
                assert!(dgx_apo_process(ctx, input.as_ptr(), left.as_mut_ptr(), n as u32) >= 0);
                assert_eq!(dgx_apo_reset(ctx), 0);
            }
            input[0] = 0.1;
            assert!(dgx_apo_process(a, input.as_ptr(), left.as_mut_ptr(), n as u32) >= 0);
            assert!(dgx_apo_process(b, input.as_ptr(), right.as_mut_ptr(), n as u32) >= 0);
            assert_eq!(left, right);
            assert!(left[2..].iter().any(|v| v.abs() > 1e-4));
            for ctx in [a, b] {
                dgx_apo_destroy(ctx);
            }
        }
    }

    #[test]
    fn directional_room_opt_in_uses_live_room_without_changing_direct() {
        const N: usize = 2048;
        let mut synthetic = vec![0u8; PROFILE_BYTES];
        for kernel in 0..16 {
            let at = kernel * 4096 + (kernel % 3) * 8;
            let peak = if kernel / 2 % 2 == kernel % 2 {
                0.5_f64
            } else {
                0.16_f64
            };
            synthetic[at..at + 8].copy_from_slice(&peak.to_le_bytes());
        }
        let profile = std::env::var_os("DGX_MEASURED_PROFILE")
            .map(|path| std::fs::read(path).unwrap())
            .unwrap_or(synthetic);
        let gains = [0.0; 10];
        let flat = packed([0; 10], 0, false);
        let impulse = {
            let mut x = [0.; 2 * N];
            x[0] = 0.15;
            x
        };
        let pull = |ctx, input: &[f32; 2 * N]| {
            let mut out = [0.; 2 * N];
            assert!(
                unsafe { dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), N as u32) } >= 0
            );
            out
        };
        unsafe {
            let create = || {
                dgx_apo_create(
                    48000,
                    2,
                    3,
                    N as u32,
                    profile.as_ptr(),
                    profile.len(),
                    gains.as_ptr(),
                    0.,
                )
            };
            let old = create();
            let experimental = create();
            assert!(!old.is_null() && !experimental.is_null());
            assert_eq!(
                dgx_apo_prepare_directional_room_v1(experimental, f32::NAN),
                -1
            );
            assert_eq!(dgx_apo_prepare_directional_room_v1(experimental, 2.1), -1);
            assert_eq!(dgx_apo_prepare_directional_room_v1(experimental, 1.5), 0);
            assert_eq!(dgx_apo_prepare_directional_room_v1(experimental, 1.0), -1);
            for ctx in [old, experimental] {
                assert_eq!(dgx_apo_enable_live(ctx, flat), 0);
            }
            assert_eq!(dgx_apo_prepare_directional_room_v1(old, 1.0), -1);
            assert_eq!(pull(old, &impulse), pull(experimental, &impulse));
            let word = 3 << 58;
            for ctx in [old, experimental] {
                assert_eq!(dgx_apo_update_scene(ctx, word), 0);
                pull(ctx, &[0.; 2 * N]);
                assert_eq!(dgx_apo_scene_settled(ctx), word);
                assert_eq!(dgx_apo_reset(ctx), 0);
            }
            let a = pull(old, &impulse);
            let b = pull(experimental, &impulse);
            assert_ne!(a, b);
            assert!(b[2 * 312..2 * 768].iter().any(|v| v.abs() > 1e-5));
            assert!(b.iter().all(|v| v.is_finite() && v.abs() <= 1.));
            // Switch directly out of the active room. Pure stereo returns
            // after the existing live transition, with no delayed residue.
            assert_eq!(dgx_apo_update_live(experimental, flat | (1 << 55)), 0);
            let wave = [0.025, -0.018].repeat(N).try_into().unwrap();
            let got = pull(experimental, &wave);
            assert_eq!(&got[2 * 600..], &wave[2 * 600..]);
            assert_eq!(pull(experimental, &wave), wave);
            for ctx in [old, experimental] {
                dgx_apo_destroy(ctx);
            }
        }
    }

    #[test]
    fn headphone_strength_changes_live_without_recreating_context() {
        let n = 2048;
        let mut profile = vec![0u8; PROFILE_BYTES];
        for kernel in [0, 3] {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        let gains = [0.0; 10];
        let band = [DgxHeadphoneBand {
            kind: 0,
            hz: 733.,
            gain_db: 4.,
            q: 1.,
        }];
        let input: Vec<f32> = (0..n)
            .flat_map(|i| {
                let v = 0.1 * (i as f32 * core::f32::consts::TAU * 733. / 48000.).sin();
                [v, v]
            })
            .collect();
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                2,
                3,
                n as u32,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.,
            );
            assert!(!ctx.is_null());
            assert_eq!(
                dgx_apo_prepare_headphone_eq_v1(ctx, band.as_ptr(), 1, ptr::null(), 0, 100),
                0
            );
            assert_eq!(
                dgx_apo_enable_live(ctx, packed([0; 10], 0, false) | (1 << 56)),
                0
            );
            let mut snapshots = Vec::new();
            for strength in [0, 50, 100, 0] {
                assert_eq!(dgx_apo_set_headphone_strength_v1(ctx, strength), 0);
                let mut out = vec![0.0; n * 2];
                for _ in 0..3 {
                    assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), n as u32) >= 0);
                }
                snapshots.push(out);
            }
            assert_eq!(snapshots[0], input);
            assert_eq!(snapshots[3], input);
            assert_ne!(snapshots[0], snapshots[1]);
            assert_ne!(snapshots[1], snapshots[2]);
            for i in 1200..n * 2 {
                assert!((snapshots[1][i] - (snapshots[0][i] + snapshots[2][i]) * 0.5).abs() < 2e-6);
            }
            assert_eq!(dgx_apo_set_headphone_strength_v1(ctx, 101), -1);
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn headphone_eq_audio_path_and_pure_reference() {
        let frames = 1536usize;
        let bands = [DgxHeadphoneBand {
            kind: 0,
            hz: 733.,
            gain_db: 4.,
            q: 1.,
        }];
        let flat = [0.0; 10];
        let mut input = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let v = 0.1 * (std::f32::consts::TAU * 733. * i as f32 / 48000.).sin();
            input[2 * i] = v;
            input[2 * i + 1] = v;
        }
        let mut out = vec![0.0; frames * 2];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                2,
                3,
                frames as u32,
                ptr::null(),
                0,
                flat.as_ptr(),
                0.,
            );
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            assert_eq!(
                dgx_apo_prepare_headphone_eq_v1(ctx, bands.as_ptr(), 1, ptr::null(), 0, 100),
                0
            );
            assert_eq!(
                dgx_apo_prepare_headphone_eq_v1(ctx, ptr::null(), 1, ptr::null(), 0, 100),
                -1
            );
            let broken = [DgxHeadphoneBand {
                kind: 6,
                ..bands[0]
            }];
            assert_eq!(
                dgx_apo_prepare_headphone_eq_v1(ctx, broken.as_ptr(), 1, ptr::null(), 0, 100),
                -1
            );
            let _ = dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), frames as u32);
            let rms = |e: usize| {
                out[1024 * 2..]
                    .chunks_exact(2)
                    .map(|p| f64::from(p[e]).powi(2))
                    .sum::<f64>()
                    .sqrt()
            };
            assert!((20. * (rms(0) / rms(1)).log10() - 4.).abs() < 0.01);
            assert_eq!(dgx_apo_update_live(ctx, packed([0; 10], 0, true)), 0);
            let _ = dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), frames as u32);
            assert_eq!(&out[600 * 2..], &input[600 * 2..]);
            let _ = dgx_apo_reset(ctx);
            let _ = dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), frames as u32);
            assert_eq!(out, input);
            dgx_apo_destroy(ctx);
        }
    }

    fn packed(bands: [i8; 10], db: u64, direct: bool) -> u64 {
        let mut p = db << 50 | u64::from(direct) << 55;
        for (i, b) in bands.iter().enumerate() {
            p |= ((*b + 12) as u64) << (5 * i);
        }
        p
    }

    #[test]
    fn live_controls_change_an_existing_context_and_return_to_bypass() {
        let flat = packed([0; 10], 0, false);
        let louder = packed([0; 10], 12, false);
        let direct = packed([12; 10], 24, true);
        let mut live = LiveDsp::new(2, flat, 1.0).unwrap();
        let mut original = [[0.02, -0.01]; 480];
        live.process(&mut original);
        assert_eq!(original, [[0.02, -0.01]; 480]);
        assert!(live.update(2, louder));
        let mut frames = [[0.02, -0.01]; 480];
        live.process(&mut frames);
        assert!(frames[479][0] > 0.07 && frames[479][0] < 0.09);
        assert!(frames[0][0] < 0.021);
        assert!(live.update(2, direct));
        live.process(&mut [[0.02, -0.01]; 480]);
        assert!(live.bypass());
        assert!(!live.update(2, u64::MAX));
        let surround = decode_live(direct, 8).unwrap();
        assert_eq!(surround.db, 0);
        assert_eq!(surround.bands, [0; 10]);
    }

    #[test]
    fn spatial_strength_interpolates_without_changing_ear_balance() {
        let base = packed([0; 10], 0, false);
        assert!(decode_live(base | (102 << 56), 8).is_none());
        let mut live = LiveDsp::new(8, base | (51 << 56), 2.0).unwrap();
        let mut output = [[0.1, -0.05]; 480];
        let input = [0.0; 480 * 8];
        live.mix_direct(&input, &mut output, 8);
        live.process(&mut output);
        assert!((output[0][0] - 0.1).abs() < 1e-6);
        assert!((output[0][1] + 0.05).abs() < 1e-6);
        assert!(live.update(8, base | (101 << 56)));
        output.fill([0.1, -0.05]);
        live.mix_direct(&input, &mut output, 8);
        live.process(&mut output);
        assert!((output[479][0] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn reference_gain_restores_binaural_without_changing_direct() {
        let mut live = LiveDsp::new(8, packed([0; 10], 0, false), 2.0).unwrap();
        let mut output = [[0.1, -0.05]; 480];
        let input = [0.0; 480 * 8];
        live.mix_direct(&input, &mut output, 8);
        live.process(&mut output);
        assert_eq!(output[0], [0.2, -0.1]);
        assert!(live.update(8, packed([0; 10], 0, true)));
        live.mix_direct(&input, &mut output, 8);
        live.process(&mut output);
        assert_eq!(output[479], [0.0, 0.0]);
    }

    #[test]
    fn limiter_off_removes_dynamic_reduction_but_keeps_final_saturation() {
        let base = packed([0; 10], 12, false);
        let mut live = LiveDsp::new(2, base, 1.0).unwrap();
        let mut loud = [[0.8, -0.4]; 480];
        live.process(&mut loud);
        let mut quiet = [[0.01, -0.005]; 480];
        live.process(&mut quiet);
        let limited = quiet[479][0];
        assert!(limited < 0.02);
        assert!(live.update(2, base | (1 << 63)));
        let mut quiet = [[0.01, -0.005]; 480];
        live.process(&mut quiet);
        assert!((quiet[479][0] - 0.0398107).abs() < 1e-5);
        let count = live.limited_frames;
        let mut loud = [[0.8, -0.4]; 480];
        live.process(&mut loud);
        assert_eq!(loud[479], [1.0, -1.0]);
        assert_eq!(live.limited_frames, count);
        assert!(live.update(2, base));
        live.process(&mut loud);
        assert!(loud[479].iter().all(|v| v.abs() <= 0.990001));
    }

    #[test]
    fn live_equalizer_crossfade_retries_latest_snapshot_without_allocating() {
        let flat = packed([0; 10], 0, false);
        let mut bands = [0; 10];
        bands[5] = 12;
        let boosted = packed(bands, 0, false);
        let mut live = LiveDsp::new(2, flat, 1.0).unwrap();
        assert!(live.update(2, boosted));
        assert!(live.eq.is_transitioning());
        assert!(live.update(2, flat)); // must wait for the in-flight fade
        assert_eq!(live.packed, boosted);
        live.process(&mut [[0.01, 0.0]; 480]);
        assert!(live.update(2, flat));
        live.process(&mut [[0.01, 0.0]; 480]);
        assert!(live.bypass());
        assert_eq!(live.packed, flat);
    }

    #[test]
    fn live_ack_waits_for_completed_transition_and_latest_snapshot() {
        let flat = packed([0; 10], 0, false);
        let mut bands = [0; 10];
        bands[5] = 6;
        let boosted = packed(bands, 6, false);
        let gain = packed([0; 10], 12, false);
        let gains = [0.0; 10];
        let input = [0.01; 960];
        let mut output = [0.0; 960];
        unsafe {
            let ctx = dgx_apo_create(48000, 2, 3, 480, ptr::null(), 0, gains.as_ptr(), 0.0);
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_enable_live(ctx, flat), 0);
            assert_eq!(dgx_apo_update_live(ctx, boosted), 0);
            assert_eq!(dgx_apo_live_settled(ctx), u64::MAX);
            assert_eq!(dgx_apo_update_live(ctx, gain), 0); // deferred
            assert_eq!(
                dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 240),
                0
            );
            assert_eq!(dgx_apo_live_settled(ctx), u64::MAX);
            assert_eq!(
                dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 240),
                0
            );
            assert_eq!(dgx_apo_live_settled(ctx), boosted);
            assert_eq!(dgx_apo_update_live(ctx, gain), 0);
            assert_eq!(dgx_apo_live_settled(ctx), u64::MAX);
            assert_eq!(
                dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 480),
                0
            );
            assert_eq!(dgx_apo_live_settled(ctx), gain);
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn makeup_preserves_ear_ratio_and_limits_peaks() {
        let mut stage = StereoMakeup::new(18.0).unwrap();
        let mut quiet = [[0.01, -0.005]];
        stage.process(&mut quiet);
        assert!((quiet[0][0] - 0.0794328).abs() < 1e-6);
        assert!((quiet[0][0] + 2.0 * quiet[0][1]).abs() < 1e-6);
        let mut loud = [[1.0, -0.5], [0.1, -0.05]];
        stage.process(&mut loud);
        assert_eq!(loud[0], [0.99, -0.495]);
        assert!(loud
            .iter()
            .flatten()
            .all(|v| v.abs() <= StereoMakeup::CEILING));
        assert_eq!(stage.limited_frames, 2);
        stage.reset();
        assert_eq!(stage.limited_frames, 0);
        assert!(StereoMakeup::new(25.0).is_none());
        assert!(StereoMakeup::new(f32::NAN).is_none());
    }

    #[test]
    fn moderate_gain_preserves_amplitude_and_waveform_below_new_ceiling() {
        for (db, amplitude) in [(5, 0.3_f32), (10, 0.25_f32)] {
            let gain = 10.0_f32.powf(db as f32 / 20.0);
            let mut live = LiveDsp::new(2, packed([0; 10], db, false), 1.0).unwrap();
            let mut frames = [[0.0; 2]; 480];
            for (i, frame) in frames.iter_mut().enumerate() {
                let v = amplitude * (core::f32::consts::TAU * i as f32 / 48.0).sin();
                *frame = [v, -v];
            }
            let original = frames;
            live.process(&mut frames);
            for (actual, input) in frames.iter().zip(original) {
                assert!((actual[0] - gain * input[0]).abs() < 1e-6);
                assert!((actual[1] - gain * input[1]).abs() < 1e-6);
            }
            assert_eq!(live.limited_frames, 0);
        }
    }

    #[test]
    fn peak_hold_preserves_steady_loud_sine_shape_after_attack() {
        let mut live = LiveDsp::new(2, packed([0; 10], 10, false), 1.0).unwrap();
        let mut frames = [[0.0; 2]; 480];
        for (i, frame) in frames.iter_mut().enumerate() {
            let v = 0.8 * (core::f32::consts::TAU * i as f32 / 48.0).sin();
            *frame = [v, -v];
        }
        let original = frames;
        live.process(&mut frames);
        let expected_gain = StereoMakeup::CEILING / 0.8;
        let error = frames[48..]
            .iter()
            .zip(&original[48..])
            .map(|(out, input)| {
                let residual = out[0] - expected_gain * input[0];
                residual * residual
            })
            .sum::<f32>();
        let signal = frames[48..].iter().map(|f| f[0] * f[0]).sum::<f32>();
        assert!((error / signal).sqrt() < 1e-5);
        assert!(frames
            .iter()
            .flatten()
            .all(|v| v.abs() <= StereoMakeup::CEILING));
    }

    #[test]
    fn direct_downmix_retains_each_channel_and_switches_smoothly() {
        for channels in [6, 8] {
            for i in 0..channels {
                let mut frame = vec![0.0; channels];
                frame[i] = 1.0;
                let out = downmix(&frame);
                assert!(out[0] > 0.0 || out[1] > 0.0);
            }
            let mut out = [[0.0; 2]];
            let mut live = LiveDsp::new(channels, packed([0; 10], 0, true), 1.0).unwrap();
            live.mix_direct(&vec![1.0; channels], &mut out, channels);
            live.process(&mut out);
            assert!(out[0].iter().all(|v| (v - 1.0).abs() < 1e-6));
        }
        let mut live = LiveDsp::new(8, packed([0; 10], 0, false), 1.0).unwrap();
        assert!(live.update(8, packed([0; 10], 0, true)));
        let mut input = [0.0; 480 * 8];
        for frame in input.as_chunks_mut::<8>().0 {
            frame[0] = 1.0;
        }
        let mut out = [[0.0; 2]; 480];
        live.mix_direct(&input, &mut out, 8);
        live.process(&mut out);
        assert!(out[0][0] < 0.01);
        assert!((out[479][0] - downmix(&input[..8])[0]).abs() < 1e-6);
        assert!(!live.bypass());
    }

    #[test]
    fn front_pair_is_unattenuated_in_dry_fraction_of_spatial_blend() {
        let settings = packed([0; 10], 0, false) | (51 << 56); // 50% HRTF
        let mut live = LiveDsp::new(8, settings, 1.0).unwrap();
        let input = [0.20, -0.10, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut output = [[0.10, -0.02]];
        live.mix_direct(&input, &mut output, 8);
        live.process(&mut output);
        assert!((output[0][0] - 0.15).abs() < 1e-6);
        assert!((output[0][1] + 0.06).abs() < 1e-6);

        let mut direct = LiveDsp::new(8, packed([0; 10], 0, true), 1.0).unwrap();
        let mut output = [[0.10, -0.02]];
        direct.mix_direct(&[1e-9, -1e-9, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &mut output, 8);
        assert_eq!(output, [[1e-9, -1e-9]]);
    }

    #[test]
    fn dry_overload_guard_does_not_change_fully_wet_path() {
        let settings = packed([0; 10], 0, false); // 100% HRTF
        let mut live = LiveDsp::new(8, settings, 1.0).unwrap();
        let mut output = [[1.10, -0.02]];
        live.mix_direct(&[1.0; 8], &mut output, 8);
        live.process(&mut output);
        // The FFI's final saturation boundary still protects full scale.
        assert_eq!(output, [[1.10, -0.02]]);
        assert!(live.bypass());
    }

    #[test]
    fn native_direct_front_pair_matches_stereo_at_unity() {
        let gains = [0.0; 10];
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for kernel in [0, 3] {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        let front = [[0.08, -0.02], [0.0, 0.0], [-0.40, 0.20], [1.0, -0.85]];
        for (channels, mask) in [(2, 0x03), (6, 0x3f), (8, 0x63f)] {
            let mut input = vec![0.0; front.len() * channels];
            for (frame, pair) in input.chunks_exact_mut(channels).zip(front) {
                frame[..2].copy_from_slice(&pair);
            }
            let mut output = [[0.0; 2]; 4];
            unsafe {
                let ctx = dgx_apo_create(
                    48000,
                    channels as u32,
                    mask,
                    front.len() as u32,
                    profile.as_ptr(),
                    profile.len(),
                    gains.as_ptr(),
                    0.0,
                );
                assert!(!ctx.is_null());
                assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, true)), 0);
                assert_eq!(
                    dgx_apo_process(
                        ctx,
                        input.as_ptr(),
                        output.as_mut_ptr().cast(),
                        front.len() as u32,
                    ),
                    0
                );
                dgx_apo_destroy(ctx);
            }
            assert_eq!(output, front, "{channels} channels");
        }
    }

    #[test]
    fn native_direct_limits_overloaded_sum_without_clipping_each_ear() {
        let gains = [0.0; 10];
        let mut profile = vec![0_u8; PROFILE_BYTES];
        profile[..8].copy_from_slice(&0.5_f64.to_le_bytes());
        let hot = [0.75, -0.15, 0.5, 0.4, 0.7, 0.0, 0.9, 0.0];
        let surround = core::f32::consts::FRAC_1_SQRT_2;
        let center = surround * hot[2] + 0.5 * hot[3];
        let raw_left = hot[0] + center + surround * hot[4] + surround * hot[6];
        let raw_right = hot[1] + center;
        for enabled in [true, false] {
            let mut output = [0.0; 2];
            unsafe {
                let ctx = dgx_apo_create(
                    48000,
                    8,
                    0x63f,
                    1,
                    profile.as_ptr(),
                    profile.len(),
                    gains.as_ptr(),
                    0.0,
                );
                assert!(!ctx.is_null());
                let settings = packed([0; 10], 0, true) | (u64::from(!enabled) << 63);
                assert_eq!(dgx_apo_enable_live(ctx, settings), 0);
                assert_eq!(
                    dgx_apo_process(ctx, hot.as_ptr(), output.as_mut_ptr(), 1),
                    0
                );
                dgx_apo_destroy(ctx);
            }
            assert!((output[0] - 1.0).abs() < 1e-6);
            let expected = if enabled {
                raw_right / raw_left
            } else {
                raw_right
            };
            assert!((output[1] - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn stereo_eq_and_makeup_are_applied_without_surround_profile() {
        let mut gains = [0.0; 10];
        gains[5] = 6.0;
        unsafe {
            let context = dgx_apo_create(48000, 2, 3, 96, ptr::null(), 0, gains.as_ptr(), 0.0);
            assert!(!context.is_null());
            assert_eq!(dgx_apo_set_makeup_gain(context, 9.0), 0);
            let input = [0.02, -0.01];
            let mut output = [0.0; 2];
            assert_eq!(
                dgx_apo_process(context, input.as_ptr(), output.as_mut_ptr(), 1),
                0
            );
            assert!(output[0] > 0.05);
            assert!((output[0] + 2.0 * output[1]).abs() < 1e-6);
            assert_eq!(dgx_apo_reset(context), 0);
            dgx_apo_destroy(context);
        }
    }

    #[test]
    fn native_stereo_spatial_slider_changes_actual_samples_and_direct_is_dry() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for (kernel, value) in [(0, 0.5_f64), (1, 0.2), (2, 0.2), (3, 0.5)] {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&value.to_le_bytes());
        }
        let gains = [0.0; 10];
        let base = packed([0; 10], 0, false);
        let mut input = [0.0; 960];
        for frame in input.chunks_exact_mut(2) {
            frame[0] = 0.1;
        }
        let mut out = [0.0; 960];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                2,
                3,
                480,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_enable_live(ctx, base | (101 << 56)), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert!(out[959].abs() > 0.001);
            assert_eq!(dgx_apo_update_live(ctx, base | (1 << 56)), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert!((out[958] - 0.1).abs() < 1e-6 && out[959].abs() < 1e-6);
            assert_eq!(dgx_apo_update_scene(ctx, 3 << 58), 0);
            assert_eq!(dgx_apo_update_live(ctx, base | (1 << 55)), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert!((out[958] - 0.1).abs() < 1e-6 && out[959].abs() < 1e-6);
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn room_remains_audible_at_zero_hrtf_strength_and_direct_bypasses_it() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for kernel in [0, 3] {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        let gains = [0.0; 10];
        let base = packed([0; 10], 0, false) | (1 << 56);
        let mut input = [0.0; 960];
        let mut out = [0.0; 960];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                2,
                3,
                480,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_enable_live(ctx, base), 0);
            assert_eq!(dgx_apo_update_scene(ctx, 3 << 58), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_settled(ctx), 3 << 58);
            input[0] = 0.1;
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            input.fill(0.0);
            let mut wet_energy = 0.0;
            for _ in 0..34 {
                assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
                wet_energy += out.iter().map(|v| v * v).sum::<f32>();
            }
            assert!((0.0013..0.0023).contains(&wet_energy), "large-room single-channel reflection energy outside lateral-width target: {wet_energy}");
            assert_eq!(dgx_apo_update_live(ctx, packed([0; 10], 0, true)), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_reset(ctx), 0);
            input[0] = 0.1;
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(out[0], 0.1);
            assert!(out[1..].iter().all(|v| *v == 0.0));
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn legacy_expansion_recovers_padded_stereo_without_overwriting_native_channels() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for kernel in 0..16 {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.1_f64.to_le_bytes());
        }
        let gains = [0.0; 10];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                8,
                0x63f,
                480,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_set_expansion_policy_v1(ctx, 1), 0);
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            assert_eq!(dgx_apo_set_expansion_policy_v1(ctx, 0), -1);
            dgx_apo_set_scene_metering(ctx, 1);
            assert_eq!(dgx_apo_update_scene(ctx, 1 << 57), 0);
            let mut input = [0.0; 3840];
            let mut output = [0.0; 960];
            let mut meter = [0.0; 8];
            for f in input.chunks_exact_mut(8) {
                f[0] = 0.1;
                f[1] = -0.1;
            }
            assert!(dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_peaks(ctx, meter.as_mut_ptr()), 8);
            assert!(meter[4] > 0.02 && meter[6] > 0.01);
            assert_eq!(meter[3], 0.0);
            for f in input.chunks_exact_mut(8) {
                f[4] = 0.05;
            }
            assert!(dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_peaks(ctx, meter.as_mut_ptr()), 8);
            assert_eq!(meter[4], 0.05);
            assert_eq!(meter[5], 0.0);
            assert_eq!(meter[6], 0.0);
            for f in input.chunks_exact_mut(8) {
                f[4] = 0.0;
            }
            assert!(dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_peaks(ctx, meter.as_mut_ptr()), 8);
            assert_eq!(&meter[2..], &[0.0; 6]);
            assert_eq!(dgx_apo_update_scene(ctx, 0), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_settled(ctx), 0);
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn expansion_never_guesses_stereo_from_quiet_native_seven_one() {
        const N: usize = 480;
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for kernel in 0..16 {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.1_f64.to_le_bytes());
        }
        let gains = [0.; 10];
        unsafe {
            let create = |n, mask| {
                dgx_apo_create(
                    48000,
                    n,
                    mask,
                    N as u32,
                    profile.as_ptr(),
                    profile.len(),
                    gains.as_ptr(),
                    0.0,
                )
            };
            let native = create(8, 0x63f);
            let reference = create(8, 0x63f);
            let stereo = create(2, 0x3);
            // 0xff carries front-of-center channels, not the side pair.
            assert!(create(8, 0xff).is_null());
            for ctx in [native, reference, stereo] {
                assert!(!ctx.is_null());
                assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
                dgx_apo_set_scene_metering(ctx, 1);
            }
            assert_eq!(dgx_apo_update_scene(native, 1 << 57), 0);
            assert_eq!(dgx_apo_update_scene(stereo, 1 << 57), 0);
            let mut a = [0.; 2 * N];
            let mut b = [0.; 2 * N];
            let mut c = [0.; 2 * N];
            let mut eight = [0.; 8 * N];
            let mut two = [0.; 2 * N];
            let mut meter = [0.; 8];
            // Two 1.30s front-only stretches, separated by a rear impulse.
            for block in 0..261 {
                for (i, (dst, src)) in eight
                    .chunks_exact_mut(8)
                    .zip(two.chunks_exact_mut(2))
                    .enumerate()
                {
                    let t = (block * N + i) as f32 * (core::f32::consts::TAU * 1000. / 48000.);
                    src.copy_from_slice(&[0.07 * t.sin(), -0.02 * t.sin()]);
                    dst.fill(0.);
                    dst[..2].copy_from_slice(src);
                }
                if block == 130 {
                    eight[4] = 0.08;
                }
                assert!(dgx_apo_process(native, eight.as_ptr(), a.as_mut_ptr(), N as u32) >= 0);
                assert!(dgx_apo_process(reference, eight.as_ptr(), b.as_mut_ptr(), N as u32) >= 0);
                assert!(dgx_apo_process(stereo, two.as_ptr(), c.as_mut_ptr(), N as u32) >= 0);
                assert_eq!(dgx_apo_scene_peaks(native, meter.as_mut_ptr()), 8);
                assert_eq!(
                    &meter[2..],
                    &[0., 0., if block == 130 { 0.08 } else { 0. }, 0., 0., 0.],
                    "native pre-HRTF block {block}"
                );
                assert_eq!(a, b, "native binaural block {block}");
                assert_eq!(dgx_apo_scene_peaks(stereo, meter.as_mut_ptr()), 8);
                assert_eq!(meter[3], 0.);
                assert!(
                    meter[4..].iter().all(|v| *v > 0.001),
                    "stereo block {block}"
                );
            }
            for ctx in [native, reference, stereo] {
                dgx_apo_destroy(ctx);
            }
        }
    }

    #[test]
    fn scene_meter_reports_expanded_signal_not_original_stereo() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        for kernel in 0..16 {
            profile[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.1_f64.to_le_bytes());
        }
        let gains = [0.0; 10];
        let mut input = [0.0; 960];
        for f in input.chunks_exact_mut(2) {
            f.copy_from_slice(&[0.06, -0.02]);
        }
        let mut out = [0.0; 960];
        let mut peaks = [0.0; 8];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                2,
                3,
                480,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            dgx_apo_set_scene_metering(ctx, 1);
            assert_eq!(dgx_apo_update_scene(ctx, 1 << 57), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_peaks(ctx, peaks.as_mut_ptr()), 8);
            for ch in [0, 1, 2, 4, 5, 6, 7] {
                assert!(peaks[ch] > 0.0001);
            }
            assert_eq!(peaks[3], 0.0);
            assert_eq!(dgx_apo_update_live(ctx, packed([0; 10], 0, true)), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_peaks(ctx, peaks.as_mut_ptr()), 2);
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn alternate_measured_profile_switch_is_live_and_settled_only_after_warmup() {
        let mut a = vec![0_u8; PROFILE_BYTES];
        let mut b = vec![0_u8; PROFILE_BYTES];
        for kernel in [0, 3] {
            a[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        for kernel in [1, 2] {
            b[kernel * 4096..kernel * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
        }
        if let (Some(a_path), Some(b_path)) = (
            std::env::var_os("DGX_MEASURED_PROFILE"),
            std::env::var_os("DGX_ALTERNATE_PROFILE"),
        ) {
            let a = std::fs::read(a_path).unwrap();
            let b = std::fs::read(b_path).unwrap();
            assert_ne!(a, b);
            let gains = [0.0; 10];
            unsafe {
                let ctx = dgx_apo_create(
                    48000,
                    8,
                    0x63f,
                    480,
                    a.as_ptr(),
                    a.len(),
                    gains.as_ptr(),
                    0.0,
                );
                assert!(!ctx.is_null());
                assert_eq!(dgx_apo_prepare_alternate(ctx, b.as_ptr(), b.len()), 0);
                dgx_apo_destroy(ctx);
            }
        }
        let gains = [0.0; 10];
        let mut input = [0.0; 960];
        let mut out = [0.0; 960];
        for f in input.chunks_exact_mut(2) {
            f[0] = 0.1;
        }
        unsafe {
            let ctx = dgx_apo_create(48000, 2, 3, 480, a.as_ptr(), a.len(), gains.as_ptr(), 0.0);
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_prepare_alternate(ctx, b.as_ptr(), b.len()), 0);
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert!(out[958] > 0.09 && out[959].abs() < 1e-6);
            assert_eq!(dgx_apo_update_scene(ctx, 1 << 62), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_scene_settled(ctx), u64::MAX);
            for _ in 0..2 {
                assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            }
            assert_eq!(dgx_apo_scene_settled(ctx), 1 << 62);
            assert!(out[958].abs() < 1e-6 && out[959] > 0.09);
            dgx_apo_destroy(ctx);
        }
    }

    // Observational timing only: CI scheduling and CPU differ from the
    // physical DGX host, so don't declare a realtime deadline from this test.
    #[test]
    fn measured_human_profiles_are_distinct_and_selectable() {
        let paths = [
            "DGX_MEASURED_PROFILE",
            "DGX_ALTERNATE_PROFILE",
            "DGX_PROFILE_H3",
            "DGX_PROFILE_H4",
        ];
        let Some(profiles) = paths
            .iter()
            .map(|p| std::env::var_os(p).map(|p| std::fs::read(p).unwrap()))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        for i in 0..profiles.len() {
            for j in 0..i {
                assert_ne!(profiles[i], profiles[j]);
            }
        }
        let gains = [0.0; 10];
        let input: Vec<f32> = (0..480)
            .flat_map(|i| [(i as f32 * 0.13).sin() * 0.03, 0.0])
            .collect();
        let mut output = [0.0; 960];
        let mut snapshots = Vec::new();
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                2,
                3,
                480,
                profiles[0].as_ptr(),
                profiles[0].len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            for (i, p) in profiles.iter().enumerate().skip(1) {
                assert_eq!(
                    dgx_apo_prepare_profile(ctx, i as u32, p.as_ptr(), p.len()),
                    0
                );
            }
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            for i in 0..4 {
                let word = (i as u64) << 62;
                assert_eq!(dgx_apo_update_scene(ctx, word), 0);
                for _ in 0..4 {
                    assert!(dgx_apo_process(ctx, input.as_ptr(), output.as_mut_ptr(), 480) >= 0);
                }
                assert_eq!(dgx_apo_scene_settled(ctx), word);
                assert!(output.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
                assert!(output.iter().any(|v| v.abs() > 1e-4));
                snapshots.push(output);
            }
            for i in 0..4 {
                for j in 0..i {
                    assert!(snapshots[i]
                        .iter()
                        .zip(snapshots[j])
                        .any(|(a, b)| (*a - b).abs() > 1e-5));
                }
            }
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn four_profile_bank_switches_and_queues_rapid_requests() {
        let gains = [0.0; 10];
        let profile = |kernel: usize| {
            let mut p = vec![0_u8; PROFILE_BYTES];
            for k in [kernel, 3] {
                p[k * 4096..k * 4096 + 8].copy_from_slice(&0.5_f64.to_le_bytes());
            }
            p
        };
        let a = profile(0);
        let b = profile(1);
        let c = profile(0);
        let d = profile(1);
        let mut input = [0.0_f32; 960];
        for f in input.chunks_exact_mut(2) {
            f[0] = 0.1;
        }
        let mut out = [0.0_f32; 960];
        unsafe {
            let ctx = dgx_apo_create(48000, 2, 3, 480, a.as_ptr(), a.len(), gains.as_ptr(), 0.0);
            assert!(!ctx.is_null());
            for (i, p) in [b, c, d].iter().enumerate() {
                assert_eq!(
                    dgx_apo_prepare_profile(ctx, (i + 1) as u32, p.as_ptr(), p.len()),
                    0
                );
            }
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            assert_eq!(dgx_apo_update_scene(ctx, 1 << 62), 0);
            assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            assert_eq!(dgx_apo_update_scene(ctx, 3 << 62), 0);
            for _ in 0..7 {
                assert_eq!(dgx_apo_update_scene(ctx, 3 << 62), 0);
                assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            }
            assert_eq!(dgx_apo_scene_settled(ctx), 3 << 62);
            assert!(out[958].abs() < 1e-6 && out[959] > 0.05);
            assert_eq!(dgx_apo_update_scene(ctx, 2 << 62), 0);
            for _ in 0..3 {
                assert!(dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480) >= 0);
            }
            assert_eq!(dgx_apo_scene_settled(ctx), 2 << 62);
            assert!(out[958] > 0.05 && out[959].abs() < 1e-6);
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn measured_live_graph_timing_with_room_meter_and_profile_transition() {
        let (Some(a), Some(b)) = (
            std::env::var_os("DGX_MEASURED_PROFILE"),
            std::env::var_os("DGX_ALTERNATE_PROFILE"),
        ) else {
            return;
        };
        let primary = std::fs::read(a).unwrap();
        let alternate = std::fs::read(b).unwrap();
        const FRAMES: usize = 96;
        let gains = [0.0; 10];
        for channels in [2usize, 8] {
            let input: Vec<f32> = (0..FRAMES * channels)
                .map(|i| (i as f32 * 0.137).sin() * 0.02)
                .collect();
            let mut out = [0.0_f32; FRAMES * 2];
            unsafe {
                let ctx = dgx_apo_create(
                    48000,
                    channels as u32,
                    if channels == 2 { 3 } else { 0x63f },
                    FRAMES as u32,
                    primary.as_ptr(),
                    primary.len(),
                    gains.as_ptr(),
                    0.0,
                );
                assert!(!ctx.is_null());
                assert_eq!(
                    dgx_apo_prepare_alternate(ctx, alternate.as_ptr(), alternate.len()),
                    0
                );
                assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
                dgx_apo_set_scene_metering(ctx, 1);
                let scene = (3 << 58) | (1 << 61);
                assert_eq!(dgx_apo_update_scene(ctx, scene), 0);
                for _ in 0..20 {
                    assert!(
                        dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), FRAMES as u32) >= 0
                    );
                }
                let mut times = Vec::with_capacity(256);
                for _ in 0..256 {
                    let t = std::time::Instant::now();
                    assert!(
                        dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), FRAMES as u32) >= 0
                    );
                    times.push(t.elapsed().as_secs_f64() * 1e6);
                }
                times.sort_by(f64::total_cmp);
                println!("Live APO {channels}ch 2 ms block, room precision and meter: mean {:.1} us, p99 {:.1} us, max {:.1} us, over nominal budget {}",times.iter().sum::<f64>()/times.len() as f64,times[253],times[255],times.iter().filter(|v|**v>=2000.0).count());
                assert_eq!(dgx_apo_update_scene(ctx, scene | (1 << 62)), 0);
                let mut max = 0.0_f64;
                for _ in 0..16 {
                    let t = std::time::Instant::now();
                    assert!(
                        dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), FRAMES as u32) >= 0
                    );
                    max = max.max(t.elapsed().as_secs_f64() * 1e6);
                }
                assert_eq!(dgx_apo_scene_settled(ctx), scene | (1 << 62));
                println!(
                    "Live APO {channels}ch profile switch, max {:.1} us per 2 ms block",
                    max
                );
                assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
                dgx_apo_destroy(ctx);
            }
        }
    }

    #[test]
    fn measured_profile_level_sweep_and_impulse() {
        let Some(path) = std::env::var_os("DGX_MEASURED_PROFILE") else {
            return;
        };
        let profile = std::fs::read(path).unwrap();
        let gains = [0.0; 10];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                8,
                0x63f,
                480,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            let mut input = [0.0; 480 * 8];
            let mut out = [0.0; 480 * 2];
            input[0] = 0.1;
            assert_eq!(
                dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480),
                0
            );
            let peak = out.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
            assert!(peak > 0.000001);
            for (ear, label) in ["L", "R"].iter().enumerate() {
                let peak_index = (0..480)
                    .max_by(|a, b| out[a * 2 + ear].abs().total_cmp(&out[b * 2 + ear].abs()))
                    .unwrap();
                println!(
                    "DSP impulse {label}: peak index {} frames ({:.3} ms), peak {:.7}",
                    peak_index,
                    peak_index as f64 / 48.0,
                    out[peak_index * 2 + ear].abs()
                );
            }
            // Coherent 1 kHz stimulus, 10 cycles/block. The first block
            // settles FIR history; later blocks quantify broadband sine
            // residual including any limiter modulation (not analog THD+N).
            for all in [false, true] {
                for level in [-24.0_f64, -12.0, -6.0, -1.0] {
                    assert_eq!(dgx_apo_reset(ctx), 0);
                    let amplitude = 10.0_f64.powf(level / 20.0);
                    for (i, frame) in input.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                        let v =
                            (amplitude * (core::f64::consts::TAU * i as f64 / 48.0).sin()) as f32;
                        *frame = if all {
                            [v; 8]
                        } else {
                            [v, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
                        };
                    }
                    let mut peak = 0.0_f32;
                    let mut squared = [0.0_f64; 2];
                    let mut sine = [0.0_f64; 2];
                    let mut cosine = [0.0_f64; 2];
                    let mut count = 0;
                    for block in 0..5 {
                        let overloads = dgx_apo_process(ctx, input.as_ptr(), out.as_mut_ptr(), 480);
                        assert_eq!(overloads, 0);
                        assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
                        peak = peak.max(out.iter().map(|x| x.abs()).fold(0.0_f32, f32::max));
                        if block == 0 {
                            continue;
                        }
                        for (i, pair) in out.as_chunks::<2>().0.iter().enumerate() {
                            let (s, c) = (core::f64::consts::TAU * i as f64 / 48.0).sin_cos();
                            for (ear, x) in pair.iter().map(|x| f64::from(*x)).enumerate() {
                                squared[ear] += x * x;
                                sine[ear] += x * s;
                                cosine[ear] += x * c;
                            }
                            count += 1;
                        }
                    }
                    let limited = dgx_apo_limited_frames(ctx);
                    let residual_db = core::array::from_fn::<_, 2, _>(|ear| {
                        let fundamental =
                            2.0 * (sine[ear].powi(2) + cosine[ear].powi(2)) / f64::from(count);
                        let residual = (squared[ear] - fundamental).max(0.0);
                        10.0 * (residual / fundamental.max(1e-30)).max(1e-30).log10()
                    });
                    println!(
                        "DSP sweep all={all} input={level:.1} dBFS peak={peak:.6} limited_frames={limited} residual_L/R={:.1}/{:.1} dB",
                        residual_db[0], residual_db[1]
                    );
                    if !all && level == -24.0 {
                        assert_eq!(limited, 0);
                        assert!(residual_db.iter().all(|v| *v < -85.0));
                    }
                    if !all && level == -1.0 {
                        assert_eq!(limited, 0);
                        assert!(peak > 0.25 && peak <= 1.0);
                    }
                }
            }
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn measured_profile_reference_recovery_preserves_quiet_waveforms() {
        let Some(path) = std::env::var_os("DGX_MEASURED_PROFILE") else {
            // The Windows APO workflow supplies the checksum-verified SADIE II
            // profile; ordinary offline workspace tests need no download.
            return;
        };
        let profile = std::fs::read(path).unwrap();
        let gains = [0.0; 10];
        unsafe {
            let ctx = dgx_apo_create(
                48000,
                8,
                0x63f,
                480,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            );
            assert!(!ctx.is_null());
            let reference = (*ctx).dsp.as_ref().unwrap().front_reference_gain();
            // Exact checksum-verified D1 7.1 profile: the prior 4x cap
            // left about 9 dB of usable frontal calibration unused.
            assert!((10.5..=64.0).contains(&reference), "{reference}");
            let mut input = [0.0; 480 * 8];
            let mut baseline = [0.0; 480 * 2];
            let mut calibrated = [0.0; 480 * 2];
            for (i, frame) in input.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let t = i as f32 / 48000.0;
                frame[0] = 0.02 * (core::f32::consts::TAU * 997.0 * t).sin();
                frame[1] = 0.02 * (core::f32::consts::TAU * 1631.0 * t).sin();
            }
            assert_eq!(
                dgx_apo_process(ctx, input.as_ptr(), baseline.as_mut_ptr(), 480),
                0
            );
            assert_eq!(dgx_apo_reset(ctx), 0);
            assert_eq!(dgx_apo_enable_live(ctx, packed([0; 10], 0, false)), 0);
            assert_eq!(
                dgx_apo_process(ctx, input.as_ptr(), calibrated.as_mut_ptr(), 480),
                0
            );
            assert_eq!(dgx_apo_limited_frames(ctx), 0);
            assert!(baseline.iter().any(|sample| sample.abs() > 0.000001));
            for (before, after) in baseline.iter().zip(calibrated) {
                assert!((after - before * reference).abs() < 0.000001);
            }
            println!(
                "SADIE II D1 fixed frontal reference recovery: {:.3} dB; no limiting on quiet test",
                20.0 * reference.log10()
            );
            dgx_apo_destroy(ctx);
        }
    }

    #[test]
    fn native_abi_processes_and_rejects_bad_buffers() {
        let mut profile = vec![0_u8; PROFILE_BYTES];
        profile[..8].copy_from_slice(&0.5_f64.to_le_bytes());
        let gains = [0.0; 10];
        let context = unsafe {
            dgx_apo_create(
                48000,
                6,
                0x3f,
                96,
                profile.as_ptr(),
                profile.len(),
                gains.as_ptr(),
                0.0,
            )
        };
        assert!(!context.is_null());
        let input = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut output = [mem::MaybeUninit::<f32>::uninit(); 2];
        unsafe {
            assert_eq!(
                dgx_apo_process(context, input.as_ptr(), output.as_mut_ptr().cast(), 97),
                -1
            );
            assert_eq!(
                dgx_apo_process(context, input.as_ptr(), output.as_mut_ptr().cast(), 1),
                0
            );
            assert_eq!(output.map(|sample| sample.assume_init()), [0.5, 0.0]);
            assert_eq!(dgx_apo_process(context, ptr::null(), ptr::null_mut(), 0), 0);
            let mut overlap = [0.0_f32; 6];
            let buffer = overlap.as_mut_ptr();
            assert_eq!(dgx_apo_process(context, buffer, buffer, 1), -1);
            dgx_apo_destroy(context);
        }
    }
}
