//! What RadarVU promises, checked on the plugin and its editor without a host: the audio passes
//! untouched, mono and stereo are metered as BS.1770 says, state and 1.x's sessions restore every
//! setting, every control reaches its own parameter, and every setting shows on screen.
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use openplugin::core::editor::{Gesture, Key, Modifiers};
use openplugin::core::foreign_state::ForeignStateKind;
use openplugin::core::{Editor, EditorHost};
use openplugin::prelude::*;
use radarvu::editor::RadarVuEditor;
use radarvu::params::{defaults, idx, COUNT, PARAMS};
use radarvu::RadarVu;

const CAPTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../qa/2026-11-28-rust-port/capture");

fn programme(frames: usize, seed: u32) -> [Vec<f32>; 2] {
    let mut s = seed;
    let mut noise = move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (s >> 8) as f32 / (1 << 24) as f32 - 0.5
    };
    let l: Vec<f32> = (0..frames).map(|i| 0.3 * (i as f32 * 0.131).sin() + 0.2 * noise()).collect();
    let r: Vec<f32> = (0..frames).map(|i| 0.25 * (i as f32 * 0.093).sin() + 0.2 * noise()).collect();
    [l, r]
}

fn run(plugin: &mut RadarVu, channels: &mut [Vec<f32>], block: usize) {
    let frames = channels[0].len();
    for start in (0..frames).step_by(block) {
        let n = block.min(frames - start);
        let mut io: Vec<&mut [f32]> = channels.iter_mut().map(|c| &mut c[start..start + n]).collect();
        plugin.process(&mut io, n);
    }
}

fn values(plugin: &RadarVu) -> [f32; COUNT] {
    std::array::from_fn(|i| plugin.param(PARAMS[i].id).unwrap())
}

// ---- processing ---------------------------------------------------------------------------------

#[test]
fn the_audio_passes_bit_for_bit_and_a_mono_bus_reads_3_db_under_the_same_signal_in_stereo() {
    let [l, _] = programme(48_000 * 4, 7);
    let mut mono = RadarVu::default();
    mono.prepare(48_000.0, 512, 1);
    let mut one = vec![l.clone()];
    run(&mut mono, &mut one, 512);
    assert!(one[0].iter().zip(&l).all(|(a, b)| a.to_bits() == b.to_bits()), "mono audio changed");

    let mut stereo = RadarVu::default();
    stereo.prepare(48_000.0, 512, 2);
    let mut two = vec![l.clone(), l.clone()];
    run(&mut stereo, &mut two, 512);
    assert!(two.iter().all(|c| c.iter().zip(&l).all(|(a, b)| a.to_bits() == b.to_bits())), "stereo audio changed");

    let (m, s) = (mono.view().readings().integrated, stereo.view().readings().integrated);
    assert!((s - m - 3.01).abs() < 0.05, "mono {m} LUFS, stereo {s} LUFS: want 3 dB apart");
}

#[test]
fn readings_do_not_depend_on_the_host_block_size() {
    let source = programme(48_000 * 3, 3);
    let read = |block: usize| {
        let mut plugin = RadarVu::default();
        plugin.prepare(48_000.0, 256, 2);
        let mut audio = source.to_vec();
        run(&mut plugin, &mut audio, block);
        assert!(audio[0] == source[0] && audio[1] == source[1], "audio changed at block {block}");
        let r = plugin.view().readings();
        (r.integrated, r.true_peak)
    };
    let small = read(256);
    for block in [1, 61, 16_000, 48_000 * 3] {
        let other = read(block);
        assert!((other.0 - small.0).abs() < 1e-3 && (other.1 - small.1).abs() < 1e-3, "block {block}: {other:?} vs {small:?}");
    }
}

#[test]
fn non_finite_input_passes_on_and_never_reaches_the_readings() {
    let mut plugin = RadarVu::default();
    plugin.prepare(48_000.0, 512, 2);
    let mut audio = programme(48_000 * 2, 5).to_vec();
    audio[0][1000] = f32::NAN;
    audio[1][1001] = f32::INFINITY;
    audio[0][70_000] = f32::NEG_INFINITY;
    run(&mut plugin, &mut audio, 512);
    assert!(audio[0][1000].is_nan() && audio[1][1001] == f32::INFINITY, "a meter does not alter the audio");
    let r = plugin.view().readings();
    for v in [r.momentary, r.short_term, r.integrated, r.true_peak, r.sample_peak, r.range] {
        assert!(v.is_finite(), "{v}");
    }
}

/// The audio thread meters while the main thread changes settings and paints the editor.
#[test]
fn audio_runs_against_settings_changes_and_paints() {
    let mut plugin = RadarVu::default();
    plugin.prepare(48_000.0, 256, 2);
    let state = plugin.editor_state();
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let audio = std::thread::spawn(move || {
        let mut blocks = 0u32;
        while !flag.load(Ordering::Relaxed) || blocks < 400 {
            let mut audio = programme(256, blocks).to_vec();
            plugin.set_param_index(blocks as usize % COUNT, (blocks % 7) as f32);
            run(&mut plugin, &mut audio, 256);
            blocks += 1;
        }
        plugin.view().readings().momentary
    });
    let mut editor = RadarVuEditor::new(EditorHost::detached());
    editor.bind(state);
    for paint in 0..400 {
        editor.param_changed(idx::MODE, (paint % 2) as f32);
        editor.param_changed(idx::SKIN, (paint % 6) as f32);
        editor.tick(1.0 / 30.0);
        let frame = editor.render(0.5);
        assert_eq!((frame.width, frame.height), (550, 280));
    }
    done.store(true, Ordering::Relaxed);
    assert!(audio.join().expect("the audio thread").is_finite());
}

#[test]
fn reset_from_the_editor_clears_the_measurement_at_the_next_block() {
    let mut plugin = RadarVu::default();
    plugin.prepare(48_000.0, 512, 2);
    let mut audio = programme(48_000, 1).to_vec();
    run(&mut plugin, &mut audio, 512);
    assert!(plugin.view().readings().elapsed > 0.9);
    let mut editor = RadarVuEditor::new(EditorHost::detached());
    editor.bind(plugin.editor_state());
    editor.mouse_down(857.0, 23.0, 1); // RESET
    let mut block = programme(512, 2).to_vec();
    run(&mut plugin, &mut block, 512);
    let elapsed = plugin.view().readings().elapsed;
    assert!(elapsed < 0.02, "measured {elapsed} s after RESET");
}

// ---- state --------------------------------------------------------------------------------------

#[test]
fn defaults_are_those_of_1_x() {
    assert_eq!(values(&RadarVu::default()), [0.0, 1.0, -14.0, -1.0, 1.0, 0.0, 2.0, 0.0]);
}

#[test]
fn every_setting_survives_save_and_load() {
    for (i, info) in PARAMS.iter().enumerate() {
        for value in [info.min, info.max, info.clamp(info.min + 0.37 * (info.max - info.min))] {
            let mut saved = RadarVu::default();
            saved.set_param_index(i, value);
            let bytes = saved.save_state().expect("a chunk");
            let mut loaded = RadarVu::default();
            assert!(loaded.load_state(&bytes));
            assert_eq!(values(&loaded), values(&saved), "{} = {}", info.id, info.format(value));
        }
    }
    // every resolution with every skin
    for resolution in 0..4 {
        for skin in 0..6 {
            let mut saved = RadarVu::default();
            saved.set_param("resolution", resolution as f32);
            saved.set_param("skin", skin as f32);
            let mut loaded = RadarVu::default();
            assert!(loaded.load_state(&saved.save_state().unwrap()));
            assert_eq!((loaded.param("resolution"), loaded.param("skin")), (Some(resolution as f32), Some(skin as f32)));
        }
    }
}

#[test]
fn a_refused_state_changes_nothing() {
    let mut plugin = RadarVu::default();
    plugin.set_param("target", -20.5);
    let before = values(&plugin);
    let good = plugin.save_state().unwrap();
    for bad in [&b""[..], b"VC2!", b"something else", &good[..good.len() - 30]] {
        assert!(!plugin.load_state(bad));
        assert_eq!(values(&plugin), before);
    }
    let wrong_root = String::from_utf8_lossy(&good).replace("RadarVU", "RadarXX").into_bytes();
    assert!(!plugin.load_state(&wrong_root));
}

/// 1.1.0's sessions in VST3, Audio Unit and AAX reach the plugin through the shells as foreign
/// state; each captured blob restores the values the capture read back from 1.1.0.
#[test]
fn sessions_of_1_1_0_open_in_every_format() {
    let blob = |name: &str| std::fs::read(format!("{CAPTURE}/{name}")).expect("captured 1.1.0 state");
    let clap_set = [9.0, 1.0, -40.0, -6.0, 4.0, 0.0, 3.0, 5.0];
    let au_set = [9.0, 1.0, -40.0, -6.0, 4.0, 0.0, 3.0, 3.0];
    let cases: [(ForeignStateKind, Vec<u8>, [f32; COUNT]); 5] = [
        (ForeignStateKind::Vst3Component, blob("radarvu.vst3.blobs/000-default.vst3-component.bin"), defaults()),
        (ForeignStateKind::Vst3Component, blob("radarvu.vst3.blobs/001-set.vst3-component.bin"), clap_set),
        (ForeignStateKind::AuClassInfo, blob("radarvu.au.blobs/000-default.au-classinfo.bin"), defaults()),
        (ForeignStateKind::AuClassInfo, blob("radarvu.au.blobs/001-set.au-classinfo.bin"), au_set),
        // 1.x's AAX chunk is the same document under the chunk id; no capture tool hosts AAX
        (ForeignStateKind::AaxChunk, [b"juce".to_vec(), blob("radarvu.clap.blobs/001-set.clap-state.bin")].concat(), clap_set),
    ];
    for (kind, data, want) in cases {
        let mut plugin = RadarVu::default();
        plugin.set_param("mode", 1.0);
        assert!(plugin.load_foreign_state(kind, &data), "{kind:?}");
        assert_eq!(values(&plugin), want, "{kind:?}");
        // cut or foreign bytes are refused and change nothing
        for bad in [&data[..data.len() / 3], &b"\0\0\0\0\0\0\0\0"[..]] {
            assert!(!plugin.load_foreign_state(kind, bad));
            assert_eq!(values(&plugin), want);
        }
    }
    let mut clap = RadarVu::default();
    assert!(clap.load_state(&blob("radarvu.clap.blobs/001-set.clap-state.bin")));
    assert_eq!(values(&clap), clap_set);
    assert!(RadarVu::default().foreign_state_kinds().len() == 3);
}

// ---- editor -------------------------------------------------------------------------------------

fn editor() -> (RadarVuEditor, Rc<RefCell<Vec<Gesture>>>) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    (RadarVuEditor::new(EditorHost::new(move |g| sink.borrow_mut().push(g))), log)
}

/// The values a whole gesture (begin, value, end) set, by parameter.
fn performed(log: &Rc<RefCell<Vec<Gesture>>>) -> Vec<(u32, f32)> {
    let taken: Vec<Gesture> = log.borrow_mut().drain(..).collect();
    let mut out = Vec::new();
    for g in taken.chunks(3) {
        match g {
            [Gesture::Begin(a), Gesture::Perform(b, plain), Gesture::End(c)] if a == b && b == c => out.push((*a, *plain)),
            other => panic!("not a whole gesture: {other:?}"),
        }
    }
    out
}

fn click_chip(e: &mut RadarVuEditor, chip: usize) {
    let c = radarvu_dsp::chips()[chip].center();
    e.mouse_down(c.x, c.y, 1);
}

#[test]
fn every_chip_reaches_its_own_parameter() {
    let (mut e, log) = editor();
    // meter type, reference and window step to the next value and wrap after the last
    for (chip, param, default) in [(0, idx::METER, 0.0), (1, idx::REFERENCE, 1.0), (4, idx::WINDOW, 1.0)] {
        let n = PARAMS[param].choices.len();
        for step in 1..=n {
            click_chip(&mut e, chip);
            assert_eq!(performed(&log), [(param as u32, ((default as usize + step) % n) as f32)], "chip {chip}");
        }
    }
    // radar and spectrum set the mode; a click on the mode already shown sends nothing
    click_chip(&mut e, 9);
    assert_eq!(performed(&log), [(idx::MODE as u32, 1.0)]);
    click_chip(&mut e, 9);
    click_chip(&mut e, 8);
    assert_eq!(performed(&log), [(idx::MODE as u32, 0.0)]);
    // resolution and skin: a list with one row per choice
    for (chip, param) in [(10, idx::RESOLUTION), (11, idx::SKIN)] {
        for row in 0..PARAMS[param].choices.len() {
            click_chip(&mut e, chip);
            assert_eq!(e.open_list(), Some(param));
            let (x, y) = e.list_row(row).expect("a row per choice");
            e.mouse_down(x, y, 1);
            assert_eq!(e.open_list(), None);
            assert_eq!(e.value(param), row as f32);
        }
        assert!(performed(&log).iter().all(|(p, _)| *p == param as u32));
    }
    // target and ceiling: the presets
    for (chip, param, presets) in [(2, idx::TARGET, &[-24.0, -23.0, -18.0, -16.0, -14.0, -11.0][..]), (3, idx::CEILING, &[-0.1, -0.5, -1.0, -2.0, -3.0][..])] {
        for (row, preset) in presets.iter().enumerate() {
            click_chip(&mut e, chip);
            let (x, y) = e.list_row(row).unwrap();
            e.mouse_down(x, y, 1);
            assert!((e.value(param) - preset).abs() < 1e-4, "{} row {row}", PARAMS[param].id);
        }
        assert!(performed(&log).iter().all(|(p, _)| *p == param as u32));
    }
    // the bare face is not a control
    e.mouse_down(300.0, 300.0, 1);
    assert!(log.borrow().is_empty() && e.open_list().is_none());
}

#[test]
fn a_typed_level_is_set_and_text_that_is_no_number_is_refused() {
    let (mut e, log) = editor();
    for (chip, param, typed, want) in [(2, idx::TARGET, "\u{2212}20.5 LUFS", -20.5), (3, idx::CEILING, "-2.7", -2.7), (2, idx::TARGET, "-90", -40.0), (3, idx::CEILING, "5", 0.0)] {
        click_chip(&mut e, chip);
        let rows = if param == idx::TARGET { 6 } else { 5 };
        let (x, y) = e.list_row(rows).expect("the custom row is the last");
        e.mouse_down(x, y, 1);
        let field = e.take_text_edit().expect("the text field opens over the chip");
        assert!(field.rect.w > 0.0 && field.text.parse::<f32>().is_ok());
        assert!(e.take_text_edit().is_none(), "asked for once");
        assert!(!e.text_edit_commit("LUFS"), "no number: the field stays open");
        assert!(log.borrow().is_empty());
        assert!(e.text_edit_commit(typed));
        let sent = performed(&log);
        assert!(sent.len() == 1 && sent[0].0 == param as u32 && (sent[0].1 - want).abs() < 1e-4, "{typed}: {sent:?}");
    }
    // cancelled: nothing is sent, and a later commit has nowhere to go
    click_chip(&mut e, 2);
    let (x, y) = e.list_row(6).unwrap();
    e.mouse_down(x, y, 1);
    e.text_edit_cancel();
    assert!(!e.text_edit_commit("-12"));
    assert!(log.borrow().is_empty());
}

#[test]
fn a_list_closes_on_a_click_outside_escape_and_a_resize_and_takes_the_arrow_keys() {
    let (mut e, log) = editor();
    click_chip(&mut e, 11);
    assert!(e.wants_keys());
    e.mouse_down(300.0, 300.0, 1);
    assert!(e.open_list().is_none() && !e.wants_keys() && log.borrow().is_empty());
    click_chip(&mut e, 11);
    assert!(e.key_down(Key::Escape, Modifiers::NONE) && e.open_list().is_none());
    click_chip(&mut e, 11);
    e.resize(880, 448);
    assert!(e.open_list().is_none());
    click_chip_at(&mut e, 11, 0.8);
    assert!(e.key_down(Key::Down, Modifiers::NONE) && e.key_down(Key::Down, Modifiers::NONE) && e.key_down(Key::Return, Modifiers::NONE));
    assert_eq!(performed(&log), [(idx::SKIN as u32, 1.0)]);
    assert!(!e.key_down(Key::Space, Modifiers::NONE), "keys go to the host when no list is open");
}

fn click_chip_at(e: &mut RadarVuEditor, chip: usize, zoom: f32) {
    let c = radarvu_dsp::chips()[chip].center();
    e.mouse_down(c.x * zoom, c.y * zoom, 1);
}

#[test]
fn fill_and_fft_outlive_the_editor_window() {
    let plugin = RadarVu::default();
    let (mut first, log) = editor();
    first.bind(plugin.editor_state());
    assert_eq!(first.toggles(), (true, true));
    click_chip(&mut first, 5);
    click_chip(&mut first, 6);
    assert_eq!(first.toggles(), (false, false));
    assert!(log.borrow().is_empty(), "they are not parameters");
    drop(first);
    let (mut second, _) = editor();
    second.bind(plugin.editor_state());
    assert_eq!(second.toggles(), (false, false));
}

#[test]
fn a_right_click_on_a_chip_asks_the_host_menu_for_its_parameter() {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    let mut e = RadarVuEditor::new(EditorHost::new(|_| {}).with_context_menu(move |param, _, _| {
        sink.borrow_mut().push(param);
        true
    }));
    for chip in [0, 1, 2, 3, 4, 8, 10, 11] {
        let c = radarvu_dsp::chips()[chip].center();
        assert!(e.right_mouse_down(c.x, c.y));
    }
    assert_eq!(*asked.borrow(), [0, 1, 2, 3, 4, 5, 6, 7]);
    assert!(!e.right_mouse_down(300.0, 300.0) && !e.right_mouse_down(715.0, 23.0), "the face and FILL have no parameter");
}

#[test]
fn a_screen_reader_finds_every_control_and_can_work_it() {
    use openplugin::core::editor::{AccessAction, AccessRole};
    let (mut e, log) = editor();
    let nodes = e.accessibility_nodes();
    assert_eq!(nodes.len(), 12);
    assert!(nodes.iter().all(|n| !n.label.is_empty() && n.rect.w > 0.0 && n.enabled));
    assert_eq!((nodes[2].label.as_str(), nodes[2].value.as_str(), nodes[2].role), ("Target level", "-14.0 LUFS", AccessRole::Slider));
    assert!(e.accessibility_action(2, AccessAction::Decrement));
    assert!(e.accessibility_action(0, AccessAction::Increment));
    assert_eq!(performed(&log), [(idx::TARGET as u32, -14.5), (idx::METER as u32, 1.0)]);
    assert!(!e.accessibility_action(0, AccessAction::Decrement) || e.value(idx::METER) == 0.0);
    log.borrow_mut().clear();
    assert!(e.accessibility_action(9, AccessAction::Press));
    assert_eq!(performed(&log), [(idx::MODE as u32, 1.0)]);
    assert!(e.accessibility_action(5, AccessAction::Press) && !e.toggles().0);
    assert!(e.accessibility_set_value(3, -2.0) && e.value(idx::CEILING) == -2.0);
    assert_eq!(e.accessibility_range(3).map(|r| (r.min, r.max)), Some((-6.0, 0.0)));
    assert!(e.accessibility_range(7).is_none() && !e.accessibility_action(99, AccessAction::Press));
}

// ---- what is on screen ----------------------------------------------------------------------------

fn pixels(e: &mut RadarVuEditor) -> Vec<u32> {
    e.render(1.0).pixels.to_vec()
}

fn differing(a: &[u32], b: &[u32]) -> usize {
    a.iter().zip(b).filter(|(x, y)| x != y).count()
}

/// The editor with two seconds of programme behind it, as a host would show it.
fn live() -> (RadarVu, RadarVuEditor) {
    let mut plugin = RadarVu::default();
    plugin.prepare(48_000.0, 1600, 2);
    let mut audio = programme(48_000 * 2, 11).to_vec();
    run(&mut plugin, &mut audio, 1600);
    let mut e = RadarVuEditor::new(EditorHost::detached());
    e.bind(plugin.editor_state());
    e.tick(1.0 / 30.0);
    (plugin, e)
}

#[test]
fn every_parameter_and_both_switches_change_the_picture() {
    let (mut plugin, mut e) = live();
    let base = pixels(&mut e);
    assert_eq!(base.len(), 1100 * 560);
    assert_eq!(differing(&base, &pixels(&mut e)), 0, "the same state paints the same picture");
    for (i, info) in PARAMS.iter().enumerate() {
        // the host moves the parameter: the plugin and the editor both hear of it
        let moved = if info.default == info.max { info.min } else { info.max };
        plugin.set_param_index(i, moved);
        e.param_changed(i, moved);
        e.tick(1.0 / 30.0);
        let changed = differing(&base, &pixels(&mut e));
        assert!(changed > 50, "{} changes {changed} pixels", info.id);
        plugin.set_param_index(i, info.default);
        e.param_changed(i, info.default);
        e.tick(1.0 / 30.0);
    }
    for chip in [5, 6] {
        e.param_changed(idx::MODE, if chip == 6 { 1.0 } else { 0.0 });
        let before = pixels(&mut e);
        click_chip(&mut e, chip);
        assert!(differing(&before, &pixels(&mut e)) > 1000, "chip {chip}");
    }
}

#[test]
fn a_setting_changed_while_no_audio_runs_still_reaches_the_screen() {
    let (mut plugin, mut e) = live();
    let before = pixels(&mut e);
    plugin.set_param("meter", 9.0); // the host sets it; no block follows
    e.tick(1.0 / 30.0);
    assert!(differing(&before, &pixels(&mut e)) > 50);
}

#[test]
fn every_skin_and_page_paints_at_the_smallest_the_design_and_the_largest_size() {
    let (_plugin, mut e) = live();
    let range = e.size_range();
    assert_eq!(range.clamp(100, 100), (440, 224));
    assert_eq!(range.clamp(9000, 9000), (2200, 1120));
    for skin in 0..6 {
        for mode in [0.0, 1.0] {
            e.param_changed(idx::SKIN, skin as f32);
            e.param_changed(idx::MODE, mode);
            for (w, h) in [(440, 224), (1100, 560), (2200, 1120)] {
                e.resize(w, h);
                let frame = e.render(1.0);
                assert_eq!((frame.width, frame.height), (w as usize, h as usize));
                let first = frame.pixels[0];
                assert!(frame.pixels.iter().any(|p| *p != first), "skin {skin}, mode {mode}, {w} wide: a blank frame");
            }
        }
    }
    e.resize(1100, 560);
    assert_eq!(e.render(2.0).width, 2200, "a 2x display gets twice the pixels");
}
