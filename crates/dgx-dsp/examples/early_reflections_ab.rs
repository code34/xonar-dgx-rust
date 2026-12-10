//! Offline diagnostics with the exact profiles imported by the APO build.
//! Compare the early room cues, not music preference or hardware output.
use dgx_dsp::{
    early_reflections::EarlyReflections, eq::Band, pipeline::SurroundLayout,
    prepared::PreparedHeadphone, room::Room,
};
use std::path::Path;
const N: usize = 12000;
const FLAT: [Band; 10] = [Band {
    hz: 1000.,
    q: 1.,
    db: 0.,
}; 10];

fn energy(x: &[[f32; 2]]) -> f64 {
    x.iter().flatten().map(|&v| f64::from(v).powi(2)).sum()
}
fn interaural_difference(x: &[[f32; 2]]) -> f64 {
    x.iter()
        .map(|&[l, r]| (f64::from(l) - f64::from(r)).powi(2))
        .sum()
}
fn residue(wet: &[[f32; 2]], dry: &[[f32; 2]]) -> Vec<[f32; 2]> {
    // Match direct arrivals before isolating the reflected interval; the
    // legacy room adds one common output gain even to the direct signal.
    let a = energy(&dry[..240]);
    let b = energy(&wet[..240]);
    assert!(a > 0. && b > 0.);
    let g = (a / b).sqrt() as f32;
    wet.iter()
        .zip(dry)
        .map(|(&[l, r], &[dl, dr])| [g * l - dl, g * r - dr])
        .collect()
}
fn main() {
    let dir = std::env::args_os()
        .nth(1)
        .expect("usage: early_reflections_ab IMPORTED_PROFILE_DIRECTORY");
    let dir = Path::new(&dir);
    println!("profile,channels,source,legacy_early_db,directional_early_db,legacy_diff_share_matched,directional_diff_share_matched,dual_mono_diff_share_matched,hybrid_1x_early_db,hybrid_2x_early_db,legacy_late_db,hybrid_1x_late_db,hybrid_2x_late_db");
    for name in ["D1", "D2", "H3", "H4"] {
        for (n, mask, suffix) in [(6, 0x3f, "51"), (8, 0x63f, "71")] {
            let path = dir.join(format!("{name}-{suffix}.raw"));
            let profile =
                std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let layout = SurroundLayout::from_windows_mask(n, mask).unwrap();
            let mut h = PreparedHeadphone::new(48000, layout, &profile, FLAT, 0.).unwrap();
            for (ch, source) in [(0, "FL"), (1, "FR"), (2, "FC"), (4, "BL"), (5, "BR")] {
                let mut input = vec![0.; n * N];
                input[ch] = 0.5;
                let mut bounce = input.clone();
                let mut direct = vec![[0.; 2]; N];
                let mut directional = direct.clone();
                let mut early = EarlyReflections::new(n).unwrap();
                early.set_enabled(true);
                early.reset();
                assert!(early.process(&mut bounce));
                h.reset();
                assert!(h.process_unclipped(&input, &mut direct));
                h.reset();
                assert!(h.process_unclipped(&bounce, &mut directional));
                assert_eq!(&direct[..312], &directional[..312], "{name}/{n}/{source}");
                let mut legacy = direct.clone();
                let mut room = Room::new().unwrap();
                room.select(3);
                room.reset();
                room.process(&mut legacy);
                let hybrid = |h: &mut PreparedHeadphone, gain| {
                    let mut bounced = input.clone();
                    let mut model = EarlyReflections::with_gain(n, gain).unwrap();
                    model.set_enabled(true);
                    model.reset();
                    model.process(&mut bounced);
                    h.reset();
                    let mut out = vec![[0.; 2]; N];
                    assert!(h.process_unclipped(&bounced, &mut out));
                    let mut tail = Room::new().unwrap();
                    tail.select(3);
                    tail.replace_early(true);
                    tail.reset();
                    tail.process(&mut out);
                    residue(&out, &direct)
                };
                let hybrid1 = hybrid(&mut h, 1.);
                let hybrid2 = hybrid(&mut h, 2.);
                let a = residue(&legacy, &direct);
                let b = residue(&directional, &direct);
                // Compare wet cues only in the first 30 ms; retain real
                // levels separately to avoid mistaking strength for width.
                let late_a = &a[1440..];
                let a = &a[240..1440];
                let b = &b[240..1440];
                let ae = energy(a);
                let be = energy(b);
                assert!(ae > 0. && be > 0.);
                let scale = (be / ae).sqrt() as f32;
                let a: Vec<_> = a.iter().map(|&[l, r]| [l * scale, r * scale]).collect();
                assert!((energy(&a) / be - 1.).abs() < 1e-5);
                let mut mono: Vec<_> = b
                    .iter()
                    .map(|&[l, r]| {
                        let v = (l + r) * 0.5;
                        [v, v]
                    })
                    .collect();
                let mono_gain = (be / energy(&mono)).sqrt() as f32;
                mono.iter_mut().flatten().for_each(|v| *v *= mono_gain);
                assert!((energy(&mono) / be - 1.).abs() < 1e-5);
                let de = energy(&direct[..240]);
                let db = |v: &[[f32; 2]]| 10. * (energy(v) / de).log10();
                println!("{name},{n},{source},{:.4},{:.4},{:.5},{:.5},{:.5},{:.4},{:.4},{:.4},{:.4},{:.4}",
                    10.*(ae/de).log10(),10.*(be/de).log10(),interaural_difference(&a)/be,
                    interaural_difference(b)/be,interaural_difference(&mono)/be,
                    db(&hybrid1[240..1440]),db(&hybrid2[240..1440]),db(late_a),
                    db(&hybrid1[1440..]),db(&hybrid2[1440..]));
            }
        }
    }
}
