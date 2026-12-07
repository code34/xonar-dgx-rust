//! User-mode ABI for the Windows APO. No kernel dependencies.
#![allow(unsafe_code)]

use dgx_dsp::{
    eq::{Band, StereoEq},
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

/// Read gain-reduction telemetry only after streaming has stopped.
/// # Safety
/// Context must be a live, exclusively owned handle. No concurrent processing.
#[no_mangle]
pub unsafe extern "C" fn dgx_apo_limited_frames(context: *const DgxContext) -> u32 {
    if !aligned(context) {
        return 0;
    }
    unsafe { &*context }
        .makeup
        .as_ref()
        .map_or(0, |stage| stage.limited_frames)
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
        ctx.stereo_output.process(output)
    };
    if let Some(eq) = &mut ctx.eq {
        eq.process(output);
    }
    if let Some(stage) = &mut ctx.makeup {
        stage.process(output);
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
