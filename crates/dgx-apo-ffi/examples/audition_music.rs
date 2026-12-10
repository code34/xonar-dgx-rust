//! Offline auditions using the same Rust entry points as the native APO.
#![allow(unsafe_code)] // Standalone caller owns each context and its valid buffers.
use dgx_apo_ffi::*;
use std::{
    env, fs,
    io::{self, Write},
};
const BLOCK: usize = 96;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args_os().collect();
    if a.len() != 7 {
        return Err(
            "audition_music PROFILE INPUT OUTPUT ROOM(0..3) DIRECTIONAL(0..2) EXPAND(0|1)".into(),
        );
    }
    let profile = fs::read(&a[1])?;
    let data = fs::read(&a[2])?;
    let room = a[4].to_str().unwrap_or("").parse::<u64>()?;
    let directional = a[5].to_str().unwrap_or("").parse::<u32>()?;
    let expand = a[6].to_str().unwrap_or("").parse::<u64>()?;
    if room > 3 || directional > 2 || expand > 1 || data.is_empty() || data.len() % 8 != 0 {
        return Err("invalid scene or stereo PCM".into());
    }
    let pcm: Vec<_> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    if pcm.iter().any(|v| !v.is_finite() || v.abs() > 1.) {
        return Err("invalid audio sample".into());
    }
    let flat = [0.; 10];
    let packed = (0..10).fold(0u64, |acc, i| acc | (12 << (5 * i)));
    unsafe {
        let ctx = dgx_apo_create(
            48000,
            2,
            3,
            BLOCK as u32,
            profile.as_ptr(),
            profile.len(),
            flat.as_ptr(),
            0.,
        );
        if ctx.is_null() {
            return Err("engine setup failed".into());
        }
        let result = || -> Result<(), Box<dyn std::error::Error>> {
            if (directional != 0
                && dgx_apo_prepare_directional_room_v1(ctx, directional as f32) != 0)
                || dgx_apo_enable_live(ctx, packed) != 0
                || dgx_apo_update_scene(ctx, (room << 58) | (expand << 57)) != 0
            {
                return Err("engine setup failed".into());
            }
            let mut out = [0f32; 2 * BLOCK];
            let mut w = io::BufWriter::new(
                fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&a[3])?,
            );
            let mut reductions = 0u64;
            for input in pcm.chunks(BLOCK * 2) {
                if dgx_apo_process(
                    ctx,
                    input.as_ptr(),
                    out.as_mut_ptr(),
                    (input.len() / 2) as u32,
                ) < 0
                {
                    return Err("DSP render failed".into());
                }
                reductions += u64::from(dgx_apo_limited_frames(ctx));
                for v in &out[..input.len()] {
                    w.write_all(&v.to_le_bytes())?;
                }
            }
            w.flush()?;
            println!("frames={}, limiter_frames={reductions}", pcm.len() / 2);
            Ok(())
        }();
        dgx_apo_destroy(ctx);
        result
    }
}
