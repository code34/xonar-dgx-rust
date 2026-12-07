//! User-mode ABI for the Windows APO. No kernel dependencies.
#![allow(unsafe_code)]

use dgx_dsp::{
    eq::{Band, EqPresetBank, SmoothEq, StereoEq},
    pipeline::SurroundLayout,
    prepared::{PreparedHeadphone, PROFILE_BYTES},
    OutputStage,
};
use std::{mem, ptr, slice};

pub struct DgxContext {
    dsp: Option<PreparedHeadphone>,
    channels: usize,
    stereo_output: OutputStage,
    eq: Option<Box<StereoEq>>,
    max_frames: usize,
    makeup: Option<StereoMakeup>,
    live: Option<Box<LiveDsp>>,
}

// Linked sample-peak protection, no lookahead or processing allocations.
struct StereoMakeup {
    gain: f32,
    envelope: f32,
    limited_frames: u32,
}

impl StereoMakeup {
    const CEILING: f32 = 0.5;
    const RELEASE: f32 = 0.00041658; // 50 ms at 48 kHz

    fn new(db: f32) -> Option<Self> {
        if !(0.0..=24.0).contains(&db) {
            return None;
        }
        let gain = 10.0_f32.powf(db / 20.0);
        Some(Self {
            gain,
            envelope: gain,
            limited_frames: 0,
        })
    }

    fn reset(&mut self) {
        self.envelope = self.gain;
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
            self.envelope = if target < self.envelope {
                target
            } else {
                self.envelope + (target - self.envelope) * Self::RELEASE
            };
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
}

fn decode_live(packed: u64, channels: usize) -> Option<LiveSettings> {
    if packed >> 56 != 0 {
        return None;
    }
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
    if channels == 2 && packed & (1 << 55) != 0 {
        return Some(LiveSettings {
            bands: [0; 10],
            db: 0,
        });
    }
    Some(LiveSettings { bands, db })
}

struct LiveDsp {
    bank: EqPresetBank,
    eq: SmoothEq,
    packed: u64,
    bands: [i8; 10],
    gain_table: [f32; 25],
    gain: f32,
    target_gain: f32,
    ceiling: f32,
    target_ceiling: f32,
    ramp: u32,
    limiter: f32,
    active: bool,
    limited_frames: u32,
}

impl LiveDsp {
    fn new(channels: usize, packed: u64) -> Option<Self> {
        let config = decode_live(packed, channels)?;
        let bank = EqPresetBank::new(48000.0, EQ_FREQUENCIES, 1.4)?;
        let eq = SmoothEq::new(bank.select(config.bands)?);
        let gain_table = core::array::from_fn(|i| 10.0_f32.powf(i as f32 / 20.0));
        let active = config.db != 0 || config.bands != [0; 10];
        let gain = gain_table[config.db];
        let ceiling = if active { StereoMakeup::CEILING } else { 1.0 };
        Some(Self {
            bank,
            eq,
            packed,
            bands: config.bands,
            gain_table,
            gain,
            target_gain: gain,
            ceiling,
            target_ceiling: ceiling,
            ramp: 0,
            limiter: 1.0,
            active,
            limited_frames: 0,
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
        self.active = config.db != 0 || config.bands != [0; 10];
        self.target_gain = self.gain_table[config.db];
        self.target_ceiling = if self.active {
            StereoMakeup::CEILING
        } else {
            1.0
        };
        self.ramp = TRANSITION_FRAMES;
        self.packed = packed;
        true
    }

    fn bypass(&self) -> bool {
        !self.active && !self.eq.is_transitioning() && self.ramp == 0 && self.limiter >= 0.99999
    }

    fn reset(&mut self) {
        self.eq.reset();
        self.gain = self.target_gain;
        self.ceiling = self.target_ceiling;
        self.ramp = 0;
        self.limiter = 1.0;
        self.limited_frames = 0;
    }

    fn process(&mut self, frames: &mut [[f32; 2]]) {
        if self.bypass() {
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
                self.ramp -= 1;
            }
            if !frame[0].is_finite() || !frame[1].is_finite() {
                *frame = [0.0; 2];
                continue;
            }
            let protect = self.active || transitioning;
            let peak = frame[0].abs().max(frame[1].abs()) * self.gain;
            let target = if protect && peak > self.ceiling {
                self.ceiling / peak
            } else {
                1.0
            };
            self.limiter = if target < self.limiter {
                target
            } else {
                self.limiter + (target - self.limiter) * StereoMakeup::RELEASE
            };
            if self.limiter < 0.99999 {
                self.limited_frames = self.limited_frames.saturating_add(1);
            } else if target == 1.0 {
                self.limiter = 1.0;
            }
            for sample in frame {
                let value = *sample * self.gain * self.limiter;
                *sample = if protect {
                    value.clamp(-self.ceiling, self.ceiling)
                } else {
                    value
                };
            }
        }
    }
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
    let dsp = if channels == 2 && mask == 3 {
        None
    } else {
        if profile_len != PROFILE_BYTES || profile.is_null() {
            return ptr::null_mut();
        }
        let Some(layout) = SurroundLayout::from_windows_mask(channels as usize, mask) else {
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
    Box::into_raw(Box::new(DgxContext {
        dsp,
        channels: channels as usize,
        stereo_output,
        eq,
        max_frames: max_frames as usize,
        makeup,
        live: None,
    }))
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
    let Some(live) = LiveDsp::new(ctx.channels, packed) else {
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

/// Read gain-reduction telemetry only after streaming has stopped.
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
    let overloads = if let Some(dsp) = &mut ctx.dsp {
        let Some(overloads) = dsp.process(input, output) else {
            return -1;
        };
        overloads
    } else {
        for (frame, stereo) in input.as_chunks::<2>().0.iter().zip(output.iter_mut()) {
            *stereo = *frame;
        }
        if ctx.live.as_ref().is_some_and(|live| live.bypass()) {
            0
        } else {
            ctx.stereo_output.process(output)
        }
    };
    if let Some(live) = &mut ctx.live {
        live.process(output);
    } else {
        if let Some(eq) = &mut ctx.eq {
            eq.process(output);
        }
        if let Some(stage) = &mut ctx.makeup {
            stage.process(output);
        }
    }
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
        let mut live = LiveDsp::new(2, flat).unwrap();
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
        assert_eq!(surround.db, 24); // direct cannot discard surround processing
    }

    #[test]
    fn live_equalizer_crossfade_retries_latest_snapshot_without_allocating() {
        let flat = packed([0; 10], 0, false);
        let mut bands = [0; 10];
        bands[5] = 12;
        let boosted = packed(bands, 0, false);
        let mut live = LiveDsp::new(2, flat).unwrap();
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
        assert_eq!(loud[0], [0.5, -0.25]);
        assert!(loud.iter().flatten().all(|v| v.abs() <= 0.5));
        assert_eq!(stage.limited_frames, 2);
        stage.reset();
        assert_eq!(stage.limited_frames, 0);
        assert!(StereoMakeup::new(25.0).is_none());
        assert!(StereoMakeup::new(f32::NAN).is_none());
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
