//! How long the editor takes to draw one frame, per page and skin, at 1x and 2x:
//! `cargo run --release --example frames`. The view draws 30 frames a second, so a frame that takes
//! 10 ms keeps one core a third busy.
use openplugin::core::{Editor, EditorHost};
use openplugin::prelude::Plugin;
use radarvu::editor::RadarVuEditor;
use radarvu::params::idx;
use std::time::Instant;

fn main() {
    let mut plugin = radarvu::RadarVu::default();
    plugin.prepare(48_000.0, 1600, 2);
    let mut editor = RadarVuEditor::new(EditorHost::detached());
    editor.bind(plugin.editor_state());
    let mut seed = 1u32;
    for block in 0..360 {
        let mut io = [vec![0.0f32; 1600], vec![0.0f32; 1600]];
        for (i, (a, b)) in io[0].clone().iter().zip(io[1].clone()).enumerate() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = (0.3 + 0.2 * ((block * 1600 + i) as f32 * 0.0001).sin()) * ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) + a + b;
            io[0][i] = x;
            io[1][i] = 0.7 * x;
        }
        plugin.process(&mut io.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>(), 1600);
    }
    editor.tick(1.0 / 30.0);
    println!("{:<10} {:<9} {:>4} {:>9} {:>9}", "page", "skin", "x", "median ms", "worst ms");
    let pages = [("radar", 0.0, true, true), ("radar-nofill", 0.0, false, true), ("spectrum", 1.0, true, true), ("spec-nofft", 1.0, true, false)];
    for (page, mode, fill, fft) in pages {
        // FILL and FFT are chips: click the one that has to change
        let (now_fill, now_fft) = editor.toggles();
        if now_fill != fill { editor.mouse_down(715.0, 23.0, 1); }
        if now_fft != fft { editor.mouse_down(784.0, 23.0, 1); }
        let points = 2.0;
        for skin in [0, 3] {
            for scale in [1.0, 2.0] {
                editor.param_changed(idx::MODE, mode);
                editor.param_changed(idx::RESOLUTION, points);
                editor.param_changed(idx::SKIN, skin as f32);
                plugin.set_param_index(idx::RESOLUTION, points);
                editor.tick(1.0 / 30.0);
                let mut times: Vec<f64> = (0..40)
                    .map(|_| {
                        editor.tick(1.0 / 30.0);
                        let t = Instant::now();
                        std::hint::black_box(editor.render(scale).pixels.len());
                        t.elapsed().as_secs_f64() * 1e3
                    })
                    .collect();
                times.sort_by(f64::total_cmp);
                println!("{page:<10} {skin:<9} {scale:>4} {:>9.2} {:>9.2}", times[times.len() / 2], times[times.len() - 1]);
            }
        }
    }
}
