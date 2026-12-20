//! RadarVU on OpenPluginSDK: the meter engine (`radarvu_dsp`) behind the SDK's plugin contract,
//! with the identity of 1.x so its sessions open in this version.
//!
//! The audio passes through untouched; the plug-in only measures. The audio thread owns the meter
//! and publishes what the display needs through a seqlock about sixty times a second. The editor
//! never touches the meter: it reads that copy, and asks for a RESET through a counter.

pub mod editor;
mod fast_raster;
pub mod params;
pub mod state;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use openplugin::core::foreign_state::{plist, ForeignStateKind};
use openplugin::core::{AaxIds, AuIds, Seqlock, Vst3Ids};
use openplugin::dri::goodlookindri::spectrum::SampleRing;
use openplugin::prelude::*;
use params::{idx, COUNT, HISTORY_POINTS, REFERENCES, WINDOWS};
use radarvu_dsp::{Meter, Setup, View};

pub use params::PARAMS;

pub static INFO: PluginInfo = PluginInfo::new("com.opengrid.radarvu", "RadarVU", "OpenGrid", "2.0.1", Category::Utility, &PARAMS)
    .with_url("https://github.com/MistaMin/RadarVU")
    .with_editor(true);

/// The meter settings a set of parameter values stands for.
pub fn setup_of(p: &[f32; COUNT]) -> Setup {
    let at = |i: usize, n: usize| (p[i].max(0.0) as usize).min(n - 1);
    Setup {
        mode: p[idx::MODE] as i32,
        target: p[idx::TARGET],
        ceiling: p[idx::CEILING],
        window: WINDOWS[at(idx::WINDOW, WINDOWS.len())],
        kind: p[idx::METER] as i32,
        reference_db: REFERENCES[at(idx::REFERENCE, REFERENCES.len())],
        history_points: HISTORY_POINTS[at(idx::RESOLUTION, HISTORY_POINTS.len())],
        skin: p[idx::SKIN] as i32,
    }
}

/// What the engine shares with its editor.
pub struct Shared {
    /// The meter as the audio thread last published it.
    view: Seqlock<View>,
    /// The audio for the editor's analyser (wait-free; the FFT runs in the editor).
    ring: Arc<SampleRing>,
    /// Counts the RESET clicks; the audio thread clears the meter when it moves.
    reset: AtomicU32,
    /// The FILL and FFT switches. They are not parameters and are not saved, as in 1.x, but they
    /// outlive the editor window.
    fill: AtomicBool,
    fft: AtomicBool,
}

impl Shared {
    pub fn view(&self) -> View {
        self.view.read()
    }

    pub fn ring(&self) -> Arc<SampleRing> {
        self.ring.clone()
    }

    /// Asks the audio thread to clear every measurement. It does so at its next block.
    pub fn request_reset(&self) {
        self.reset.fetch_add(1, Ordering::Relaxed);
    }

    pub fn toggles(&self) -> (bool, bool) {
        (self.fill.load(Ordering::Relaxed), self.fft.load(Ordering::Relaxed))
    }

    pub fn set_toggles(&self, fill: bool, fft: bool) {
        self.fill.store(fill, Ordering::Relaxed);
        self.fft.store(fft, Ordering::Relaxed);
    }
}

pub struct RadarVu {
    p: [f32; COUNT],
    meter: Meter,
    shared: Arc<Shared>,
    resets_seen: u32,
    /// Frames metered since the last publish, and how many make one sixtieth of a second.
    unpublished: usize,
    publish_every: usize,
}

impl Default for RadarVu {
    fn default() -> Self {
        let mut meter = Meter::new(48_000.0);
        let p = params::defaults();
        meter.setup(&setup_of(&p));
        let shared = Arc::new(Shared {
            view: Seqlock::new(meter.view()),
            ring: meter.ring(),
            reset: AtomicU32::new(0),
            fill: AtomicBool::new(true),
            fft: AtomicBool::new(true),
        });
        Self { p, meter, shared, resets_seen: 0, unpublished: 0, publish_every: 800 }
    }
}

impl RadarVu {
    /// Hands the current values to the meter and shows the editor the result at once, so a setting
    /// changes on screen while the host is not running audio.
    fn apply(&mut self) {
        self.meter.setup(&setup_of(&self.p));
        self.publish();
    }

    fn publish(&mut self) {
        self.unpublished = 0;
        self.shared.view.publish(self.meter.view());
    }

    fn set_values(&mut self, values: [f32; COUNT]) {
        for (i, v) in values.into_iter().enumerate() {
            self.p[i] = PARAMS[i].clamp(v);
        }
        self.apply();
    }

    /// The loudness readings (for tests and tools).
    pub fn view(&self) -> View {
        self.meter.view()
    }
}

impl Plugin for RadarVu {
    fn info(&self) -> &'static PluginInfo {
        &INFO
    }

    // As 1.x: every preparation restarts the loudness measurement; the radar trail stays.
    fn prepare(&mut self, sample_rate: f32, _max_block: usize, _channels: usize) {
        self.meter.set_sample_rate(f64::from(sample_rate));
        self.publish_every = (sample_rate / 60.0).max(1.0) as usize;
        self.apply();
    }

    // A meter keeps its measurement when the host stops and starts; the RESET button clears it.
    fn reset(&mut self) {}

    fn set_param(&mut self, id: &str, value: f32) -> bool {
        match params::index_of(id) {
            Some(i) => self.set_param_index(i, value),
            None => false,
        }
    }

    fn set_param_index(&mut self, index: usize, value: f32) -> bool {
        let Some(info) = PARAMS.get(index) else { return false };
        let value = info.clamp(value);
        if value != self.p[index] {
            self.p[index] = value;
            self.apply();
        }
        true
    }

    fn param(&self, id: &str) -> Option<f32> {
        params::index_of(id).map(|i| self.p[i])
    }

    fn process(&mut self, io: &mut [&mut [f32]], frames: usize) {
        let resets = self.shared.reset.load(Ordering::Relaxed);
        if resets != self.resets_seen {
            self.resets_seen = resets;
            self.meter.reset();
        }
        match io {
            [] => return,
            [mono] => self.meter.process(&mono[..frames.min(mono.len())], None),
            [left, right, ..] => {
                let n = frames.min(left.len()).min(right.len());
                self.meter.process(&left[..n], Some(&right[..n]));
            }
        }
        self.unpublished += frames;
        if self.unpublished >= self.publish_every {
            self.publish();
        }
    }

    fn supported_layouts(&self) -> &'static [IoConfig] {
        &[
            IoConfig { input: SpeakerLayout::Stereo, output: SpeakerLayout::Stereo, sidechain: None },
            IoConfig { input: SpeakerLayout::Mono, output: SpeakerLayout::Mono, sidechain: None },
        ]
    }

    fn note_ports(&self) -> NotePorts {
        NotePorts { input: false, output: false }
    }

    fn editor_state(&self) -> Option<EditorState> {
        Some(self.shared.clone())
    }

    fn save_state(&mut self) -> Option<Vec<u8>> {
        Some(state::encode(&self.p))
    }

    fn load_state(&mut self, data: &[u8]) -> bool {
        match state::decode(data) {
            Some(values) => {
                self.set_values(values);
                true
            }
            None => false,
        }
    }

    // 1.x's sessions in VST3, Audio Unit and AAX: the same document inside each format's own wrapping.
    fn foreign_state_kinds(&self) -> &'static [ForeignStateKind] {
        &[ForeignStateKind::Vst3Component, ForeignStateKind::AuClassInfo, ForeignStateKind::AaxChunk]
    }

    fn load_foreign_state(&mut self, kind: ForeignStateKind, data: &[u8]) -> bool {
        let values = match kind {
            ForeignStateKind::Vst3Component => state::decode(data),
            ForeignStateKind::AuClassInfo => {
                plist::parse(data).ok().and_then(|info| info.get("jucePluginState").and_then(|v| v.as_data()).and_then(state::decode))
            }
            // the chunk id (four bytes), then what 1.x saved
            ForeignStateKind::AaxChunk => data.get(4..).and_then(state::decode),
            _ => None,
        };
        match values {
            Some(values) => {
                self.set_values(values);
                true
            }
            None => false,
        }
    }

    // ---- identity of 1.x ----
    fn vst3_ids(&self) -> Option<Vst3Ids> {
        Vst3Ids::from_hex("ABCDEF019182FAEB4F70477252645655", "ABCDEF011234ABCD4F70477252645655")
    }

    fn au_ids(&self) -> Option<AuIds> {
        Some(AuIds { subtype: *b"RdVU", manufacturer: *b"OpGr" })
    }

    fn aax_ids(&self) -> Option<AaxIds> {
        // 1.x's AAX plug-in types: the mono and the stereo layout.
        Some(AaxIds { manufacturer: *b"OpGr", product: *b"RdVU", mono: *b"jcbb", stereo: *b"jccc" })
    }

    fn lv2_uri(&self) -> Option<&'static str> {
        Some("urn:opengrid:radarvu")
    }
}

openplugin::targets::export_clap!(RadarVu, editor = editor::make_editor);
openplugin::targets::export_lv2!(RadarVu, editor = editor::make_editor);
openplugin::targets::export_shell!(RadarVu, editor = editor::make_editor);
