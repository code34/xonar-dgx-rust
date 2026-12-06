//! Offline audition: little-endian interleaved f32 PCM, canonical 8-channel input.
//! HRTF file contains 8 x 2 x 128 little-endian f64 coefficients.
use dgx_dsp::{
    binaural::Binaural,
    eq::{Band, StereoEq},
    pipeline::HeadphonePipeline,
    OutputStage,
};
use std::{env, fs, io};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 5 {
        return Err(
            "Usage: render_pcm <6|8> <hrtf-f64.raw> <input-f32.raw> <output-f32.raw>".into(),
        );
    }
    let channels: usize = args[1].parse()?;
    let raw = fs::read(&args[2])?;
    if raw.len() != 8 * 2 * 128 * 8 {
        return Err("Expected exactly 2048 f64 coefficients".into());
    }
    let mut kernels = [[[0.0; 128]; 2]; 8];
    for (tap, bytes) in kernels
        .iter_mut()
        .flatten()
        .flatten()
        .zip(raw.chunks_exact(8))
    {
        *tap = f64::from_le_bytes(bytes.try_into()?);
    }
    let mut binaural = Binaural::new(kernels, channels).ok_or("Invalid kernels or channels")?;
    binaural.reserve_headroom(0.95).ok_or("Invalid headroom")?;
    let band = Band {
        hz: 1000.0,
        q: 1.0,
        db: 0.0,
    };
    let eq = StereoEq::new(48000.0, [band; 10]).ok_or("Invalid EQ")?;
    let mut pipeline = HeadphonePipeline::new(binaural, eq, OutputStage::new(0.0).unwrap());
    let pcm = fs::read(&args[3])?;
    if pcm.len() % 32 != 0 {
        return Err("Input must contain complete 8-channel frames".into());
    }
    let mut result = Vec::new();
    let mut overloads = 0;
    for block in pcm.chunks(32 * 96) {
        let mut input = [[0.0; 8]; 96];
        let count = block.len() / 32;
        for (sample, bytes) in input.iter_mut().flatten().zip(block.chunks_exact(4)) {
            *sample = f32::from_le_bytes(bytes.try_into()?);
        }
        let mut output = [[0.0; 2]; 96];
        overloads += pipeline
            .process(&input[..count], &mut output[..count])
            .ok_or("Frame mismatch")?;
        for sample in output[..count].iter().flatten() {
            result.extend_from_slice(&sample.to_le_bytes());
        }
    }
    use io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args[4])?;
    file.write_all(&result)?;
    println!("Rendered {} frames; overloads: {overloads}", pcm.len() / 32);
    Ok(())
}
