//! Renders the editor to an image without a window:
//! `radarvu-preview <out.ppm> [key=value ...]`.
//!
//! Keys: `scale` (pixels per point, default 2), `width` (points, default 1100), any parameter id
//! (`skin=3`, `mode=1`, `meter=9`, `target=-23`), `seconds` of programme run through a real
//! instance bound to the editor (default 12, 0 for none), `fill=0`, `fft=0`, and `list=<parameter id>`
//! to open that parameter's list.
use openplugin::core::{Editor, EditorHost};
use openplugin::prelude::Plugin;
use radarvu::editor::RadarVuEditor;
use radarvu::params::{index_of, PARAMS};
use std::f32::consts::TAU;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "preview.ppm".into());
    let get = |key: &str| args.iter().filter_map(|a| a.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v.to_string());
    let number = |key: &str, default: f32| get(key).and_then(|v| v.parse().ok()).unwrap_or(default);
    let (scale, width, seconds) = (number("scale", 2.0), number("width", 1100.0), number("seconds", 12.0));

    let mut plugin = radarvu::RadarVu::default();
    let mut editor = RadarVuEditor::new(EditorHost::detached());
    plugin.prepare(48_000.0, 1600, 2);
    for (i, p) in PARAMS.iter().enumerate() {
        if let Some(v) = get(p.id).and_then(|v| v.parse::<f32>().ok()) {
            plugin.set_param_index(i, v);
            editor.param_changed(i, v);
        }
    }
    editor.bind(plugin.editor_state());
    editor.resize(width as u32, (width * 560.0 / 1100.0).round() as u32);
    // FILL and FFT are chips, not parameters: click them.
    let z = width / 1100.0;
    if number("fill", 1.0) == 0.0 {
        editor.mouse_down(715.0 * z, 23.0 * z, 1);
    }
    if number("fft", 1.0) == 0.0 {
        editor.mouse_down(784.0 * z, 23.0 * z, 1);
    }

    // A programme with moving level: two tones and noise under a slow swell, a little wider on one side.
    let mut seed = 1u32;
    let mut n = 0usize;
    for _ in 0..(seconds * 30.0) as usize {
        let mut io = [vec![0.0f32; 1600], vec![0.0f32; 1600]];
        let [l, r] = &mut io;
        for (i, (a, b)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let t = (n + i) as f32 / 48_000.0;
            let noise = ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.1;
            let swell = 0.25 + 0.75 * (0.5 + 0.5 * (TAU * 0.37 * t).sin()) * (0.6 + 0.4 * (TAU * 1.9 * t).sin().abs());
            let x = swell * (0.22 * (TAU * 110.0 * t).sin() + 0.1 * (TAU * 880.0 * t).sin() + 0.05 * (TAU * 5200.0 * t).sin() + noise);
            *a = x;
            *b = 0.8 * x + 0.05 * swell * (TAU * 330.0 * t).sin();
        }
        n += 1600;
        plugin.process(&mut io.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>(), 1600);
        editor.tick(1.0 / 30.0);
        if number("mode", 0.0) == 1.0 {
            let _ = editor.render(0.25); // the analyser averages over the paints
        }
    }
    if let Some(chip) = get("list").and_then(|id| index_of(&id)).and_then(|param| [None, None, Some(2usize), Some(3), None, None, Some(10), Some(11)][param]) {
        let r = radarvu_dsp::chips()[chip];
        editor.mouse_down(r.center().x * z, r.center().y * z, 1);
        if let Some((x, y)) = editor.list_row(1) {
            editor.mouse_move(x, y);
        }
    }

    let frame = editor.render(scale);
    let mut ppm = format!("P6\n{} {}\n255\n", frame.width, frame.height).into_bytes();
    for px in frame.pixels {
        ppm.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
    }
    std::fs::write(&out, ppm).expect("write the image");
}
