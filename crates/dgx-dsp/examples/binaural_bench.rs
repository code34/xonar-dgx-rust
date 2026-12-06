use dgx_dsp::{
    binaural::Binaural,
    eq::{Band, StereoEq},
    pipeline::{HeadphonePipeline, SurroundLayout},
    OutputStage,
};
use std::hint::black_box;
use std::time::Instant;

fn run<const TAPS: usize>(layout: SurroundLayout) {
    const FRAMES: usize = 96;
    const BLOCKS: usize = 5000;
    let kernels = [[[0.001; TAPS]; 2]; 8];
    let channels = layout.channels();
    let input = vec![0.1; FRAMES * channels];
    let mut output = [[0.0; 2]; FRAMES];
    let mut binaural = Binaural::new(kernels, channels).unwrap();
    binaural.reserve_headroom(0.5).unwrap();
    let bands = [
        31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
    ]
    .map(|hz| Band {
        hz,
        q: 1.4,
        db: 3.0,
    });
    let eq = StereoEq::new(48000.0, bands).unwrap();
    let mut dsp = HeadphonePipeline::new(binaural, eq, OutputStage::new(6.0).unwrap());
    for _ in 0..100 {
        assert_eq!(
            dsp.process_interleaved(layout, &input, &mut output),
            Some(0)
        );
    }
    let mut durations = Vec::with_capacity(BLOCKS);
    let mut overloads = 0;
    for _ in 0..BLOCKS {
        let start = Instant::now();
        overloads += dsp
            .process_interleaved(layout, black_box(&input), black_box(&mut output))
            .unwrap();
        durations.push(start.elapsed().as_secs_f64() * 1e6);
    }
    durations.sort_unstable_by(f64::total_cmp);
    let mean = durations.iter().sum::<f64>() / BLOCKS as f64;
    let p99 = durations[BLOCKS * 99 / 100 - 1];
    let worst = durations[BLOCKS - 1];
    let deadline_misses = durations.iter().filter(|&&us| us >= 2000.0).count();
    println!(
        "{channels} ch, {TAPS} taps, full DSP: mean {mean:.3} us, p99 {p99:.3} us, max {worst:.3} us, {:.2}x real time, {overloads} overloads, {deadline_misses} blocks >= 2 ms",
        2000.0 / mean
    );
}

fn main() {
    println!("Synthetic full-chain benchmark, 48 kHz, 96-frame blocks (2 ms).");
    for layout in [SurroundLayout::FiveOne, SurroundLayout::SevenOne] {
        run::<128>(layout);
        run::<256>(layout);
        run::<512>(layout);
    }
}
