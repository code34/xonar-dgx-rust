//! Offline audition: little-endian interleaved f32 PCM, canonical 8-channel input.
//! HRTF file contains 8 x 2 x 512 little-endian f64 coefficients.
use dgx_dsp::{
    eq::Band,
    pipeline::SurroundLayout,
    prepared::PreparedHeadphone,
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
    let layout = match channels {
        6 => SurroundLayout::FiveOne,
        8 => SurroundLayout::SevenOne,
        _ => return Err("Only 6 or 8 channels are supported".into()),
    };
    let raw = fs::read(&args[2])?;
    let band = Band {
        hz: 1000.0,
        q: 1.0,
        db: 0.0,
    };
    let mut pipeline = PreparedHeadphone::new(48000, layout, &raw, [band; 10], 0.0)
        .ok_or("Invalid DSP profile")?;
    println!("Using {} taps", pipeline.taps());
    let pcm = fs::read(&args[3])?;
    if pcm.len() % 32 != 0 {
        return Err("Input must contain complete 8-channel frames".into());
    }
    let mut result = Vec::new();
    let mut overloads = 0;
    for block in pcm.chunks(32 * 96) {
        let mut input = [0.0; 96 * 8];
        let count = block.len() / 32;
        for (frame, samples) in block.as_chunks::<32>().0.iter().enumerate() {
            for (ch, bytes) in samples.as_chunks::<4>().0.iter().take(channels).enumerate() {
                input[frame * channels + ch] = f32::from_le_bytes(*bytes);
            }
        }
        let mut output = [[0.0; 2]; 96];
        overloads += pipeline
            .process(&input[..count * channels], &mut output[..count])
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
