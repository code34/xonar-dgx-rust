use dgx_dsp::binaural::Binaural;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    const FRAMES: usize = 96;
    const BLOCKS: usize = 5000;
    let kernels = [[[0.001; 128]; 2]; 8];
    let input = [[0.1; 8]; FRAMES];
    let mut output = [[0.0; 2]; FRAMES];
    for channels in [6, 8] {
        let mut dsp = Binaural::new(kernels, channels).unwrap();
        let start = Instant::now();
        let mut worst = 0.0_f64;
        for _ in 0..BLOCKS {
            let block_start = Instant::now();
            assert!(dsp.process(black_box(&input), black_box(&mut output)));
            worst = worst.max(block_start.elapsed().as_secs_f64());
        }
        let elapsed = start.elapsed().as_secs_f64();
        println!(
            "{channels} channels: mean {:.3} us/block, max {:.3} us/block, {:.2}x real time at 48 kHz",
            elapsed * 1e6 / BLOCKS as f64,
            worst * 1e6,
            (FRAMES * BLOCKS) as f64 / (48000.0 * elapsed)
        );
    }
}
