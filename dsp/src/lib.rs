//! RadarVU — a BS.1770-5 loudness meter with a polar radar display.
//!
//! The loudness engine (K-weighting, gating, true peak, LRA) is the verified implementation shared
//! with ArcVu and lives in [`loudness`]. This module adds the radar display: a plan-position-indicator
//! sweep that plots momentary loudness in polar coordinates (angle = time, radius = level) against the
//! delivery target, a small stereo goniometer inset, and a right-hand readout panel.
//!
//! The editor does not draw widgets. [`paint`] returns a scene of drawing commands that the plug-in's
//! editor rasterises. The audio passes through unchanged; this crate only meters.
//!
//! The audio thread owns one [`Meter`] and feeds it. The editor owns a second one that is never fed:
//! it [`Meter::show`]s the [`View`] the audio thread publishes, and [`paint`] draws that.

use std::sync::Arc;

pub mod loudness;
mod extra;
pub mod skin;
use skin::Palette;

use goodlookindri::color::Color;
use goodlookindri::scene::{Cmd, Image, Point, Rect, Scene};
use goodlookindri::spectrum::SampleRing;
use goodlookindri::spectrum_draw::{SpectrumPalette, SpectrumSettings, SpectrumStyle, SpectrumView};

/// Fixed design size. The editor scales the whole face to the window and keeps the aspect ratio.
pub const VIEW_W: f32 = 1100.0;
pub const VIEW_H: f32 = 560.0;

const HEADER_H: f32 = 44.0;
const SCOPE_CX: f32 = 370.0;
const SCOPE_CY: f32 = 268.0;
const SCOPE_R: f32 = 216.0;
const GONIO_CX: f32 = 115.0;
const GONIO_CY: f32 = 415.0;
const GONIO_R: f32 = 64.0;
/// One selected-meter sample per `window / history_len` seconds; the sweep makes one revolution per `window`.
/// Default half-degree spacing; users can select 180, 360, 720 or 1440 points.
const HISTORY: usize = 720;
const MAX_HISTORY: usize = 1440;
pub const HISTORY_POINTS: [usize; 4] = [180, 360, 720, 1440];
// Adjacent fill cells share a colour; their outer edge still uses every history point. Grouping
// four cells avoids hundreds of separately antialiased radial seams and reduces paint overhead.
const FILL_GROUP: usize = 4;
/// Goniometer trace buffer (decimated in the audio path).
const TRACE: usize = 512;
const MAX_POINTS: usize = 9; // points per polyline: curves are drawn in short runs, each with a small box
/// Frames cleaned and metered at a time, whatever the host's block size. `scratch` holds one chunk.
const CHUNK: usize = 4096;

/// Accepted range of the user-set loudness target (LUFS) and true-peak ceiling (dBTP).
pub const TARGET_RANGE: (f32, f32) = (-40.0, -6.0);
pub const CEILING_RANGE: (f32, f32) = (-6.0, 0.0);

fn sane(v: f32, fallback: f32, (lo, hi): (f32, f32)) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { fallback }
}

/// A NaN or infinity from a broken plug-in upstream is metered as silence.
fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// The values the earlier fixed lists offered, kept for migrating old projects.
pub const TARGETS: [f32; 4] = [-23.0, -18.0, -16.0, -14.0];
pub const CEILINGS: [f32; 3] = [-1.0, -2.0, -3.0];
pub const WINDOWS: [f32; 5] = [5.0, 10.0, 15.0, 20.0, 30.0];

// ------------------------------------------------------------------------------------------------
// Ballistic detector (ported from ArcVu). VU galvanometer (IEC 60268-17), sample peak with hold,
// RMS, and the DIN/Nordic/BBC/EBU peak-programme meters (ITU-R BS.645-2 release).
// ------------------------------------------------------------------------------------------------

const ZETA: f32 = 0.82;
const WN: f32 = 14.0;
const SINE_TO_RMS: f32 = std::f32::consts::PI / (2.0 * std::f32::consts::SQRT_2);
const PEAK_RELEASE_SECONDS: f32 = 1.6;
const PEAK_HOLD_S: f32 = 3.0;
const VALUE_HOLD_S: f32 = 5.0;
const CLIP_HOLD_S: f32 = 2.0;
const CORRELATION_TAU_S: f32 = 2000.0 / 48_000.0; // = 0.9995 per sample at 48 kHz
const MAX_CHANNELS: usize = 2;

#[derive(Clone, Copy)]
struct Channel {
    x: f32,               // galvanometer deflection (averaged level, linear)
    v: f32,               // galvanometer velocity
    peak: f32,            // sample peak with hold (linear)
    numeric_peak: f32,
    numeric_peak_hold_t: f32,
    hold: f32,
    over_run: u32,
    rms: f32,             // squared mean
    ppm: f32,             // peak-programme magnitude (non-EBU)
    ppm_slow: f32,        // EBU stage 1
    ppm_fast: f32,        // EBU stage 2
    ppm_third: f32,       // EBU stage 3
    ppm_slow_out: f32,    // EBU slow mode
    meter_hold: f32,      // held reading, dB
    meter_hold_t: f32,
    clip_t: f32,
}

impl Channel {
    fn silent() -> Self {
        Self {
            x: 1.0e-9, v: 0.0, peak: 1.0e-9, numeric_peak: 1.0e-9, numeric_peak_hold_t: 0.0,
            hold: 0.0, over_run: 0, rms: 1.0e-16, ppm: 1.0e-9, ppm_slow: 1.0e-9, ppm_fast: 1.0e-9,
            ppm_third: 1.0e-9, ppm_slow_out: 1.0e-9, meter_hold: -80.0, meter_hold_t: 0.0, clip_t: 0.0,
        }
    }
}

/// Coefficients `meter_process` used to recompute on every chunk. One copy, same expressions.
#[derive(Clone, Copy)]
struct BallCoeff {
    dt: f32,
    release: f32,
    rms_a: f32,
    ppm_atk: f32,
    ppm_rel: f32,
    ebu_c1: f32,
    ebu_c2: f32,
    ebu_c3: f32,
    ebu_release: f32,
    ebu_slow_c: f32,
    corr_keep: f32,
}

/// One channel of the ballistic detector. `EBU` selects the three-stage path; the other arm is the PPM one-pole.
#[inline(always)]
fn meter_channel_step<const EBU: bool>(state: &mut Channel, overs: &mut u32, sample: f32, c: BallCoeff) {
    let rectified = sample.abs() * SINE_TO_RMS;
    let accel = WN * WN * (rectified - state.x) - (2.0 * ZETA * WN) * state.v;
    state.v += accel * c.dt;
    state.x = (state.x + state.v * c.dt).max(1.0e-9);
    let mag = sample.abs().max(1.0e-9);
    if mag >= state.peak {
        state.peak = mag;
        state.hold = PEAK_HOLD_S;
    } else if state.hold > 0.0 {
        state.hold = (state.hold - c.dt).max(0.0);
    } else {
        state.peak = (state.peak * c.release).max(mag);
    }
    if mag >= state.numeric_peak {
        state.numeric_peak = mag;
        state.numeric_peak_hold_t = VALUE_HOLD_S;
    } else if state.numeric_peak_hold_t > 0.0 {
        state.numeric_peak_hold_t = (state.numeric_peak_hold_t - c.dt).max(0.0);
    } else {
        state.numeric_peak = mag;
    }
    if mag > 1.0 {
        state.over_run += 1;
        if state.over_run == 3 { *overs = overs.saturating_add(1); }
    } else {
        state.over_run = 0;
    }
    if mag >= 1.0 { state.clip_t = CLIP_HOLD_S; }
    else { state.clip_t = (state.clip_t - c.dt).max(0.0); }
    state.rms += c.rms_a * (sample * sample - state.rms);
    state.rms = state.rms.max(1.0e-16);
    if EBU {
        let level = sample.abs();
        if level > state.ppm_slow { state.ppm_slow += c.ebu_c1 * (level - state.ppm_slow); } else { state.ppm_slow *= c.ebu_release; }
        if state.ppm_slow > state.ppm_fast { state.ppm_fast += c.ebu_c2 * (state.ppm_slow - state.ppm_fast); } else { state.ppm_fast *= c.ebu_release; }
        if state.ppm_fast > state.ppm_third { state.ppm_third += c.ebu_c3 * (state.ppm_fast - state.ppm_third); } else { state.ppm_third *= c.ebu_release; }
        state.ppm = state.ppm_third.max(1.0e-9);
        state.ppm_slow_out += c.ebu_slow_c * (state.ppm - state.ppm_slow_out);
    } else {
        let coeff = if mag > state.ppm { c.ppm_atk } else { c.ppm_rel };
        state.ppm += coeff * (mag - state.ppm);
        state.ppm = state.ppm.max(1.0e-9);
    }
}

/// Attack/release coefficients for the peak-programme meters (ITU-R BS.645-2 Annex 2 Table 1).
fn ppm_coeff(kind: i32, sr: f32) -> (f32, f32) {
    let (attack_ms, decay_db, decay_s) = match kind {
        5 | 6 => (5.0, 20.0, 1.7),   // DIN and Nordic, Type I
        8 => (5.6, 24.0, 2.8),       // EBU
        7 => (10.0, 26.0, 3.0),      // BBC Type IIa
        _ => (10.0, 20.0, 1.5),
    };
    let atk = 1.0 - (-1.0 / (attack_ms * 0.001 * sr)).exp();
    let rel = 1.0 - (-decay_db / (20.0 * decay_s * sr) * std::f32::consts::LN_10).exp();
    (atk, rel)
}

fn meter_colour(v: f32, p: Palette) -> Color {
    if v <= -100.0 { p.dim } else if v >= 0.0 { p.red } else if v >= -3.0 { p.amber } else { p.green }
}

/// Continuous six-stop heat ramp, chosen to suit the selected screen palette.
fn level_heat(pos: f32, p: Palette) -> Color {
    let t = pos.clamp(0.0, 1.0) * 5.0;
    let i = (t as usize).min(4);
    p.heat[i].mix(p.heat[i + 1], t - i as f32)
}

fn spectrum_settings() -> SpectrumSettings {
    let mut s = SpectrumSettings::default();
    s.style = SpectrumStyle::Multicolour;
    s.size_index = 3; // 4096-point FFT
    // The trace runs through the skin's heat colours from low to high frequency (`range`, set per paint).
    s.palette = SpectrumPalette::Range;
    // 1.x showed the curve alone on the panel: no recessed screen, graticule or bloom.
    s.frame = false;
    s.grid = false;
    s.labels = false;
    s.bloom = 0.0;
    s
}

fn level_colour(v: f32, target: f32, p: Palette) -> Color {
    if v <= -100.0 { return p.dim; }
    let rel = v - target;
    if rel > 3.0 { p.red } else if rel > 1.0 { p.amber } else if rel >= -1.0 { p.green } else { p.blue }
}

fn peak_colour(v: f32, ceiling: f32, p: Palette) -> Color {
    if v <= -100.0 { p.dim } else if v > ceiling { p.red } else if v > ceiling - 1.0 { p.amber } else { p.green }
}

fn db_text(v: f32) -> String {
    if v <= -100.0 { "−−.−".to_string() }
    else if v < -0.049 { format!("−{:.1}", v.abs()) }
    else { format!("{:.1}", v.abs()) }
}

/// The header chips, shared by the drawing code and the click hit-test so the two cannot drift.
pub fn chips() -> [Rect; 12] {
    [
        Rect::new(150.0, 10.0, 96.0, 26.0),  // 0 meter type
        Rect::new(251.0, 10.0, 86.0, 26.0),  // 1 reference
        Rect::new(342.0, 10.0, 118.0, 26.0), // 2 target
        Rect::new(465.0, 10.0, 118.0, 26.0), // 3 ceiling
        Rect::new(588.0, 10.0, 90.0, 26.0),  // 4 window
        Rect::new(683.0, 10.0, 64.0, 26.0),  // 5 fill toggle
        Rect::new(752.0, 10.0, 64.0, 26.0),  // 6 fft toggle
        Rect::new(821.0, 10.0, 72.0, 26.0),  // 7 reset
        Rect::new(898.0, 10.0, 66.0, 26.0),  // 8 radar mode
        Rect::new(969.0, 10.0, 66.0, 26.0),  // 9 spectrum mode
        Rect::new(632.0, 504.0, 172.0, 34.0), // 10 history resolution
        Rect::new(814.0, 504.0, 254.0, 34.0), // 11 skin
    ]
}

pub struct Meter {
    sample_rate: f32,
    loud: loudness::Loudness,
    target: f32,
    ceiling: f32,
    window: f32,
    mode: i32,
    kind: i32,
    reference_db: f32,
    slow_mode: bool,
    aes17: bool,
    history: [f32; MAX_HISTORY],
    history_len: usize,
    skin: i32,
    history_idx: usize,
    history_acc: f64,
    history_step: f64,
    elapsed_frames: u64,
    trace: [[f32; 2]; TRACE],
    trace_idx: usize,
    trace_dec: u32,
    trace_dec_ct: u32,
    channels: [Channel; MAX_CHANNELS],
    overs: u32,
    correlation: f32,
    corr_xy: f32,
    corr_xx: f32,
    corr_yy: f32,
    spectrum_ring: Arc<SampleRing>,
    /// Made by the first spectrum paint, so a meter that only measures never allocates one.
    spectrum: Option<SpectrumView>,
    last_paint_frames: u64,
    scratch: Vec<f32>,
    clean: Vec<f32>,
    /// Made by the first radar paint with the fill on, for the density it is painted at.
    scope_lut: Option<ScopeLut>,
    fill_radius: Vec<f32>,
    fill_colours: Vec<Color>,
    fill_pixels: Vec<u32>,
    /// The loudness readings of the meter this one shows; `None` on a meter that measures.
    shown: Option<loudness::Readings>,
    fill_on: bool,
    fft_on: bool,
    // Per-rate, per-kind ballistics. Same expressions as the old per-chunk math.
    // Refreshed from set_sample_rate/setup; meter_process refreshes if kind or rate was written directly.
    ball_dt: f32,
    ball_release: f32,
    ball_rms_a: f32,
    ball_ppm_atk: f32,
    ball_ppm_rel: f32,
    ball_ebu_c1: f32,
    ball_ebu_c2: f32,
    ball_ebu_c3: f32,
    ball_ebu_release: f32,
    ball_ebu_slow_c: f32,
    ball_corr_keep: f32,
    ball_for_kind: i32,
    ball_for_sr: f32,
}

/// The settings a meter takes from the plug-in's parameters.
#[derive(Clone, Copy)]
pub struct Setup {
    pub mode: i32,           // 0 = radar, 1 = spectrum
    pub target: f32,         // LUFS
    pub ceiling: f32,        // dBTP
    pub window: f32,         // seconds, one radar sweep per window
    pub kind: i32,           // 0 VU, 1 RMS, 2 K-12, 3 K-14, 4 K-20, 5 DIN, 6 NORDIC, 7 BBC, 8 EBU, 9 LOUDNESS
    pub reference_db: f32,   // -20 / -18 / -14 dBFS
    pub history_points: usize, // 180 / 360 / 720 / 1440
    pub skin: i32,
}

/// What the display reads of a meter that runs on the audio thread, as one consistent copy.
#[derive(Clone, Copy)]
pub struct View {
    sample_rate: f32,
    window: f32,
    kind: i32,
    reference_db: f32,
    history: [f32; MAX_HISTORY],
    history_len: usize,
    history_idx: usize,
    history_acc: f64,
    elapsed_frames: u64,
    trace: [[f32; 2]; TRACE],
    trace_idx: usize,
    channels: [Channel; MAX_CHANNELS],
    overs: u32,
    correlation: f32,
    readings: loudness::Readings,
}

impl View {
    /// The loudness readings at the moment of the copy.
    pub fn readings(&self) -> loudness::Readings { self.readings }
    /// Seconds of audio metered since the last reset.
    pub fn elapsed_seconds(&self) -> f64 { self.elapsed_frames as f64 / self.sample_rate as f64 }

    /// A hash of every field that can change the face, for an editor that skips unchanged frames.
    pub fn fingerprint(&self) -> u64 {
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let mut lanes = [0xcbf2_9ce4_8422_2325u64, 0x9e37_79b9_7f4a_7c15, 0xd1b5_4a32_d192_ed03, 0x94d0_49bb_1331_11ebu64];
        let mut n = 0usize;
        macro_rules! mix {
            ($v:expr) => {{
                n += 1;
                let lane = &mut lanes[n & 3];
                *lane = (*lane ^ ($v as u64)).wrapping_mul(PRIME);
            }};
        }
        mix!(self.sample_rate.to_bits());
        mix!(self.window.to_bits());
        mix!(self.kind as u32);
        mix!(self.reference_db.to_bits());
        mix!(self.history_len);
        mix!(self.history_idx);
        mix!(self.history_acc.to_bits());
        mix!(self.elapsed_frames);
        for pair in self.history.chunks_exact(2) {
            mix!(u64::from(pair[0].to_bits()) | (u64::from(pair[1].to_bits()) << 32));
        }
        for [l, r] in &self.trace {
            mix!(u64::from(l.to_bits()) | (u64::from(r.to_bits()) << 32));
        }
        mix!(self.trace_idx);
        for c in &self.channels {
            mix!(c.x.to_bits());
            mix!(c.v.to_bits());
            mix!(c.peak.to_bits());
            mix!(c.numeric_peak.to_bits());
            mix!(c.numeric_peak_hold_t.to_bits());
            mix!(c.hold.to_bits());
            mix!(c.over_run);
            mix!(c.rms.to_bits());
            mix!(c.ppm.to_bits());
            mix!(c.ppm_slow.to_bits());
            mix!(c.ppm_fast.to_bits());
            mix!(c.ppm_third.to_bits());
            mix!(c.ppm_slow_out.to_bits());
            mix!(c.meter_hold.to_bits());
            mix!(c.meter_hold_t.to_bits());
            mix!(c.clip_t.to_bits());
        }
        mix!(self.overs);
        mix!(self.correlation.to_bits());
        let r = &self.readings;
        for v in [r.momentary, r.short_term, r.sliding, r.integrated, r.range, r.true_peak, r.max_momentary, r.max_short_term, r.elapsed, r.sample_peak] {
            mix!(v.to_bits());
        }
        mix!(r.range_stable as u32);
        let mut h = lanes[0] ^ lanes[1].rotate_left(17) ^ lanes[2].rotate_left(31) ^ lanes[3].rotate_left(47);
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^ (h >> 33)
    }
}

impl Meter {
    pub fn new(sample_rate: f64) -> Self {
        let mut m = Self {
            sample_rate: 48_000.0,
            loud: loudness::Loudness::new(sample_rate),
            target: -14.0,
            ceiling: -1.0,
            window: 10.0,
            mode: 0,
            kind: 0,
            reference_db: -18.0,
            slow_mode: false,
            aes17: false,
            history: [loudness::FLOOR; MAX_HISTORY],
            history_len: HISTORY,
            skin: 0,
            history_idx: 0,
            history_acc: 0.0,
            history_step: 10.0 / HISTORY as f64,
            elapsed_frames: 0,
            trace: [[0.0; 2]; TRACE],
            trace_idx: 0,
            trace_dec: 8,
            trace_dec_ct: 0,
            channels: [Channel::silent(); MAX_CHANNELS],
            overs: 0,
            correlation: 0.0,
            corr_xy: 0.0,
            corr_xx: 1.0e-8,
            corr_yy: 1.0e-8,
            spectrum_ring: Arc::new(SampleRing::new()),
            spectrum: None,
            last_paint_frames: 0,
            scratch: Vec::with_capacity(CHUNK),
            clean: vec![0.0; CHUNK * MAX_CHANNELS],
            scope_lut: None,
            fill_radius: Vec::new(),
            fill_colours: Vec::new(),
            fill_pixels: Vec::new(),
            shown: None,
            fill_on: true,
            fft_on: true,
            ball_dt: 0.0,
            ball_release: 0.0,
            ball_rms_a: 0.0,
            ball_ppm_atk: 0.0,
            ball_ppm_rel: 0.0,
            ball_ebu_c1: 0.0,
            ball_ebu_c2: 0.0,
            ball_ebu_c3: 0.0,
            ball_ebu_release: 0.0,
            ball_ebu_slow_c: 0.0,
            ball_corr_keep: 0.0,
            ball_for_kind: i32::MIN,
            ball_for_sr: 0.0,
        };
        m.set_sample_rate(sample_rate);
        m
    }

    /// Sets the rate and restarts the loudness measurement, as every host preparation has always done.
    pub fn set_sample_rate(&mut self, sr: f64) {
        self.sample_rate = sr.clamp(8_000.0, 768_000.0) as f32;
        self.loud.set_sample_rate(sr);
        self.refresh_meter_coeff();
    }

    pub fn setup(&mut self, s: &Setup) {
        self.mode = s.mode;
        self.target = sane(s.target, -14.0, TARGET_RANGE);
        self.ceiling = sane(s.ceiling, -1.0, CEILING_RANGE);
        self.set_window(s.window);
        let kind = s.kind.clamp(0, 9);
        if kind != self.kind { self.kind = kind; self.clear_history(); }
        self.reference_db = s.reference_db.clamp(-36.0, 0.0);
        self.set_history_points(s.history_points);
        self.skin = s.skin.clamp(0, 5);
        self.refresh_meter_coeff();
    }

    /// The radar's colour fill and the spectrum analyser on or off (display only).
    pub fn set_toggles(&mut self, fill: bool, fft: bool) {
        self.fill_on = fill;
        self.fft_on = fft;
    }

    /// Changes whenever the still layer of [`paint_layers`] would.
    pub fn still_key(&self) -> u64 {
        let parts = [self.skin as u32, self.mode as u32, self.kind as u32, self.history_len as u32, self.fill_on as u32, self.fft_on as u32,
            self.target.to_bits(), self.ceiling.to_bits(), self.window.to_bits(), self.reference_db.to_bits()];
        parts.iter().fold(0xcbf2_9ce4_8422_2325, |k, v| (k ^ u64::from(*v)).wrapping_mul(0x0100_0000_01b3))
    }

    /// The ring the spectrum is drawn from; give it to the meter that shows this one.
    pub fn ring(&self) -> Arc<SampleRing> { self.spectrum_ring.clone() }
    pub fn set_ring(&mut self, ring: Arc<SampleRing>) { self.spectrum_ring = ring; }

    /// Drops the analyser's picture (peak holds and averages), as RESET does.
    pub fn clear_spectrum(&mut self) { self.spectrum = None; }

    fn readings(&self) -> loudness::Readings {
        self.shown.unwrap_or_else(|| self.loud.readings())
    }

    /// Everything the display needs, copied (about 10 kB, no allocation).
    pub fn view(&self) -> View {
        View {
            sample_rate: self.sample_rate, window: self.window, kind: self.kind, reference_db: self.reference_db,
            history: self.history, history_len: self.history_len, history_idx: self.history_idx,
            history_acc: self.history_acc, elapsed_frames: self.elapsed_frames,
            trace: self.trace, trace_idx: self.trace_idx, channels: self.channels, overs: self.overs,
            correlation: self.correlation, readings: self.loud.readings(),
        }
    }

    /// Makes this meter show `view`. It is the editor's copy and is never fed audio.
    pub fn show(&mut self, v: &View) {
        self.sample_rate = v.sample_rate;
        self.window = v.window;
        self.kind = v.kind;
        self.reference_db = v.reference_db;
        self.history = v.history;
        self.history_len = v.history_len;
        self.history_idx = v.history_idx;
        self.history_acc = v.history_acc;
        self.elapsed_frames = v.elapsed_frames;
        self.trace = v.trace;
        self.trace_idx = v.trace_idx;
        self.channels = v.channels;
        self.overs = v.overs;
        self.correlation = v.correlation;
        self.shown = Some(v.readings);
    }

    fn set_window(&mut self, seconds: f32) {
        let window = seconds.clamp(1.0, 30.0);
        if window != self.window {
            self.window = window;
            self.clear_history();
        }
        self.loud.set_window(self.window);
        self.history_step = self.window as f64 / self.history_len as f64;
    }

    fn set_history_points(&mut self, points: usize) {
        let points = if HISTORY_POINTS.contains(&points) { points } else { HISTORY };
        if self.history_len != points {
            self.history_len = points;
            self.history_step = self.window as f64 / points as f64;
            self.clear_history();
        }
    }

    /// The current reading of one channel for the selected meter type, in the meter's own dB.
    fn reading(&self, channel: usize) -> f32 {
        if self.kind == 9 { return self.readings().momentary; }
        let state = &self.channels[channel.min(MAX_CHANNELS - 1)];
        let align_peak = 10f32.powf(self.reference_db / 20.0);
        let align_rms = align_peak * std::f32::consts::FRAC_1_SQRT_2;
        let rms_db = 10.0 * state.rms.log10() + if self.aes17 { 3.0103 } else { 0.0 };
        let rms_reading = match self.kind {
            1 => rms_db,
            2 => rms_db - (-12.0),
            3 => rms_db - (-14.0),
            4 => rms_db - (-20.0),
            _ => rms_db - self.reference_db,
        };
        match self.kind {
            8 if self.slow_mode => 20.0 * (state.ppm_slow_out.max(1.0e-9) / align_peak).log10(),
            5 | 6 | 7 | 8 => 20.0 * (state.ppm / align_peak).log10(),
            1..=4 => rms_reading,
            _ => 20.0 * (state.x / align_rms).log10(), // VU
        }
    }

    /// The value the radar plots: the louder channel of the selected meter.
    fn radar_reading(&self) -> f32 {
        self.reading(0).max(self.reading(1))
    }

    /// Numeric peak of one channel on the selected meter's scale (or true peak for LOUDNESS).
    fn peak_db(&self, channel: usize) -> f32 {
        let state = &self.channels[channel.min(MAX_CHANNELS - 1)];
        if self.kind == 9 { return self.readings().true_peak; }
        let align_peak = 10f32.powf(self.reference_db / 20.0);
        match self.kind {
            2 => 20.0 * state.numeric_peak.max(1.0e-9).log10() - (-12.0),
            3 => 20.0 * state.numeric_peak.max(1.0e-9).log10() - (-14.0),
            4 => 20.0 * state.numeric_peak.max(1.0e-9).log10() - (-20.0),
            _ => 20.0 * (state.numeric_peak.max(1.0e-9) / (align_peak * std::f32::consts::FRAC_1_SQRT_2)).log10(),
        }
    }

    fn any_clip(&self) -> bool {
        self.channels[0].clip_t > 0.0 || self.channels[1].clip_t > 0.0
    }

    /// Rebuilds ballistic coefficients from the current rate and kind. Same expressions as the old per-chunk math.
    fn refresh_meter_coeff(&mut self) {
        let sr = self.sample_rate;
        let dt = 1.0 / sr;
        self.ball_dt = dt;
        self.ball_release = (-dt / PEAK_RELEASE_SECONDS).exp();
        self.ball_rms_a = 1.0 - (-1.0 / (300.0 * 0.001 * sr)).exp();
        let (ppm_atk, ppm_rel) = ppm_coeff(self.kind, sr);
        self.ball_ppm_atk = ppm_atk;
        self.ball_ppm_rel = ppm_rel;
        // EBU (8): three amplitude stages fitted to Tech 3205, each releasing 24 dB in 2.8 s.
        self.ball_ebu_c1 = 1.0 - (-1.0 / (2.1834e-3 * sr)).exp();
        self.ball_ebu_c2 = 1.0 - (-1.0 / (0.4374e-3 * sr)).exp();
        self.ball_ebu_c3 = 1.0 - (-1.0 / (0.1167e-3 * sr)).exp();
        self.ball_ebu_release = 10f32.powf(-24.0 / 2.8 / 20.0 / sr);
        self.ball_ebu_slow_c = 1.0 - (-1.0 / (1.15 * sr)).exp();
        // Correlation window: a 41.7 ms time constant at every rate (0.9995 per sample at 48 kHz).
        self.ball_corr_keep = (-1.0 / (CORRELATION_TAU_S * sr)).exp();
        self.ball_for_kind = self.kind;
        self.ball_for_sr = sr;
    }

    /// Ballistic detector + peak/hold/over/clip + correlation. No allocation on this path.
    fn meter_process(&mut self, samples: &[f32], channels: usize) {
        let ch = channels.clamp(1, MAX_CHANNELS);
        let frames = samples.len() / ch;
        // Tests and show() assign kind and sample_rate without setup. Recompute only then.
        if self.ball_for_kind != self.kind || self.ball_for_sr.to_bits() != self.sample_rate.to_bits() {
            self.refresh_meter_coeff();
        }
        if frames > 0 {
            if self.kind == 8 {
                if ch == 2 { self.ballistic::<true, true>(samples, frames); }
                else { self.ballistic::<true, false>(samples, frames); }
            } else if ch == 2 {
                self.ballistic::<false, true>(samples, frames);
            } else {
                self.ballistic::<false, false>(samples, frames);
            }
        }
        let dt = self.ball_dt;
        // Held reading (max with a value hold), per channel.
        let held = [self.reading(0), self.reading(1)];
        for ci in 0..ch {
            let db = held[ci];
            let state = &mut self.channels[ci];
            if db >= state.meter_hold {
                state.meter_hold = db;
                state.meter_hold_t = VALUE_HOLD_S;
            } else if state.meter_hold_t > 0.0 {
                state.meter_hold_t -= dt * frames as f32;
            } else {
                state.meter_hold = db;
            }
        }
    }

    /// Specialized frame loop. Correlation's sqrt and dB map run once, on the final accumulators.
    #[inline(always)]
    fn ballistic<const EBU: bool, const STEREO: bool>(&mut self, samples: &[f32], frames: usize) {
        let c = BallCoeff {
            dt: self.ball_dt,
            release: self.ball_release,
            rms_a: self.ball_rms_a,
            ppm_atk: self.ball_ppm_atk,
            ppm_rel: self.ball_ppm_rel,
            ebu_c1: self.ball_ebu_c1,
            ebu_c2: self.ball_ebu_c2,
            ebu_c3: self.ball_ebu_c3,
            ebu_release: self.ball_ebu_release,
            ebu_slow_c: self.ball_ebu_slow_c,
            corr_keep: self.ball_corr_keep,
        };
        let mut overs = self.overs;
        let mut xx = self.corr_xx;
        let mut yy = self.corr_yy;
        let mut xy = self.corr_xy;
        if STEREO {
            let mut lch = self.channels[0];
            let mut rch = self.channels[1];
            let (pairs, _) = samples.as_chunks::<2>();
            for &[l, r] in pairs {
                meter_channel_step::<EBU>(&mut lch, &mut overs, l, c);
                meter_channel_step::<EBU>(&mut rch, &mut overs, r, c);
                xx = xx * c.corr_keep + l * l;
                yy = yy * c.corr_keep + r * r;
                xy = xy * c.corr_keep + l * r;
            }
            self.channels[0] = lch;
            self.channels[1] = rch;
        } else {
            let mut lch = self.channels[0];
            for &l in samples.iter().take(frames) {
                let r = l;
                meter_channel_step::<EBU>(&mut lch, &mut overs, l, c);
                xx = xx * c.corr_keep + l * l;
                yy = yy * c.corr_keep + r * r;
                xy = xy * c.corr_keep + l * r;
            }
            self.channels[0] = lch;
        }
        self.overs = overs;
        self.corr_xx = xx;
        self.corr_yy = yy;
        self.corr_xy = xy;
        let denom = (xx * yy).sqrt().max(1.0e-12);
        self.correlation = extra::correlation_db(xy / denom);
    }

    /// Meters one block of planar audio: stereo, or mono when `right` is `None`. No allocation.
    pub fn process(&mut self, left: &[f32], right: Option<&[f32]>) {
        let mut clean = std::mem::take(&mut self.clean);
        let frames = right.map_or(left.len(), |r| r.len().min(left.len()));
        let mut start = 0;
        while start < frames {
            let n = CHUNK.min(frames - start).min(clean.len() / MAX_CHANNELS);
            if n == 0 { break; }
            let l = &left[start..start + n];
            match right {
                Some(r) => {
                    for (out, (a, b)) in clean.chunks_exact_mut(2).zip(l.iter().zip(&r[start..start + n])) {
                        out[0] = finite(*a);
                        out[1] = finite(*b);
                    }
                    self.feed(&clean[..n * 2], 2);
                }
                None => {
                    for (out, a) in clean.iter_mut().zip(l) { *out = finite(*a); }
                    self.feed(&clean[..n], 1);
                }
            }
            start += n;
        }
        self.clean = clean;
    }

    /// The same for interleaved samples (`channels` 1 or 2).
    pub fn process_interleaved(&mut self, samples: &[f32], channels: usize) {
        if channels == 0 { return; }
        let ch = channels.clamp(1, MAX_CHANNELS);
        let mut clean = std::mem::take(&mut self.clean);
        let step = (clean.len() / ch * ch).max(ch);
        for chunk in samples.chunks(step) {
            let n = (chunk.len() / ch * ch).min(clean.len());
            for (out, v) in clean[..n].iter_mut().zip(chunk) { *out = finite(*v); }
            self.feed(&clean[..n], ch);
        }
        self.clean = clean;
    }

    /// Feeds the loudness engine, the ballistic detector, and advances the sweep and the trace.
    /// `samples` is at most one chunk of finite, interleaved samples.
    #[inline(always)]
    fn feed(&mut self, samples: &[f32], ch: usize) {
        self.scratch.clear();
        let frames = samples.len() / ch;
        // Hoisted chunk-invariant locals: the loudness and ballistic calls do not change them.
        let sr = self.sample_rate as f64;
        let history_step = self.history_step;
        let history_len = self.history_len;
        let trace_dec = self.trace_dec;
        let cap = self.scratch.capacity();
        let mut history_acc = self.history_acc;
        let mut history_idx = self.history_idx;
        let mut elapsed_frames = self.elapsed_frames;
        let mut trace_dec_ct = self.trace_dec_ct;
        let mut trace_idx = self.trace_idx;
        let mut offset = 0;
        while offset < frames {
            // Advance both detectors only as far as the next history timestamp. Sampling after
            // an entire host block repeated its final reading when the block spanned several bins.
            let until_capture = ((history_step - history_acc) * sr - 1.0e-7)
                .ceil().max(1.0) as usize;
            let n = until_capture.min(frames - offset);
            let chunk = &samples[offset * ch..(offset + n) * ch];
            self.loud.process_interleaved(chunk, ch);
            self.meter_process(chunk, ch);
            let len = self.scratch.len();
            let take = n.min(cap - len);
            {
                let dst = self.scratch.spare_capacity_mut();
                let trace = &mut self.trace;
                if ch == 2 {
                    let (pairs, _) = chunk.as_chunks::<2>();
                    // The zip stops at min(spare, n) == take, so only the kept scratch prefix is
                    // written and there is no per-frame capacity branch.
                    for (d, &[l, r]) in dst.iter_mut().zip(pairs) {
                        d.write(0.5 * (l + r)); // mono mix for the spectrum ring
                    }
                    if trace_dec == 8 {
                        let first = if trace_dec_ct < 8 { 8 - trace_dec_ct } else { 1 } as usize;
                        let mut idx = first - 1;
                        let mut last = usize::MAX;
                        while idx < n {
                            let [l, r] = pairs[idx];
                            trace[trace_idx] = [l, r];
                            trace_idx = (trace_idx + 1) % TRACE;
                            last = idx;
                            idx += 8;
                        }
                        if last == usize::MAX { trace_dec_ct += n as u32; }
                        else { trace_dec_ct = (n - (last + 1)) as u32; }
                    } else if trace_dec == 0 {
                        for &[l, r] in pairs {
                            trace[trace_idx] = [l, r];
                            trace_idx = (trace_idx + 1) % TRACE;
                        }
                        trace_dec_ct = 0;
                    } else {
                        let step = trace_dec as usize;
                        let mut idx = if trace_dec_ct < trace_dec { (trace_dec - trace_dec_ct) as usize - 1 } else { 0 };
                        let mut last = usize::MAX;
                        while idx < n {
                            let [l, r] = pairs[idx];
                            trace[trace_idx] = [l, r];
                            trace_idx = (trace_idx + 1) % TRACE;
                            last = idx;
                            idx += step;
                        }
                        if last == usize::MAX { trace_dec_ct += n as u32; }
                        else { trace_dec_ct = (n - (last + 1)) as u32; }
                    }
                } else if ch == 1 {
                    for (d, &l) in dst.iter_mut().zip(chunk) {
                        d.write(0.5 * (l + l));
                    }
                    if trace_dec == 8 {
                        let first = if trace_dec_ct < 8 { 8 - trace_dec_ct } else { 1 } as usize;
                        let mut idx = first - 1;
                        let mut last = usize::MAX;
                        while idx < n {
                            let l = chunk[idx];
                            trace[trace_idx] = [l, l];
                            trace_idx = (trace_idx + 1) % TRACE;
                            last = idx;
                            idx += 8;
                        }
                        if last == usize::MAX { trace_dec_ct += n as u32; }
                        else { trace_dec_ct = (n - (last + 1)) as u32; }
                    } else if trace_dec == 0 {
                        for &l in chunk {
                            trace[trace_idx] = [l, l];
                            trace_idx = (trace_idx + 1) % TRACE;
                        }
                        trace_dec_ct = 0;
                    } else {
                        let step = trace_dec as usize;
                        let mut idx = if trace_dec_ct < trace_dec { (trace_dec - trace_dec_ct) as usize - 1 } else { 0 };
                        let mut last = usize::MAX;
                        while idx < n {
                            let l = chunk[idx];
                            trace[trace_idx] = [l, l];
                            trace_idx = (trace_idx + 1) % TRACE;
                            last = idx;
                            idx += step;
                        }
                        if last == usize::MAX { trace_dec_ct += n as u32; }
                        else { trace_dec_ct = (n - (last + 1)) as u32; }
                    }
                } else {
                    for (d, frame) in dst.iter_mut().zip(chunk.chunks_exact(ch)) {
                        d.write(0.5 * (frame[0] + frame[1]));
                    }
                    if trace_dec == 8 {
                        let first = if trace_dec_ct < 8 { 8 - trace_dec_ct } else { 1 } as usize;
                        let mut idx = first - 1;
                        let mut last = usize::MAX;
                        while idx < n {
                            let l = chunk[idx * ch];
                            let r = chunk[idx * ch + 1];
                            trace[trace_idx] = [l, r];
                            trace_idx = (trace_idx + 1) % TRACE;
                            last = idx;
                            idx += 8;
                        }
                        if last == usize::MAX { trace_dec_ct += n as u32; }
                        else { trace_dec_ct = (n - (last + 1)) as u32; }
                    } else if trace_dec == 0 {
                        for frame in chunk.chunks_exact(ch) {
                            trace[trace_idx] = [frame[0], frame[1]];
                            trace_idx = (trace_idx + 1) % TRACE;
                        }
                        trace_dec_ct = 0;
                    } else {
                        let step = trace_dec as usize;
                        let mut idx = if trace_dec_ct < trace_dec { (trace_dec - trace_dec_ct) as usize - 1 } else { 0 };
                        let mut last = usize::MAX;
                        while idx < n {
                            trace[trace_idx] = [chunk[idx * ch], chunk[idx * ch + 1]];
                            trace_idx = (trace_idx + 1) % TRACE;
                            last = idx;
                            idx += step;
                        }
                        if last == usize::MAX { trace_dec_ct += n as u32; }
                        else { trace_dec_ct = (n - (last + 1)) as u32; }
                    }
                }
            }
            if take > 0 {
                // SAFETY: `take` values at the tail of `scratch` were just written through `dst`.
                unsafe { self.scratch.set_len(len + take) };
            }
            elapsed_frames += n as u64;
            history_acc += n as f64 / sr;
            if history_acc + 1.0e-12 >= history_step {
                history_acc = (history_acc - history_step).max(0.0);
                self.history[history_idx] = self.radar_reading();
                history_idx = (history_idx + 1) % history_len;
            }
            offset += n;
        }
        self.elapsed_frames = elapsed_frames;
        self.history_acc = history_acc;
        self.history_idx = history_idx;
        self.trace_dec_ct = trace_dec_ct;
        self.trace_idx = trace_idx;
        self.spectrum_ring.push(&[self.scratch.as_slice()]);
    }

    /// Clears the history and sweep when the meter type changes, so the trail never mixes two scales.
    fn clear_history(&mut self) {
        self.history = [loudness::FLOOR; MAX_HISTORY];
        self.history_idx = 0;
        self.history_acc = 0.0;
    }

    /// Clears every measurement and the radar. No allocation.
    pub fn reset(&mut self) {
        self.loud.reset();
        self.clear_history();
        self.elapsed_frames = 0;
        self.trace = [[0.0; 2]; TRACE];
        self.trace_idx = 0;
        self.trace_dec_ct = 0;
        self.channels = [Channel::silent(); MAX_CHANNELS];
        self.overs = 0;
        self.correlation = 0.0;
        self.corr_xy = 0.0;
        self.corr_xx = 1.0e-8;
        self.corr_yy = 1.0e-8;
        self.last_paint_frames = 0;
    }

    fn sweep_angle(&self) -> f32 {
        let turns = self.elapsed_frames as f64 / self.sample_rate as f64 / self.window as f64;
        (turns.fract() * std::f64::consts::TAU) as f32
    }

    fn history_angle(&self, k: usize) -> f32 {
        // Anchor each recorded point to its capture time, not the moving sweep head.
        self.sweep_angle() - (self.history_acc / self.window as f64) as f32 * std::f32::consts::TAU
            - (self.history_len - 1 - k) as f32 * std::f32::consts::TAU / self.history_len as f32
    }
}

/// The whole face on the 1100 x 560 design canvas, as one scene: the still parts, then the moving
/// ones. Text is anchored as the first editor drew it: a centred label has its middle on `at`, a
/// left-aligned one its baseline about a quarter size above.
pub fn paint(m: &mut Meter) -> Scene {
    let (mut scene, moving) = paint_layers(m, 1.0);
    scene.cmds.extend(moving.cmds);
    scene
}

/// The face in two layers: what only a setting changes ([`Meter::still_key`] says when), and what
/// moves with the audio, to be drawn over it every frame. `density` is device pixels per design
/// unit: the radar's colour fill is an image made at that density.
pub fn paint_layers(m: &mut Meter, density: f32) -> (Scene, Scene) {
    let p = skin::palette(m.skin);
    let (mut still, mut moving) = (Scene::new(), Scene::new());
    still.fill_rect(Rect::new(0.0, 0.0, VIEW_W, VIEW_H), p.bg_top, p.bg_bottom, true);
    paint_header(&mut still, m);
    paint_readouts(&mut still, &mut moving, m);
    match m.mode { 1 => paint_spectrum(&mut still, &mut moving, m), _ => paint_radar(&mut still, &mut moving, m, density) }
    paint_preferences(&mut still, m);
    (still, moving)
}

fn chip(s: &mut Scene, p: Palette, r: Rect, label: &str, on: bool) {
    if on {
        s.fill_round(r, p.button_radius, p.active, p.active_bottom, true);
        s.stroke_round(r, p.button_radius, p.phosphor, 1.0);
        s.text(Point::new(r.center().x, r.center().y), label, p.active_text, 11.0, true);
    } else {
        s.fill_round(r, p.button_radius, p.button, p.button_bottom, true);
        s.stroke_round(r, p.button_radius, p.panel_edge, 1.0);
        s.text(Point::new(r.center().x, r.center().y), label, p.label, 11.0, true);
    }
}

fn paint_header(s: &mut Scene, m: &Meter) {
    use std::fmt::Write as _;
    let p = skin::palette(m.skin);
    s.fill_rect(Rect::new(0.0, 0.0, VIEW_W, HEADER_H), p.header, p.header, true);
    s.line(Point::new(0.0, HEADER_H - 0.5), Point::new(VIEW_W, HEADER_H - 0.5), p.panel_edge, 1.0);
    s.text(Point::new(24.0, 27.0), "RADARVU", p.bright, 20.0, false);
    s.text(Point::new(26.0, 39.0), "METER · LUFS", p.label, 10.0, false);
    let [meter, reference, target, ceiling, window, fill, fft, reset, radar, spec, _, _] = chips();
    let mut buf = String::with_capacity(64);
    buf.clear(); write!(buf, "METER {}", extra::kind_name(m.kind)).unwrap();
    chip(s, p, meter, &buf, false);
    buf.clear(); write!(buf, "REF {}", db_text(m.reference_db)).unwrap();
    chip(s, p, reference, &buf, false);
    buf.clear(); write!(buf, "TARGET {} LUFS", db_text(m.target)).unwrap();
    chip(s, p, target, &buf, false);
    buf.clear(); write!(buf, "CEILING {} dBTP", db_text(m.ceiling)).unwrap();
    chip(s, p, ceiling, &buf, false);
    buf.clear(); write!(buf, "SWEEP {} s", m.window.round() as i32).unwrap();
    chip(s, p, window, &buf, false);
    chip(s, p, fill, "FILL", m.fill_on);
    chip(s, p, fft, "FFT", m.fft_on);
    chip(s, p, reset, "↺ RESET", false);
    chip(s, p, radar, "RADAR", m.mode == 0);
    chip(s, p, spec, "SPEC", m.mode == 1);
}

fn paint_preferences(s: &mut Scene, m: &Meter) {
    use std::fmt::Write as _;
    let p = skin::palette(m.skin);
    let controls = chips();
    s.text(Point::new(633.0, 498.0), "RADAR RESOLUTION", p.label, 9.0, false);
    s.text(Point::new(815.0, 498.0), "COLOUR SKIN", p.label, 9.0, false);
    let mut buf = String::with_capacity(64);
    buf.clear(); write!(buf, "POINTS {}  ▾", m.history_len).unwrap();
    chip(s, p, controls[10], &buf, false);
    buf.clear(); write!(buf, "{}  ▾", skin::NAMES[m.skin as usize]).unwrap();
    chip(s, p, controls[11], &buf, false);
}

fn paint_tp_scale(still: &mut Scene, s: &mut Scene, p: Palette, cell: Rect, tp: f32, ceiling: f32) {
    // True-peak scale -6 .. 0 dBTP under the readout, with the ceiling as a red tick.
    let bar = Rect::new(cell.x + 16.0, cell.y + TP_BAR_Y, cell.w - 32.0, 8.0);
    // Ticks are 2 px wide and are kept inside the bar, so a ceiling of 0 dBTP is not cut off.
    let x_of = |db: f32| (bar.x + ((db + 6.0) / 6.0).clamp(0.0, 1.0) * bar.w).clamp(bar.x + 1.0, bar.x + bar.w - 1.0);
    still.fill_rect(bar, p.screen, p.screen, true);
    still.stroke_round(bar, 1.0, p.tick, 1.0);
    still.fill_rect(Rect::new(x_of(ceiling) - 1.0, bar.y - 3.0, 2.0, bar.h + 6.0), p.red, p.red, true);
    if tp > -100.0 {
        s.fill_rect(Rect::new(x_of(tp) - 1.0, bar.y - 1.0, 2.0, bar.h + 2.0), p.white, p.white, true);
    }
}

/// The readout panel and its five cards. The cards are spread evenly with the same margin above
/// the first and below the last, so nothing touches or crosses the panel edge in any skin.
const READOUT_PANEL: Rect = Rect { x: 616.0, y: 52.0, w: 468.0, h: 432.0 };
const READOUT_PAD: f32 = 12.0;
const READOUT_CELL_H: f32 = 75.0;
const TP_BAR_Y: f32 = 62.0; // true-peak bar offset inside its card; the 14 px tick fits in the card

fn readout_cells() -> [Rect; 5] {
    let gap = (READOUT_PANEL.h - 2.0 * READOUT_PAD - 5.0 * READOUT_CELL_H) / 4.0;
    std::array::from_fn(|i| Rect::new(READOUT_PANEL.x + READOUT_PAD + 4.0, READOUT_PANEL.y + READOUT_PAD + i as f32 * (READOUT_CELL_H + gap),
        READOUT_PANEL.w - 2.0 * READOUT_PAD - 8.0, READOUT_CELL_H))
}

fn paint_readouts(still: &mut Scene, s: &mut Scene, m: &Meter) {
    let p = skin::palette(m.skin);
    let panel = READOUT_PANEL;
    still.fill_round(panel, p.panel_radius, p.panel, p.panel, true);
    still.stroke_round(panel, p.panel_radius, p.panel_edge, 1.5);
    if p.hardware {
        for x in [623.0, 1077.0] {
            for y in [59.0, 477.0] {
                still.fill_ellipse_solid(Rect::new(x - 2.5, y - 2.5, 5.0, 5.0), p.tick);
                still.line(Point::new(x - 1.5, y), Point::new(x + 1.5, y), p.screen, 0.8);
            }
        }
    }
    let r = m.readings();
    // (label, value text, colour, true-peak cell?)
    let cells: [(&str, String, Color, bool); 5] = [
        ("MOMENTARY", format!("{} LUFS", db_text(r.momentary)), level_colour(r.momentary, m.target, p), false),
        ("SHORT-TERM 3 s", format!("{} LUFS", db_text(r.short_term)), level_colour(r.short_term, m.target, p), false),
        ("INTEGRATED", format!("{} LUFS", db_text(r.integrated)), level_colour(r.integrated, m.target, p), false),
        ("TRUE PEAK dBTP", format!("{} dBTP", db_text(r.true_peak)), peak_colour(r.true_peak, m.ceiling, p), true),
        ("LOUDNESS RANGE", if r.range_stable == 1 { format!("{:.1} LU", r.range) } else { "settling".to_string() },
         if r.range_stable == 1 { p.bright } else { p.dim }, false),
    ];
    for ((label, text, colour, is_tp), cell) in cells.into_iter().zip(readout_cells()) {
        let y = cell.y;
        still.fill_round(cell, p.panel_radius.min(9.0), p.cell, p.cell_bottom, true);
        still.stroke_round(cell, p.panel_radius.min(9.0), p.panel_edge, 1.0);
        still.text(Point::new(648.0, y + 21.0), label, p.label, 11.0, false);
        s.text(Point::new(646.0, y + 58.0), text, colour, 30.0, false);
        if is_tp {
            paint_tp_scale(still, s, p, cell, r.true_peak, m.ceiling);
        } else {
            s.fill_rect(Rect::new(648.0, y + 65.0, 404.0, 3.0), colour, colour, true);
        }
    }
}

fn dashed_circle(s: &mut Scene, cx: f32, cy: f32, r: f32, color: Color, width: f32) {
    let steps = 72;
    let seg = std::f32::consts::TAU / steps as f32;
    for i in (0..steps).step_by(2) {
        s.stroke_arc(Point::new(cx, cy), r, i as f32 * seg, (i as f32 + 0.6) * seg, color, width);
    }
}

fn paint_radar(still: &mut Scene, s: &mut Scene, m: &mut Meter, density: f32) {
    let p = skin::palette(m.skin);
    let (cx, cy, r) = (SCOPE_CX, SCOPE_CY, SCOPE_R);
    // Bezel and face.
    still.fill_ellipse_solid(Rect::new(cx - r - 10.0, cy - r - 10.0, (r + 10.0) * 2.0, (r + 10.0) * 2.0), p.bezel);
    still.stroke_ellipse(Rect::new(cx - r - 10.0, cy - r - 10.0, (r + 10.0) * 2.0, (r + 10.0) * 2.0), p.panel_edge, 1.5);
    still.fill_ellipse_solid(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), p.screen);
    still.stroke_ellipse(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), p.phosphor.with_alpha(0.35), 1.0);
    if p.hardware {
        still.stroke_ellipse(Rect::new(cx - r - 7.0, cy - r - 7.0, (r + 7.0) * 2.0, (r + 7.0) * 2.0), p.tick, 1.0);
    }
    if p.scanlines {
        for y in (-212..213).step_by(4) {
            let dy = y as f32;
            let dx = (r * r - dy * dy).sqrt();
            still.line(Point::new(cx - dx, cy + dy), Point::new(cx + dx, cy + dy), p.phosphor.with_alpha(0.045), 0.6);
        }
    }

    // Grid rings + labels on the selected meter's scale.
    for frac in [0.25f32, 0.5, 0.75, 1.0] {
        let rr = r * frac;
        still.stroke_ellipse(Rect::new(cx - rr, cy - rr, rr * 2.0, rr * 2.0), p.grid, 1.0);
        still.text(Point::new(cx + 6.0, cy - rr + 6.0), extra::scale_label(m.kind, frac), p.label, 9.0, false);
    }
    // Crosshair.
    still.line(Point::new(cx - r, cy), Point::new(cx + r, cy), p.grid, 1.0);
    still.line(Point::new(cx, cy - r), Point::new(cx, cy + r), p.grid, 1.0);
    // Diagonal half-spokes.
    for k in [1usize, 3, 5, 7] {
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        let (sx, sy) = (a.cos(), a.sin());
        still.line(Point::new(cx + sx * r * 0.5, cy - sy * r * 0.5), Point::new(cx + sx * r, cy - sy * r), p.grid, 1.0);
    }
    // Outer ticks every 15 degrees.
    for k in 0..24 {
        let a = k as f32 * std::f32::consts::TAU / 24.0;
        let (sx, sy) = (a.cos(), a.sin());
        still.line(Point::new(cx + sx * (r - 6.0), cy - sy * (r - 6.0)), Point::new(cx + sx * r, cy - sy * r), p.tick, 1.0);
    }

    // Reference ring: the delivery target for LOUDNESS, or the 0 mark for the amplitude meters.
    if m.kind == 9 {
        dashed_circle(still, cx, cy, r * extra::position(9, m.target), p.green.with_alpha(0.9), 1.5);
    } else {
        dashed_circle(still, cx, cy, r * extra::position(m.kind, 0.0), p.white.with_alpha(0.35), 1.0);
    }

    // The sweep's phosphor trail, then the sweep line and head.
    paint_trail(s, m, density);
    paint_sweep(s, m);

    // Stereo goniometer inset and the meter numeric readout.
    paint_gonio(still, s, m);
    paint_meter_readout(still, s, m);
}

/// Share of the screen colour mixed into the fill at the oldest and newest ends of the trail. The
/// newest part keeps most of its heat colour; the contour drawn over it supplies the edge definition.
const FILL_OLDEST_BG: f32 = 0.85;
const FILL_NEWEST_BG: f32 = 0.3;

/// For every device pixel of the scope's box: its angle as a fraction of a turn (anticlockwise
/// from three o'clock, as the trail is plotted) and its distance from the hub in design units.
/// Built once per density, so a frame's fill costs a table read per pixel and no trigonometry.
struct ScopeLut {
    density: f32,
    x0: usize,
    y0: usize,
    side: usize,
    turn: Vec<f32>,
    dist: Vec<f32>,
}

impl ScopeLut {
    fn new(density: f32) -> Self {
        let reach = SCOPE_R + 1.0;
        let x0 = ((SCOPE_CX - reach) * density).floor().max(0.0) as usize;
        let y0 = ((SCOPE_CY - reach) * density).floor().max(0.0) as usize;
        let side = (2.0 * reach * density).ceil() as usize + 1;
        let mut turn = Vec::with_capacity(side * side);
        let mut dist = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let dx = ((x0 + x) as f32 + 0.5) / density - SCOPE_CX;
                let dy = SCOPE_CY - ((y0 + y) as f32 + 0.5) / density;
                turn.push((dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0));
                dist.push(dx.hypot(dy));
            }
        }
        Self { density, x0, y0, side, turn, dist }
    }

    /// Union of the axis-aligned bounds of the annular sector `radius` × `width` turns from `start`
    /// and the centre, in design coordinates (x right, y down).
    fn sector_bounds(b: &mut [f64; 4], cx: f64, cy: f64, start: f64, width: f64, radius: f64) {
        let t0 = start.rem_euclid(1.0);
        let mut add = |t: f64| {
            let a = std::f64::consts::TAU * t;
            let (s, c) = a.sin_cos();
            let x = cx + radius * c;
            let y = cy - radius * s;
            b[0] = b[0].min(x);
            b[1] = b[1].max(x);
            b[2] = b[2].min(y);
            b[3] = b[3].max(y);
        };
        add(t0);
        add(t0 + width);
        for cardinal in [0.0, 0.25, 0.5, 0.75] {
            if width >= 1.0 || (cardinal - t0).rem_euclid(1.0) <= width {
                add(cardinal);
            }
        }
        b[0] = b[0].min(cx);
        b[1] = b[1].max(cx);
        b[2] = b[2].min(cy);
        b[3] = b[3].max(cy);
    }

    /// Pixel index range `[x0, x1) × [y0, y1)` covering the design-space bounds plus a margin, for
    /// the 1:1 blit (`density` equal to the LUT density).
    fn crop_range(&self, bounds: [f64; 4]) -> (usize, usize, usize, usize) {
        let (k, sx, sy) = (self.density as f64, self.x0 as f64, self.y0 as f64);
        let margin = 4.0;
        let xlo = ((bounds[0] - margin) * k - sx - 0.5).floor() as i64 - 2;
        let xhi = ((bounds[1] + margin) * k - sx - 0.5).ceil() as i64 + 3;
        let ylo = ((bounds[2] - margin) * k - sy - 0.5).floor() as i64 - 2;
        let yhi = ((bounds[3] + margin) * k - sy - 0.5).ceil() as i64 + 3;
        let side = self.side as i64;
        let x0 = xlo.clamp(0, side) as usize;
        let x1 = xhi.clamp(0, side) as usize;
        let y0 = ylo.clamp(0, side) as usize;
        let y1 = yhi.clamp(0, side) as usize;
        (x0, x1, y0, y1)
    }

    /// One row of the fill in the reference per-pixel arithmetic (scalar fallback and tail).
    fn fill_row_scalar(turn: &[f32], dist: &[f32], out: &mut [u32], radius: &[f32], colours: &[Color], newest: f32, len: usize, len_m1: f32, len_f: f32, k: f32) {
        for ((o, &turn), &distance) in out.iter_mut().zip(turn).zip(dist) {
            let at = len_m1 - (newest - turn).rem_euclid(1.0) * len_f;
            let i = (at.max(0.0) as usize).min(len - 2);
            let edge = radius[i] + (radius[i + 1] - radius[i]) * (at - i as f32);
            let outer = (edge - distance) * k + 0.5;
            let spoke = at * std::f32::consts::TAU / len_f * distance * k + 0.5;
            let cover = outer.min(spoke).clamp(0.0, 1.0);
            *o = if cover > 0.0 {
                let c = colours[i / FILL_GROUP].0;
                let ch = |shift: u32| (((c >> shift) & 255) as f32 * cover + 0.5) as u32;
                ((255.0 * cover + 0.5) as u32) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0)
            } else {
                0
            };
        }
    }

    /// Fills one row four pixels at a time with the same f32 operation order and rounding per lane,
    /// then the scalar tail.
    fn fill_row(turn: &[f32], dist: &[f32], out: &mut [u32], radius: &[f32], colours: &[Color], newest: f32, len: usize, len_m1: f32, len_f: f32, k: f32) {
        #[cfg(target_arch = "aarch64")]
        {
            // SAFETY: aarch64 always has NEON.
            unsafe { Self::fill_row_neon(turn, dist, out, radius, colours, newest, len, len_m1, len_f, k) };
            return;
        }
        #[cfg(target_arch = "x86_64")]
        {
            // SAFETY: SSE2 is part of the x86_64 baseline.
            unsafe { Self::fill_row_sse2(turn, dist, out, radius, colours, newest, len, len_m1, len_f, k) };
            return;
        }
        #[allow(unreachable_code)]
        Self::fill_row_scalar(turn, dist, out, radius, colours, newest, len, len_m1, len_f, k);
    }

    #[cfg(target_arch = "aarch64")]
    unsafe fn fill_row_neon(turn: &[f32], dist: &[f32], out: &mut [u32], radius: &[f32], colours: &[Color], newest: f32, len: usize, len_m1: f32, len_f: f32, k: f32) {
        use std::arch::aarch64::*;
        let n = out.len() & !3;
        let zero = vdupq_n_f32(0.0);
        let one = vdupq_n_f32(1.0);
        let half = vdupq_n_f32(0.5);
        let c255 = vdupq_n_f32(255.0);
        let newest_v = vdupq_n_f32(newest);
        let len_v = vdupq_n_f32(len_f);
        let lm1_v = vdupq_n_f32(len_m1);
        let lm2_v = vdupq_n_f32((len - 2) as f32);
        let k_v = vdupq_n_f32(k);
        let tau_v = vdupq_n_f32(std::f32::consts::TAU);
        let mut x = 0usize;
        while x < n {
            let t = vld1q_f32(turn.as_ptr().add(x));
            let d = vld1q_f32(dist.as_ptr().add(x));
            let diff = vsubq_f32(newest_v, t);
            let r = vbslq_f32(vcltq_f32(diff, zero), vaddq_f32(diff, one), diff);
            let at = vsubq_f32(lm1_v, vmulq_f32(r, len_v));
            let clamped = vminq_f32(vmaxq_f32(at, zero), lm2_v);
            let iv = vcvtq_s32_f32(clamped);
            let frac = vsubq_f32(at, vcvtq_f32_s32(iv));
            let mut idx = [0i32; 4];
            vst1q_s32(idx.as_mut_ptr(), iv);
            let (i0, i1, i2, i3) = (idx[0] as usize, idx[1] as usize, idx[2] as usize, idx[3] as usize);
            let ri = vld1q_f32([radius[i0], radius[i1], radius[i2], radius[i3]].as_ptr());
            let ri1 = vld1q_f32([radius[i0 + 1], radius[i1 + 1], radius[i2 + 1], radius[i3 + 1]].as_ptr());
            let edge = vaddq_f32(ri, vmulq_f32(vsubq_f32(ri1, ri), frac));
            let outer = vaddq_f32(vmulq_f32(vsubq_f32(edge, d), k_v), half);
            let spoke = vaddq_f32(vmulq_f32(vmulq_f32(vdivq_f32(vmulq_f32(at, tau_v), len_v), d), k_v), half);
            let cover = vminq_f32(vmaxq_f32(vminq_f32(outer, spoke), zero), one);
            let mask = vcgtq_f32(cover, zero);
            let c = [colours[i0 / FILL_GROUP].0, colours[i1 / FILL_GROUP].0, colours[i2 / FILL_GROUP].0, colours[i3 / FILL_GROUP].0];
            let cr = vld1q_f32([((c[0] >> 16) & 255) as f32, ((c[1] >> 16) & 255) as f32, ((c[2] >> 16) & 255) as f32, ((c[3] >> 16) & 255) as f32].as_ptr());
            let cg = vld1q_f32([((c[0] >> 8) & 255) as f32, ((c[1] >> 8) & 255) as f32, ((c[2] >> 8) & 255) as f32, ((c[3] >> 8) & 255) as f32].as_ptr());
            let cb = vld1q_f32([(c[0] & 255) as f32, (c[1] & 255) as f32, (c[2] & 255) as f32, (c[3] & 255) as f32].as_ptr());
            let ar = vreinterpretq_u32_s32(vcvtq_s32_f32(vaddq_f32(vmulq_f32(c255, cover), half)));
            let rr = vreinterpretq_u32_s32(vcvtq_s32_f32(vaddq_f32(vmulq_f32(cr, cover), half)));
            let gg = vreinterpretq_u32_s32(vcvtq_s32_f32(vaddq_f32(vmulq_f32(cg, cover), half)));
            let bb = vreinterpretq_u32_s32(vcvtq_s32_f32(vaddq_f32(vmulq_f32(cb, cover), half)));
            let packed = vorrq_u32(vshlq_n_u32(ar, 24), vorrq_u32(vshlq_n_u32(rr, 16), vorrq_u32(vshlq_n_u32(gg, 8), bb)));
            vst1q_u32(out.as_mut_ptr().add(x), vandq_u32(packed, mask));
            x += 4;
        }
        if n < out.len() {
            Self::fill_row_scalar(&turn[n..], &dist[n..], &mut out[n..], radius, colours, newest, len, len_m1, len_f, k);
        }
    }

    #[cfg(target_arch = "x86_64")]
    unsafe fn fill_row_sse2(turn: &[f32], dist: &[f32], out: &mut [u32], radius: &[f32], colours: &[Color], newest: f32, len: usize, len_m1: f32, len_f: f32, k: f32) {
        use std::arch::x86_64::*;
        let n = out.len() & !3;
        let zero = _mm_set1_ps(0.0);
        let one = _mm_set1_ps(1.0);
        let half = _mm_set1_ps(0.5);
        let c255 = _mm_set1_ps(255.0);
        let newest_v = _mm_set1_ps(newest);
        let len_v = _mm_set1_ps(len_f);
        let lm1_v = _mm_set1_ps(len_m1);
        let lm2_v = _mm_set1_ps((len - 2) as f32);
        let k_v = _mm_set1_ps(k);
        let tau_v = _mm_set1_ps(std::f32::consts::TAU);
        let mut x = 0usize;
        while x < n {
            let t = _mm_loadu_ps(turn.as_ptr().add(x));
            let d = _mm_loadu_ps(dist.as_ptr().add(x));
            let diff = _mm_sub_ps(newest_v, t);
            let neg = _mm_cmplt_ps(diff, zero);
            let r = _mm_or_ps(_mm_and_ps(neg, _mm_add_ps(diff, one)), _mm_andnot_ps(neg, diff));
            let at = _mm_sub_ps(lm1_v, _mm_mul_ps(r, len_v));
            let clamped = _mm_min_ps(_mm_max_ps(at, zero), lm2_v);
            let iv = _mm_cvttps_epi32(clamped);
            let frac = _mm_sub_ps(at, _mm_cvtepi32_ps(iv));
            let mut idx = [0i32; 4];
            _mm_storeu_si128(idx.as_mut_ptr() as *mut __m128i, iv);
            let (i0, i1, i2, i3) = (idx[0] as usize, idx[1] as usize, idx[2] as usize, idx[3] as usize);
            let ri = _mm_loadu_ps([radius[i0], radius[i1], radius[i2], radius[i3]].as_ptr());
            let ri1 = _mm_loadu_ps([radius[i0 + 1], radius[i1 + 1], radius[i2 + 1], radius[i3 + 1]].as_ptr());
            let edge = _mm_add_ps(ri, _mm_mul_ps(_mm_sub_ps(ri1, ri), frac));
            let outer = _mm_add_ps(_mm_mul_ps(_mm_sub_ps(edge, d), k_v), half);
            let spoke = _mm_add_ps(_mm_mul_ps(_mm_mul_ps(_mm_div_ps(_mm_mul_ps(at, tau_v), len_v), d), k_v), half);
            let cover = _mm_min_ps(_mm_max_ps(_mm_min_ps(outer, spoke), zero), one);
            let mask = _mm_cmpgt_ps(cover, zero);
            let c = [colours[i0 / FILL_GROUP].0, colours[i1 / FILL_GROUP].0, colours[i2 / FILL_GROUP].0, colours[i3 / FILL_GROUP].0];
            let cr = _mm_loadu_ps([((c[0] >> 16) & 255) as f32, ((c[1] >> 16) & 255) as f32, ((c[2] >> 16) & 255) as f32, ((c[3] >> 16) & 255) as f32].as_ptr());
            let cg = _mm_loadu_ps([((c[0] >> 8) & 255) as f32, ((c[1] >> 8) & 255) as f32, ((c[2] >> 8) & 255) as f32, ((c[3] >> 8) & 255) as f32].as_ptr());
            let cb = _mm_loadu_ps([(c[0] & 255) as f32, (c[1] & 255) as f32, (c[2] & 255) as f32, (c[3] & 255) as f32].as_ptr());
            let ar = _mm_cvttps_epi32(_mm_add_ps(_mm_mul_ps(c255, cover), half));
            let rr = _mm_cvttps_epi32(_mm_add_ps(_mm_mul_ps(cr, cover), half));
            let gg = _mm_cvttps_epi32(_mm_add_ps(_mm_mul_ps(cg, cover), half));
            let bb = _mm_cvttps_epi32(_mm_add_ps(_mm_mul_ps(cb, cover), half));
            let packed = _mm_or_si128(_mm_slli_epi32::<24>(ar), _mm_or_si128(_mm_slli_epi32::<16>(rr), _mm_or_si128(_mm_slli_epi32::<8>(gg), bb)));
            _mm_storeu_si128(out.as_mut_ptr().add(x) as *mut __m128i, _mm_and_si128(packed, _mm_castps_si128(mask)));
            x += 4;
        }
        if n < out.len() {
            Self::fill_row_scalar(&turn[n..], &dist[n..], &mut out[n..], radius, colours, newest, len, len_m1, len_f, k);
        }
    }
}

/// The filled multicolour history as one image: every history point is followed, in groups of
/// `FILL_GROUP` that share a colour fading with age. Drawing it as polygons cost the rasteriser a
/// test of every edge at every pixel of every sector's box; this reads one table entry per pixel.
/// The ring buffer wraps in memory, not in time: the newest point is never joined back to the oldest.
fn trail_fill(m: &mut Meter, density: f32) -> (Image, Rect) {
    let k = density.clamp(0.25, 2.0); // above 2 texels per unit the canvas scales the image up
    if m.scope_lut.as_ref().is_none_or(|l| l.density != k) {
        m.scope_lut = Some(ScopeLut::new(k));
    }
    let p = skin::palette(m.skin);
    let len = m.history_len;
    let mut radius = std::mem::take(&mut m.fill_radius);
    let mut colours = std::mem::take(&mut m.fill_colours);
    radius.clear();
    colours.clear();
    for i in 0..len {
        radius.push(extra::position(m.kind, m.history[(m.history_idx + i) % len]) * SCOPE_R);
    }
    for start in (0..len - 1).step_by(FILL_GROUP) {
        let middle = (start + (start + FILL_GROUP).min(len - 1)) / 2;
        let heat = level_heat(extra::position(m.kind, m.history[(m.history_idx + middle) % len]), p);
        let t = middle as f32 / (len - 1) as f32;
        colours.push(heat.mix(p.screen, FILL_OLDEST_BG + (FILL_NEWEST_BG - FILL_OLDEST_BG) * t));
    }
    let newest = (m.history_angle(len - 1) / std::f32::consts::TAU).rem_euclid(1.0);
    let lut = m.scope_lut.as_ref().expect("made above");
    let finite = newest.is_finite() && radius.iter().all(|r| r.is_finite());
    let (i0, i1, j0, j1) = if density == k && finite {
        // The fill is nonzero only inside the active history wedge (plus the narrow gap ahead of
        // the newest point, where the first segment extrapolates) and a pixel of the centre. Bound
        // those exactly, then crop the image so the rasteriser blits only that box.
        let len_f = len as f32;
        let mut lo = usize::MAX;
        let mut hi = 0usize;
        let mut maxr = 0.0f32;
        for i in 0..len - 1 {
            if radius[i] > 0.0 || radius[i + 1] > 0.0 {
                lo = lo.min(i);
                hi = i;
            }
        }
        for &r in &radius {
            if r > maxr {
                maxr = r;
            }
        }
        let newest = newest as f64;
        let mut b = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
        let slack = 1.0e-4;
        if lo != usize::MAX {
            let at_lo = lo as f32;
            let at_hi = hi as f32 + 1.0;
            let r_hi = (((len - 1) as f32 - at_lo) / len_f) as f64;
            let r_lo = (((len - 1) as f32 - at_hi) / len_f).max(0.0) as f64;
            ScopeLut::sector_bounds(&mut b, SCOPE_CX as f64, SCOPE_CY as f64, newest - r_hi - slack, r_hi - r_lo + 2.0 * slack, maxr as f64);
        }
        // Gap ahead of the newest point: at in (-1, 0), segment 0 extrapolated backwards.
        let (r0, r1) = (radius[0] as f64, radius[1] as f64);
        let a = r0 + 0.5 / k as f64;
        let bcoef = r0 - r1;
        let gap_r = if bcoef <= 0.0 {
            a
        } else {
            let c = 0.5 * len as f64 / (std::f64::consts::TAU * k as f64);
            let astar = (-a + (a * a + 4.0 * bcoef * c).sqrt()) / (2.0 * bcoef);
            if astar >= 1.0 { (a + bcoef).min(c) } else { (a + (a * a + 4.0 * bcoef * c).sqrt()) / 2.0 }
        };
        ScopeLut::sector_bounds(&mut b, SCOPE_CX as f64, SCOPE_CY as f64, newest - slack, 1.0 / len as f64 + 2.0 * slack, gap_r);
        lut.crop_range(b)
    } else {
        (0, lut.side, 0, lut.side)
    };
    let (bw, bh) = (i1 - i0, j1 - j0);
    let mut pixels = std::mem::take(&mut m.fill_pixels);
    pixels.clear();
    pixels.resize(bw * bh, 0);
    let len_minus_1 = (len - 1) as f32;
    let len_f = len as f32;
    let side = lut.side;
    for y in j0..j1 {
        let row = y * side;
        let out_row = (y - j0) * bw;
        let turn_row = &lut.turn[row + i0..row + i1];
        let dist_row = &lut.dist[row + i0..row + i1];
        let out = &mut pixels[out_row..out_row + bw];
        if finite {
            ScopeLut::fill_row(turn_row, dist_row, out, &radius, &colours, newest, len, len_minus_1, len_f, k);
        } else {
            ScopeLut::fill_row_scalar(turn_row, dist_row, out, &radius, &colours, newest, len, len_minus_1, len_f, k);
        }
    }
    let cropped = i0 != 0 || j0 != 0 || bw != side || bh != side;
    let dest = if cropped {
        Rect::new((lut.x0 + i0) as f32 / k, (lut.y0 + j0) as f32 / k, bw as f32 / k, bh as f32 / k)
    } else {
        let side = lut.side as f32 / k;
        Rect::new(lut.x0 as f32 / k, lut.y0 as f32 / k, side, side)
    };
    let image = Image::new(bw as u32, bh as u32, &pixels[..]);
    m.fill_radius = radius;
    m.fill_colours = colours;
    m.fill_pixels = pixels;
    (image, dest)
}

fn paint_trail(s: &mut Scene, m: &mut Meter, density: f32) {
    let p = skin::palette(m.skin);
    if m.fill_on {
        let (image, dest) = trail_fill(m, density);
        s.image(&Arc::new(image), dest, 1.0);
    }
    // history_angle(k) is sweep_angle() - (history_acc / window) as f32 * TAU - its own k term.
    // The first two terms are frame-constant, so they are computed once here with the same f32
    // operations history_angle performs; every point below is then bit-identical to history_angle(k).
    let base = m.sweep_angle() - (m.history_acc / m.window as f64) as f32 * std::f32::consts::TAU;
    let len = m.history_len;
    let len_f = len as f32;
    let mut i = m.history_idx % len;
    let mut shared = None;
    // The moving scene still receives this run's contour, the sweep, the gonio trace and the
    // readout texts (~350 cmds); reserve once so the cmds Vec does not grow by doubling mid-frame.
    s.cmds.reserve(len.saturating_sub(2) / (MAX_POINTS - 1) + 271);
    // Keep a crisp contour visible with either fill setting. Each short run has its own alpha
    // (older is fainter), with one shared endpoint so there are no gaps between runs. Short runs
    // also keep each one's box small, which is what the rasteriser's cost follows.
    for start in (0..len - 1).step_by(MAX_POINTS - 1) {
        let end = (start + MAX_POINTS - 1).min(len - 1);
        let mut seg = Vec::with_capacity(end - start + 1);
        // Every run after the first opens with the previous run's shared endpoint.
        if let Some(pt) = shared.take() {
            seg.push(pt);
        }
        for k in start + seg.len()..=end {
            let angle = base - (len - 1 - k) as f32 * std::f32::consts::TAU / len_f;
            let radius = extra::position(m.kind, m.history[i]) * SCOPE_R;
            let pt = Point::new(SCOPE_CX + radius * angle.cos(), SCOPE_CY - radius * angle.sin());
            seg.push(pt);
            shared = Some(pt);
            i += 1;
            if i == len {
                i = 0;
            }
        }
        let alpha = 0.15 + 0.8 * end as f32 / (len - 1) as f32;
        s.stroke_poly(seg, p.phosphor.with_alpha(alpha), 1.2, false);
    }
}

fn paint_sweep(s: &mut Scene, m: &Meter) {
    let p = skin::palette(m.skin);
    let value = m.radar_reading();
    let a = m.sweep_angle();
    let head_r = extra::position(m.kind, value) * SCOPE_R;
    let (dx, dy) = (a.cos(), a.sin());
    // Afterglow.
    for k in 1..=4 {
        let aa = a - k as f32 * 0.03;
        s.line(
            Point::new(SCOPE_CX, SCOPE_CY),
            Point::new(SCOPE_CX + aa.cos() * SCOPE_R, SCOPE_CY - aa.sin() * SCOPE_R),
            p.phosphor.with_alpha(0.14 / k as f32),
            1.0,
        );
    }
    // Main sweep to the level head.
    s.line(Point::new(SCOPE_CX, SCOPE_CY), Point::new(SCOPE_CX + dx * head_r, SCOPE_CY - dy * head_r), p.phosphor, 2.0);
    s.fill_ellipse_solid(Rect::new(SCOPE_CX + dx * head_r - 3.0, SCOPE_CY - dy * head_r - 3.0, 6.0, 6.0), p.phosphor);
    s.fill_ellipse_solid(Rect::new(SCOPE_CX - 3.0, SCOPE_CY - 3.0, 6.0, 6.0), p.phosphor.with_alpha(0.6));
}

fn paint_gonio(still: &mut Scene, s: &mut Scene, m: &Meter) {
    let p = skin::palette(m.skin);
    let (cx, cy, r) = (GONIO_CX, GONIO_CY, GONIO_R);
    still.fill_ellipse_solid(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), p.screen);
    still.stroke_ellipse(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), p.panel_edge, 1.5);
    still.line(Point::new(cx - r, cy), Point::new(cx + r, cy), p.grid, 1.0);
    still.line(Point::new(cx, cy - r), Point::new(cx, cy + r), p.grid, 1.0);
    still.text(Point::new(cx, cy - r - 8.0), "STEREO", p.label, 9.0, true);

    // The trace, oldest first and brightening in 32 steps. One short run at a time: the points
    // jump about, so a longer run's box would be the whole inset and cost every segment at every pixel of it.
    const CHUNKS: usize = 32;
    const RUN: usize = 2;
    let per = TRACE / CHUNKS;
    // The alpha depends only on start / per; compute the 32 distinct values once, bit-identically.
    let alphas: [f32; CHUNKS] =
        std::array::from_fn(|c| 0.25 + 0.6 * (c as f32 / (CHUNKS - 1) as f32));
    let at = |k: usize| {
        let [l, rr] = m.trace[(m.trace_idx + k) % TRACE];
        Point::new(cx + (l + rr) * 0.7071 * r * 0.82, cy - (l - rr) * 0.7071 * r * 0.82)
    };
    let mut shared = None;
    for start in (0..TRACE - 1).step_by(RUN) {
        let end = (start + RUN).min(TRACE - 1);
        let mut seg = Vec::with_capacity(end - start + 1);
        // Every run after the first opens with the previous run's shared endpoint.
        if let Some(pt) = shared.take() {
            seg.push(pt);
        }
        for k in start + seg.len()..=end {
            let pt = at(k);
            seg.push(pt);
            shared = Some(pt);
        }
        let alpha = alphas[start / per];
        s.stroke_poly(seg, p.phosphor.with_alpha(alpha), 1.2, false);
    }
}

fn phase_gauge(still: &mut Scene, s: &mut Scene, p: Palette, r: Rect, correlation: f32) {
    still.fill_rect(r, p.screen, p.screen, true);
    still.stroke_round(r, 2.0, p.tick, 1.0);
    let t = ((correlation.clamp(-39.0, 0.0) + 39.0) / 39.0).clamp(0.0, 1.0);
    let x = r.x + t * r.w;
    let colour = if correlation < -20.0 { p.red } else { p.green };
    s.fill_ellipse_solid(Rect::new(x - 4.0, r.center().y - 4.0, 8.0, 8.0), colour);
    still.text(Point::new(r.right() + 8.0, r.center().y + 3.0), "PHASE", p.label, 8.0, false);
}

fn paint_meter_readout(still: &mut Scene, s: &mut Scene, m: &Meter) {
    let p = skin::palette(m.skin);
    let area = Rect::new(154.0, 496.0, 432.0, 56.0);
    still.fill_round(area, p.panel_radius, p.panel, p.panel, true);
    still.stroke_round(area, p.panel_radius, p.panel_edge, 1.0);
    let cur = m.radar_reading();
    let peak = m.peak_db(0).max(m.peak_db(1));
    let head = format!("{} {}", extra::kind_name(m.kind), extra::signed_db(cur));
    s.text(Point::new(170.0, 524.0), head, meter_colour(cur, p), 22.0, false);
    s.text(Point::new(414.0, 517.0), format!("PK {}", extra::signed_db(peak)), p.bright, 16.0, false);
    phase_gauge(still, s, p, Rect::new(170.0, 536.0, 220.0, 10.0), m.correlation);
    if m.overs > 0 {
        s.text(Point::new(414.0, 535.0), format!("OVER {}", m.overs), p.amber, 11.0, false);
    }
    if m.any_clip() {
        s.text(Point::new(510.0, 535.0), "CLIP", p.red, 11.0, false);
    }
}

fn paint_spectrum(still: &mut Scene, s: &mut Scene, m: &mut Meter) {
    let p = skin::palette(m.skin);
    let area = Rect::new(40.0, 52.0, 520.0, 432.0);
    still.fill_round(area, p.panel_radius, p.panel, p.panel, true);
    still.stroke_round(area, p.panel_radius, p.panel_edge, 1.5);
    still.text(Point::new(72.0, 84.0), "SPECTRUM", p.label, 12.0, false);
    if m.fft_on {
        // Update the analyser with the audio time since the last paint (clamped so a long gap between
        // paints does not decay the whole display in one step).
        let dt = ((m.elapsed_frames.saturating_sub(m.last_paint_frames)) as f32 / m.sample_rate).min(0.05);
        m.last_paint_frames = m.elapsed_frames;
        let view = m.spectrum.get_or_insert_with(|| SpectrumView::new(spectrum_settings()));
        view.update(&m.spectrum_ring, dt, m.sample_rate as f64);
        let plot = Rect::new(64.0, 104.0, 472.0, 348.0);
        view.settings.range = std::array::from_fn(|i| level_heat(i as f32 / 6.0, p).0);
        let mut spectrum = Scene::new();
        view.paint(&mut spectrum, plot, 20.0, 20000.0);
        for cmd in spectrum.cmds {
            // The toolkit emits a full-width peak-hold polyline; it is drawn in the skin's phosphor
            // colour, in the same short runs as the radar contour.
            match cmd {
                Cmd::StrokePoly { pts, width, closed, .. } if pts.len() > MAX_POINTS => {
                    for start in (0..pts.len() - 1).step_by(MAX_POINTS - 1) {
                        let end = (start + MAX_POINTS).min(pts.len());
                        s.stroke_poly(pts[start..end].to_vec(), p.phosphor.with_alpha(0.4), width, false);
                    }
                    if closed { s.line(*pts.last().unwrap(), pts[0], p.phosphor.with_alpha(0.4), width); }
                }
                _ => s.cmds.push(cmd),
            }
        }
        still.text(Point::new(plot.x, plot.bottom() + 18.0), "20 Hz → 20 kHz", p.label, 9.0, false);
    } else {
        still.text(Point::new(area.center().x, area.center().y), "FFT OFF", p.dim, 22.0, true);
    }
}

/// Which chip is at a point of the design canvas: 0 = none, 1 = meter type, 2 = reference,
/// 3 = target, 4 = ceiling, 5 = window, 6 = fill, 7 = fft, 8 = reset, 9 = radar, 10 = spectrum,
/// 11 = points, 12 = skin.
pub fn hit(x: f32, y: f32) -> usize {
    let p = Point::new(x, y);
    chips().iter().position(|r| r.contains(p)).map_or(0, |i| i + 1)
}

#[cfg(test)]
mod ballistics;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radar_history_is_independent_of_host_buffer_size() {
        for sr in [44_100.0, 96_000.0] {
            let samples: Vec<f32> = (0..(sr as usize * 2)).flat_map(|i| {
                let t = i as f32 / sr as f32;
                let amp = 0.05 + 0.2 * (t * 7.0).sin().abs();
                let v = amp * (t * 1000.0 * std::f32::consts::TAU).sin();
                [v, v * 0.7]
            }).collect();
            for points in HISTORY_POINTS {
                for kind in [0, 1, 9] {
                    let mut reference = Meter::new(sr);
                    reference.kind = kind;
                    reference.set_history_points(points);
                    reference.set_window(1.0);
                    for chunk in samples.chunks(64 * 2) { reference.process_interleaved(chunk, 2); }
                    for block in [512, 2048, samples.len() / 2] {
                        let mut m = Meter::new(sr);
                        m.kind = kind;
                        m.set_history_points(points);
                        m.set_window(1.0);
                        for chunk in samples.chunks(block * 2) { m.process_interleaved(chunk, 2); }
                        assert_eq!(m.history_idx, reference.history_idx, "{sr} Hz, kind {kind}, block {block}");
                        for (i, (a, b)) in m.history.iter().zip(reference.history.iter()).enumerate() {
                            assert!((a - b).abs() < 1.0e-4,
                                "{sr} Hz, kind {kind}, block {block}, history {i}: {a} vs {b}");
                        }
                        let (min, max) = m.history[..points].iter().fold((f32::INFINITY, f32::NEG_INFINITY),
                            |(lo, hi), &v| (lo.min(v), hi.max(v)));
                        assert!(max - min > 0.5, "must retain the changing programme, not repeat the block endpoint");
                    }
                }
            }
        }
    }

    #[test]
    fn one_non_finite_sample_does_not_poison_the_readings() {
        let mut m = Meter::new(48_000.0);
        let mut samples: Vec<f32> = (0..48_000 * 4).flat_map(|i| {
            let v = 0.1 * (i as f32 * 0.13).sin();
            [v, v]
        }).collect();
        samples[48_000] = f32::NAN;
        samples[48_001] = f32::INFINITY;
        for chunk in samples.chunks(512 * 2) { m.process_interleaved(chunk, 2); }
        let r = m.loud.readings();
        assert!(r.momentary.is_finite() && r.integrated.is_finite() && r.short_term.is_finite(), "loudness {:?} {:?}", r.momentary, r.integrated);
        assert!(m.correlation.is_finite() && m.radar_reading().is_finite());
        assert!(m.history[..m.history_len].iter().all(|v| v.is_finite()));
    }

    #[test]
    fn radar_capture_cadence_tracks_all_sweep_windows_and_resolutions() {
        for points in HISTORY_POINTS {
            for window in WINDOWS {
                let mut m = Meter::new(48_000.0);
                m.set_history_points(points);
                m.set_window(window);
                m.process_interleaved(&vec![0.1; 48_000 * 2], 2);
                let expected = (points as f32 / window) as usize;
                assert_eq!(m.history_idx, expected, "{points} points, window {window}");
                assert_eq!(m.history.iter().filter(|v| **v > loudness::FLOOR).count(), expected);
            }
        }
    }

    #[test]
    fn changing_resolution_preserves_measurements_and_restarts_only_the_trail() {
        let mut m = Meter::new(48_000.0);
        tone(&mut m, 2.0, 0.1);
        let before = m.loud.readings();
        let elapsed = m.elapsed_frames;
        let vu = m.radar_reading();
        for points in HISTORY_POINTS {
            m.set_history_points(points);
            assert_eq!(m.history_len, points);
            assert_eq!(m.history_idx, 0);
            assert!(m.history.iter().all(|v| *v <= loudness::FLOOR));
            assert_eq!(m.elapsed_frames, elapsed);
            assert_eq!(m.loud.readings().momentary, before.momentary);
            assert_eq!(m.radar_reading(), vu);
        }
        m.set_history_points(999);
        assert_eq!(m.history_len, HISTORY);
    }

    #[test]
    fn skins_preserve_history_measurements_and_fit_the_drawing_budget() {
        let mut m = Meter::new(48_000.0);
        tone(&mut m, 1.0, 0.1);
        let before = m.history;
        let reading = m.loud.readings().momentary;
        for skin in 0..6 {
            m.setup(&Setup { mode: 0, target: -14.0, ceiling: -1.0, window: 10.0, kind: 0,
                reference_db: -18.0, history_points: HISTORY, skin });
            assert_eq!(m.history, before, "skin changes must retain the trail");
            assert_eq!(m.loud.readings().momentary, reading);
        }
        for skin in 0..6 {
            m.skin = skin;
            for points in HISTORY_POINTS {
                m.set_history_points(points);
                m.history.fill(-10.0);
                for mode in [0, 1] {
                    m.mode = mode;
                    let scene = paint(&mut m);
                    assert!(scene.cmds.len() < 8192);
                    for cmd in &scene.cmds {
                        if let Cmd::FillPoly { pts, .. } | Cmd::StrokePoly { pts, .. } = cmd {
                            assert!(pts.len() <= MAX_POINTS, "skin {skin}, points {points}, mode {mode}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn radar_history_does_not_rotate_between_captures() {
        let mut m = Meter::new(48_000.0);
        m.process_interleaved(&vec![0.1; 700 * 2], 2);
        let before = m.history_angle(HISTORY - 1);
        let index = m.history_idx;
        m.process_interleaved(&vec![0.1; 100 * 2], 2);
        assert_eq!(m.history_idx, index);
        assert!((m.history_angle(HISTORY - 1) - before).abs() < 1.0e-6);
        assert!(m.sweep_angle() > before);
        m.process_interleaved(&vec![0.1; 600 * 2], 2);
        assert_eq!(m.history_idx, index + 1);
        assert!((m.history_angle(HISTORY - 2) - before).abs() < 1.0e-6,
            "an existing point must stay in place when the next point arrives");
    }

    #[test]
    fn radar_contour_is_visible_with_fill_and_fits_the_paint_abi() {
        let mut m = Meter::new(48_000.0);
        for points in HISTORY_POINTS {
            m.set_history_points(points);
            m.history.fill(-10.0);
            for fill in [false, true] {
                m.fill_on = fill;
                let mut scene = Scene::new();
                paint_trail(&mut scene, &mut m, 1.0);
                let mut fills = 0;
                let mut edges = 0;
                for cmd in &scene.cmds {
                    match cmd {
                        Cmd::Image { .. } => fills += 1,
                        Cmd::StrokePoly { pts, closed, .. } => {
                            assert!(pts.len() <= MAX_POINTS);
                            assert!(!closed, "newest must not connect to oldest");
                            edges += pts.len() - 1;
                        }
                        _ => panic!("unexpected trail command"),
                    }
                }
                assert_eq!(fills, usize::from(fill), "the fill is one image");
                assert_eq!(edges, points - 1, "every consecutive pair must appear without truncation");
            }
        }
    }

    /// Planar blocks of any size, with a non-finite sample, read as the same audio interleaved.
    #[test]
    fn planar_blocks_meter_like_interleaved_ones_whatever_their_size() {
        let frames = 48_000 * 2;
        let mut left: Vec<f32> = (0..frames).map(|i| 0.2 * (i as f32 * 0.05).sin()).collect();
        let right: Vec<f32> = (0..frames).map(|i| 0.1 * (i as f32 * 0.031).sin()).collect();
        left[1000] = f32::NAN;
        let inter: Vec<f32> = left.iter().zip(&right).flat_map(|(l, r)| [*l, *r]).collect();
        let mut reference = Meter::new(48_000.0);
        reference.process_interleaved(&inter, 2);
        for block in [1, 64, 999, CHUNK, CHUNK + 1, frames] {
            let mut m = Meter::new(48_000.0);
            for start in (0..frames).step_by(block) {
                let end = (start + block).min(frames);
                m.process(&left[start..end], Some(&right[start..end]));
            }
            let (a, b) = (m.loud.readings(), reference.loud.readings());
            assert!((a.integrated - b.integrated).abs() < 1.0e-3 && (a.true_peak - b.true_peak).abs() < 1.0e-3, "block {block}");
            assert!((m.reading(0) - reference.reading(0)).abs() < 1.0e-2 && m.reading(1).is_finite(), "block {block}");
            assert_eq!(m.elapsed_frames, frames as u64);
        }
        let mut mono = Meter::new(48_000.0);
        mono.process(&right, None);
        let mut mono_reference = Meter::new(48_000.0);
        mono_reference.process_interleaved(&right, 1);
        assert_eq!(mono.loud.readings().integrated, mono_reference.loud.readings().integrated);
    }

    /// The editor's meter draws exactly what the measuring one would, from the published copy alone.
    #[test]
    fn a_meter_that_shows_a_view_paints_what_the_measuring_meter_paints() {
        for kind in [0, 5, 9] {
            let setup = Setup { mode: 0, target: -16.0, ceiling: -2.0, window: 5.0, kind, reference_db: -20.0, history_points: 360, skin: 2 };
            let mut audio = Meter::new(44_100.0);
            audio.setup(&setup);
            tone(&mut audio, 3.0, 0.3);
            let mut screen = Meter::new(48_000.0);
            screen.setup(&setup);
            screen.show(&audio.view());
            // an image prints its own number: compare its pixels, and everything else as text
            let shown = |m: &mut Meter| {
                let cmds = paint(m).cmds;
                let pixels: Vec<Vec<u32>> = cmds.iter().filter_map(|c| match c { Cmd::Image { img, .. } => Some(img.px.to_vec()), _ => None }).collect();
                let rest: Vec<String> = cmds.iter().filter(|c| !matches!(c, Cmd::Image { .. })).map(|c| format!("{c:?}")).collect();
                (pixels, rest)
            };
            let (a, b) = (shown(&mut screen), shown(&mut audio));
            assert!(a.0.len() == 1 && a == b, "kind {kind}");
        }
    }

    /// The fill image covers what the polygons it replaced covered: under every history point it is
    /// filled up to the point's radius and empty beyond it, in the point's group colour, and the gap
    /// between the newest and the oldest point stays empty.
    #[test]
    fn the_fill_image_follows_every_history_point() {
        for (points, density) in [(180, 1.0), (720, 2.0), (1440, 1.0)] {
            let mut m = Meter::new(48_000.0);
            m.kind = 1;
            m.set_history_points(points);
            m.set_window(5.0);
            // a level that swings between a fifth and four fifths of the scale, twice round the scope
            let frames = 48_000 * 5;
            let audio: Vec<f32> = (0..frames).flat_map(|i| {
                let t = i as f32 / 48_000.0;
                let v = (0.02 + 0.5 * (t * 1.3).sin().abs()) * (t * 440.0 * std::f32::consts::TAU).sin();
                [v, v]
            }).collect();
            m.process_interleaved(&audio[..audio.len() * 9 / 10], 2);
            let (image, dest) = trail_fill(&mut m, density);
            let alpha_at = |p: Point| {
                let (x, y) = (((p.x - dest.x) * density) as usize, ((p.y - dest.y) * density) as usize);
                image.px[y * image.w as usize + x] >> 24
            };
            let mut checked = 0;
            for k in (1..points - 1).step_by(7) {
                let radius = extra::position(m.kind, m.history[(m.history_idx + k) % points]) * SCOPE_R;
                let neighbours = [k - 1, k + 1].map(|n| extra::position(m.kind, m.history[(m.history_idx + n) % points]) * SCOPE_R);
                // only where the trail is not steep, so "just inside" and "just outside" are unambiguous
                if radius < 12.0 || neighbours.iter().any(|n| (n - radius).abs() > 1.0) { continue; }
                let a = m.history_angle(k);
                let on = |r: f32| Point::new(SCOPE_CX + r * a.cos(), SCOPE_CY - r * a.sin());
                assert_eq!(alpha_at(on(radius - 3.0)), 255, "{points} points, point {k}: inside");
                assert_eq!(alpha_at(on(radius * 0.5)), 255, "{points} points, point {k}: half way");
                assert_eq!(alpha_at(on(radius + 3.0)), 0, "{points} points, point {k}: outside");
                checked += 1;
            }
            assert!(checked > 10, "{points} points: only {checked} probes");
            // nine tenths of a turn were recorded: the last tenth, ahead of the sweep, is empty
            let ahead = m.sweep_angle() + 0.05 * std::f32::consts::TAU;
            assert_eq!(alpha_at(Point::new(SCOPE_CX + 20.0 * ahead.cos(), SCOPE_CY - 20.0 * ahead.sin())), 0);
        }
    }

    /// RESET is called on the audio thread: the meter it clears holds no analyser to free or build.
    #[test]
    fn a_measuring_meter_never_builds_the_analyser() {
        let mut m = Meter::new(48_000.0);
        tone(&mut m, 0.5, 0.1);
        m.reset();
        assert!(m.spectrum.is_none());
        m.mode = 1;
        paint(&mut m);
        assert!(m.spectrum.is_some());
        m.clear_spectrum();
        assert!(m.spectrum.is_none());
    }

    fn tone(m: &mut Meter, seconds: f32, amplitude: f32) {
        let frames = (seconds * m.sample_rate) as usize;
        let mut inter = vec![0.0f32; frames * 2];
        let mut phase = 0.0f32;
        let step = std::f32::consts::TAU * 1000.0 / m.sample_rate;
        for i in 0..frames {
            let v = amplitude * phase.sin();
            phase += step;
            inter[i * 2] = v;
            inter[i * 2 + 1] = v;
        }
        m.process_interleaved(&inter, 2);
    }

    #[test]
    fn smoke_process_readings_and_paint() {
        let mut m = Meter::new(48_000.0);
        assert!(m.sweep_angle() == 0.0);
        tone(&mut m, 4.0, 10f32.powf(-23.0 / 20.0));
        let r = m.loud.readings();
        assert!(r.momentary > -25.0 && r.momentary < -21.0, "momentary {}", r.momentary);
        assert!(r.true_peak > -24.0, "true peak {}", r.true_peak);
        assert!(m.elapsed_frames > 0);
        // The radar must emit a drawing list and the sweep must have advanced.
        let scene = paint(&mut m);
        assert!(scene.cmds.len() > 100, "scene has {} commands", scene.cmds.len());
        assert!(m.sweep_angle() > 0.0);
    }

    #[test]
    fn reset_clears_history_and_sweep() {
        let mut m = Meter::new(48_000.0);
        tone(&mut m, 2.0, 0.1);
        assert!(m.sweep_angle() > 0.0);
        m.reset();
        assert!(m.sweep_angle() == 0.0);
        assert!(m.loud.readings().elapsed == 0.0);
    }

    #[test]
    fn click_hit_test_matches_the_chips() {
        assert_eq!(hit(198.0, 20.0), 1);   // meter type
        assert_eq!(hit(294.0, 20.0), 2);   // reference
        assert_eq!(hit(401.0, 20.0), 3);   // target
        assert_eq!(hit(524.0, 20.0), 4);   // ceiling
        assert_eq!(hit(633.0, 20.0), 5);   // window
        assert_eq!(hit(715.0, 20.0), 6);   // fill
        assert_eq!(hit(784.0, 20.0), 7);   // fft
        assert_eq!(hit(857.0, 20.0), 8);   // reset
        assert_eq!(hit(931.0, 20.0), 9);   // radar
        assert_eq!(hit(1002.0, 20.0), 10); // spectrum
        assert_eq!(hit(700.0, 521.0), 11); // resolution
        assert_eq!(hit(900.0, 521.0), 12); // skin
        assert_eq!(hit(300.0, 300.0), 0);  // scope, no chip
    }

    #[test]
    fn vu_reads_zero_for_a_reference_sine() {
        let mut m = Meter::new(48_000.0);
        m.kind = 0;
        m.reference_db = -18.0;
        tone(&mut m, 4.0, 10f32.powf(-18.0 / 20.0));
        assert!((m.reading(0) - 0.0).abs() < 0.6, "VU {}", m.reading(0));
    }

    #[test]
    fn rms_reads_absolute_dbfs() {
        let mut m = Meter::new(48_000.0);
        m.kind = 1;
        tone(&mut m, 4.0, 10f32.powf(-20.0 / 20.0));
        // RMS of a -20 dBFS peak sine is -23.01 dBFS (sine RMS = peak - 3.01 dB).
        assert!((m.reading(0) - (-23.01)).abs() < 0.2, "RMS {}", m.reading(0));
    }

    #[test]
    fn rms_aes17_reads_zero_for_a_full_scale_sine() {
        let mut m = Meter::new(48_000.0);
        m.kind = 1;
        m.aes17 = true;
        tone(&mut m, 4.0, 1.0);
        assert!((m.reading(0) - 0.0).abs() < 0.1, "AES-17 {}", m.reading(0));
    }

    #[test]
    fn k12_reads_zero_at_minus_twelve_dbfs_rms() {
        let mut m = Meter::new(48_000.0);
        m.kind = 2; // K-12: 0 is -12 dBFS RMS
        let amp = 10f32.powf(-12.0 / 20.0) * std::f32::consts::SQRT_2;
        tone(&mut m, 4.0, amp);
        assert!((m.reading(0)).abs() < 0.3, "K-12 {}", m.reading(0));
    }

    #[test]
    fn correlation_reads_mono_for_identical_channels() {
        let mut m = Meter::new(48_000.0);
        tone(&mut m, 1.0, 0.1);
        assert!(m.correlation > -2.0, "correlation {}", m.correlation);
    }

    #[test]
    fn ppm_reads_a_finite_level() {
        let mut m = Meter::new(48_000.0);
        m.kind = 7; // BBC
        tone(&mut m, 0.05, 0.9);
        let held = m.reading(0);
        // A hot 50 ms burst reads clearly above the -18 dBFS reference but stays finite.
        assert!(held > 0.0 && held < 30.0, "BBC {}", held);
    }

    #[test]
    fn meter_type_change_clears_the_radar_history() {
        let mut m = Meter::new(48_000.0);
        tone(&mut m, 2.0, 0.1);
        assert!(m.history.iter().any(|v| *v > loudness::FLOOR));
        m.kind = 1;
        m.clear_history();
        assert!(m.history.iter().all(|v| *v <= loudness::FLOOR));
    }

    // -----------------------------------------------------------------------------------------
    // Meter ballistics (added 2026-11-02 for the Windows release QA; uncommitted QA addition).
    // Standards: VU per IEC 60268-17 (300 ms rise to 99% of deflection, overshoot 1.0-1.5%,
    // symmetric fall); PPM decay per ITU-R BS.645-2 Annex 2 Table 1 (Type I: 20 dB in 1.7 s)
    // and EBU Tech 3205 (24 dB in 2.8 s); peak hold per the product's 5 s value hold.
    // -----------------------------------------------------------------------------------------

    /// Feeds a 1 kHz stereo tone block, continuing `phase` so blocks join seamlessly.
    fn tone_block(m: &mut Meter, frames: usize, amplitude: f32, phase: &mut f32) {
        let mut inter = vec![0.0f32; frames * 2];
        let step = std::f32::consts::TAU * 1000.0 / m.sample_rate;
        for i in 0..frames {
            let v = amplitude * phase.sin();
            *phase += step;
            inter[i * 2] = v;
            inter[i * 2 + 1] = v;
        }
        m.process_interleaved(&inter, 2);
    }

    fn silence_block(m: &mut Meter, frames: usize) {
        let inter = vec![0.0f32; frames * 2];
        m.process_interleaved(&inter, 2);
    }

    #[test]
    fn vu_step_rise_overshoot_and_fall_follow_iec_60268_17() {
        let sr = 48_000.0;
        let amp = 10f32.powf(-18.0 / 20.0); // reference sine: steady state must read 0 VU
        // Steady-state reference.
        let mut steady = Meter::new(sr);
        steady.kind = 0;
        steady.reference_db = -18.0;
        tone(&mut steady, 4.0, amp);
        let target_db = steady.reading(0);
        assert!((target_db).abs() < 0.6, "VU steady state {} dB", target_db);

        // Rise: 99% of the steady deflection is target_db + 20*log10(0.99).
        let rise_thr = target_db + 20.0 * 0.99f32.log10();
        let mut m = Meter::new(sr);
        m.kind = 0;
        m.reference_db = -18.0;
        let ms = (sr * 0.001) as usize;
        let mut phase = 0.0f32;
        let mut rise_t = None;
        let mut max_db = f32::NEG_INFINITY;
        for step in 0..2000 {
            tone_block(&mut m, ms, amp, &mut phase);
            let r = m.reading(0);
            if rise_t.is_none() && r >= rise_thr {
                rise_t = Some((step + 1) as f32 * 0.001);
            }
            max_db = max_db.max(r);
        }
        let rise_t = rise_t.expect("VU never reached 99% of the reference deflection");
        assert!(
            (0.27..=0.33).contains(&rise_t),
            "VU 99% rise {:.3} s (IEC 60268-17: 0.300 s +/-10%)",
            rise_t
        );
        // Overshoot in per cent of the deflection (linear domain).
        let overshoot = (10f32.powf((max_db - target_db) / 20.0) - 1.0) * 100.0;
        assert!(
            (0.5..=1.6).contains(&overshoot),
            "VU overshoot {:.2}% (IEC 60268-17: 1.0-1.5%)",
            overshoot
        );
        // Fall: symmetric movement; silence must bring the pointer to 1% of the reference
        // deflection (target - 40 dB) in about the same time.
        let fall_thr = target_db - 40.0;
        let mut fall_t = None;
        for step in 0..2000 {
            silence_block(&mut m, ms);
            if fall_t.is_none() && m.reading(0) <= fall_thr {
                fall_t = Some((step + 1) as f32 * 0.001);
            }
        }
        let fall_t = fall_t.expect("VU never fell to 1% of the reference deflection");
        assert!(
            (0.25..=0.35).contains(&fall_t),
            "VU fall to 1% {:.3} s (symmetric with the 0.300 s rise)",
            fall_t
        );
        eprintln!(
            "VU ballistics: rise {} s, overshoot {:.2}%, fall {} s",
            rise_t, overshoot, fall_t
        );
    }

    #[test]
    fn ppm_type_i_falls_20_db_in_1_7_s() {
        let sr = 48_000.0;
        let mut m = Meter::new(sr);
        m.kind = 5; // DIN Type I
        m.reference_db = -18.0;
        tone(&mut m, 3.0, 10f32.powf(-18.0 / 20.0));
        let start = m.reading(0);
        let ms = (sr * 0.001) as usize;
        let (mut t_hi, mut t_lo) = (None, None);
        for step in 0..5000 {
            silence_block(&mut m, ms);
            let r = m.reading(0);
            if t_hi.is_none() && r <= start - 2.0 {
                t_hi = Some((step + 1) as f32 * 0.001);
            }
            if r <= start - 22.0 {
                t_lo = Some((step + 1) as f32 * 0.001);
                break;
            }
        }
        let fall = t_lo.unwrap() - t_hi.unwrap(); // seconds for the middle 20 dB
        assert!(
            (1.53..=1.87).contains(&fall),
            "Type I PPM 20 dB fall {:.3} s (ITU-R BS.645-2: 1.7 s)",
            fall
        );
        eprintln!("PPM Type I: 20 dB fall {} s", fall);
    }

    #[test]
    fn ebu_ppm_falls_24_db_in_2_8_s() {
        let sr = 48_000.0;
        let mut m = Meter::new(sr);
        m.kind = 8; // EBU
        m.reference_db = -18.0;
        tone(&mut m, 3.0, 10f32.powf(-18.0 / 20.0));
        let start = m.reading(0);
        let ms = (sr * 0.001) as usize;
        let (mut t_hi, mut t_lo) = (None, None);
        for step in 0..7000 {
            silence_block(&mut m, ms);
            let r = m.reading(0);
            if t_hi.is_none() && r <= start - 2.0 {
                t_hi = Some((step + 1) as f32 * 0.001);
            }
            if r <= start - 26.0 {
                t_lo = Some((step + 1) as f32 * 0.001);
                break;
            }
        }
        let fall = t_lo.unwrap() - t_hi.unwrap(); // seconds for the middle 24 dB
        assert!(
            (2.52..=3.08).contains(&fall),
            "EBU PPM 24 dB fall {:.3} s (EBU Tech 3205: 2.8 s)",
            fall
        );
        eprintln!("PPM EBU: 24 dB fall {} s", fall);
    }

    #[test]
    fn ppm_type_i_5ms_burst_matches_an_independent_one_pole_model() {
        // Independent model: the Type I attack is a one-pole integrator with a 5 ms time
        // constant over the rectified 1 kHz sine. Simulate that recurrence here (not via the
        // Meter) and require the meter's continuous-vs-5 ms-burst droop to match it.
        let sr = 48_000.0;
        let amp = 10f32.powf(-18.0 / 20.0);
        let atk = 1.0 - (-1.0 / (0.005 * sr as f32)).exp();
        let model = |seconds: f32| -> f32 {
            let frames = (seconds * sr as f32) as usize;
            let mut y = 0.0f32;
            let mut phase = 0.0f32;
            let step = std::f32::consts::TAU * 1000.0 / sr as f32;
            for _ in 0..frames {
                let mag = (amp * phase.sin()).abs();
                phase += step;
                if mag > y {
                    y += atk * (mag - y);
                }
            }
            y
        };
        let model_droop = 20.0 * (model(0.005) / model(3.0)).log10(); // negative dB

        let mut settled = Meter::new(sr);
        settled.kind = 5;
        settled.reference_db = -18.0;
        tone(&mut settled, 3.0, amp);
        let full = settled.reading(0);

        let mut m = Meter::new(sr);
        m.kind = 5;
        m.reference_db = -18.0;
        let mut phase = 0.0f32;
        tone_block(&mut m, (sr * 0.005) as usize, amp, &mut phase);
        let droop = m.reading(0) - full; // negative dB
        assert!(
            (droop - model_droop).abs() < 0.3,
            "Type I 5 ms burst droop {:.2} dB vs independent 5 ms one-pole model {:.2} dB",
            droop,
            model_droop
        );
        eprintln!(
            "PPM Type I: 5 ms burst droop {:.2} dB (model {:.2} dB)",
            droop, model_droop
        );
    }

    #[test]
    fn numeric_peak_holds_5s_then_falls_and_reset_clears() {
        let sr = 48_000.0;
        let mut m = Meter::new(sr);
        tone(&mut m, 0.1, 0.5); // peak 0.5 -> +14.99 on the -18 dBFS VU alignment scale
        let held = m.peak_db(0);
        let expected = 20.0
            * (0.5f32 / (10f32.powf(-18.0 / 20.0) * std::f32::consts::FRAC_1_SQRT_2)).log10();
        assert!((held - expected).abs() < 0.1, "peak of the burst: {} vs {}", held, expected);
        silence_block(&mut m, (sr * 4.0) as usize);
        assert!(
            (m.peak_db(0) - held).abs() < 0.01,
            "numeric peak moved during the 5 s hold: {} vs {}",
            m.peak_db(0),
            held
        );
        silence_block(&mut m, (sr * 3.0) as usize); // 7.1 s after the burst
        assert!(
            m.peak_db(0) < held - 0.5,
            "numeric peak still held after the 5 s hold: {}",
            m.peak_db(0)
        );
        m.reset();
        assert!(m.peak_db(0) < -100.0, "reset did not clear the peak hold");
    }

    #[test]
    fn readings_do_not_depend_on_the_buffer_size() {
        let sr = 48_000.0;
        let amp = 10f32.powf(-20.0 / 20.0);
        let mut small = Meter::new(sr);
        let mut big = Meter::new(sr);
        small.kind = 1;
        big.kind = 1;
        let mut phase = 0.0f32;
        let total = (sr * 3.0) as usize;
        let mut fed = 0;
        while fed < total {
            let n = 64.min(total - fed);
            tone_block(&mut small, n, amp, &mut phase);
            fed += n;
        }
        let mut phase = 0.0f32;
        let mut fed = 0;
        while fed < total {
            let n = 4096.min(total - fed);
            tone_block(&mut big, n, amp, &mut phase);
            fed += n;
        }
        assert!(
            (small.reading(0) - big.reading(0)).abs() < 0.01,
            "RMS reading depends on the buffer size: {} vs {}",
            small.reading(0),
            big.reading(0)
        );
        assert!(
            (small.loud.readings().integrated - big.loud.readings().integrated).abs() < 0.01,
            "integrated loudness depends on the buffer size: {} vs {}",
            small.loud.readings().integrated,
            big.loud.readings().integrated
        );
    }

    #[test]
    fn digital_silence_reads_the_floor_and_over_input_counts_without_wrapping() {
        let sr = 48_000.0;
        let mut m = Meter::new(sr);
        silence_block(&mut m, (sr * 0.5) as usize);
        for kind in 0..=8 {
            m.kind = kind;
            let r = m.reading(0);
            assert!(r.is_finite(), "kind {} reads non-finite on silence", kind);
            assert!(r <= -100.0, "kind {} silence floor {} dB", kind, r);
            assert_eq!(db_text(r), "−−.−", "kind {} silence must show the floor", kind);
        }
        // Over full-scale: three consecutive samples above 0 dBFS count one over; no wrapping.
        let hot = vec![1.5f32; 2 * 480];
        m.process_interleaved(&hot, 2);
        assert!(m.overs >= 1, "over counter did not count the clipped run");
        assert!(m.reading(0).is_finite(), "reading wrapped on over-full-scale input");
        assert!(m.channels[0].clip_t > 0.0, "clip indicator did not latch");
    }

    #[test]
    fn radar_links_stereo_by_the_louder_channel() {
        let sr = 48_000.0;
        let mut m = Meter::new(sr);
        m.kind = 1; // RMS
        let frames = (sr * 2.0) as usize;
        let mut inter = vec![0.0f32; frames * 2];
        let step = std::f32::consts::TAU * 1000.0 / sr as f32;
        let mut phase = 0.0f32;
        for i in 0..frames {
            let v = phase.sin();
            phase += step;
            inter[i * 2] = 10f32.powf(-10.0 / 20.0) * v; // loud left
            inter[i * 2 + 1] = 10f32.powf(-30.0 / 20.0) * v; // quiet right
        }
        m.process_interleaved(&inter, 2);
        let loud = m.reading(0);
        assert!(
            (m.radar_reading() - loud).abs() < 0.01,
            "radar must follow the louder channel: radar {} vs left {}",
            m.radar_reading(),
            loud
        );
    }

    #[test]
    fn readout_cards_sit_inside_the_panel_with_equal_margins() {
        let cells = readout_cells();
        let panel = READOUT_PANEL;
        let top = cells[0].y - panel.y;
        let bottom = panel.y + panel.h - (cells[4].y + cells[4].h);
        assert!((top - READOUT_PAD).abs() < 0.01 && (bottom - READOUT_PAD).abs() < 0.01, "margins {top} / {bottom}");
        for pair in cells.windows(2) {
            assert!(pair[1].y - (pair[0].y + pair[0].h) > 4.0, "cards must not touch");
        }
        for c in cells {
            assert!(c.x > panel.x && c.x + c.w < panel.x + panel.w);
            // The true-peak tick (bar height 8 plus 3 px either side) must stay inside its card.
            assert!(TP_BAR_Y - 3.0 >= 0.0 && TP_BAR_Y + 8.0 + 3.0 <= c.h, "tick leaves the card");
        }
    }

    #[test]
    fn target_and_ceiling_accept_any_value_inside_their_range() {
        let mut m = Meter::new(48_000.0);
        let mut setup = Setup { mode: 0, target: -16.5, ceiling: -2.3, window: 10.0, kind: 9,
            reference_db: -18.0, history_points: HISTORY, skin: 0 };
        m.setup(&setup);
        assert_eq!((m.target, m.ceiling), (-16.5, -2.3));
        setup.target = -90.0; setup.ceiling = 5.0;
        m.setup(&setup);
        assert_eq!((m.target, m.ceiling), (TARGET_RANGE.0, CEILING_RANGE.1));
        setup.target = f32::NAN; setup.ceiling = f32::INFINITY;
        m.setup(&setup);
        assert_eq!((m.target, m.ceiling), (-14.0, -1.0), "non-finite input falls back to the defaults");
        // A custom target and ceiling still paint inside the drawing budget in every skin.
        setup.target = -9.5; setup.ceiling = -4.4;
        for skin in 0..6 {
            setup.skin = skin;
            m.setup(&setup);
            assert!(paint(&mut m).cmds.len() < 8192);
        }
    }
}
