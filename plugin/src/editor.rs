//! The editor: the face `radarvu_dsp::paint` draws on its 1100 x 560 design canvas, scaled to the
//! window and rasterised by the SDK's `SceneCanvas`.
//!
//! The editor keeps a meter of its own that is never fed audio. Every tick it shows the copy the
//! audio thread published; a parameter change reaches it at once through `param_changed`, so the
//! face also follows the controls in a host that is not running audio.
//!
//! Every control is a chip. Meter type, reference and sweep window step to their next value on a
//! click; target, ceiling, resolution and skin open a list drawn inside the editor; "Custom value"
//! in a level's list opens the SDK's text field over the chip.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use openplugin::core::editor::{AccessAction, AccessNode, AccessRange, AccessRole, DamageRect, Key, Modifiers, SizeRange, TextEdit};
use openplugin::core::{Editor, EditorHost, EditorState, Frame};
use openplugin::dri::goodlookindri::color::Color;
use openplugin::dri::goodlookindri::scene::{Cmd, FontId, Point, Rect, Scene};
use openplugin::dri::{text, SceneCanvas};
use radarvu_dsp::{chips, hit, paint_layers, skin, Meter, VIEW_H as H, VIEW_W as W};

use crate::fast_raster::FastRaster;
use crate::params::{defaults, idx, COUNT, PARAMS};
use crate::{setup_of, Shared};

/// The parameter behind each chip, in the order of `radarvu_dsp::chips` (FILL, FFT and RESET have none).
const CHIP_PARAM: [Option<usize>; 12] = [
    Some(idx::METER),
    Some(idx::REFERENCE),
    Some(idx::TARGET),
    Some(idx::CEILING),
    Some(idx::WINDOW),
    None,
    None,
    None,
    Some(idx::MODE),
    Some(idx::MODE),
    Some(idx::RESOLUTION),
    Some(idx::SKIN),
];
const FILL: usize = 5;
const FFT: usize = 6;
const RESET: usize = 7;
const RADAR: usize = 8;
const SPECTRUM: usize = 9;

/// Common delivery values: broadcast and streaming targets, the usual true-peak ceilings.
const TARGET_PRESETS: [f32; 6] = [-24.0, -23.0, -18.0, -16.0, -14.0, -11.0];
const CEILING_PRESETS: [f32; 5] = [-0.1, -0.5, -1.0, -2.0, -3.0];

/// How the scene writes the two drawn symbols.
const RESET_ARROW: &str = "\u{21ba} ";
const LIST_TRIANGLE: &str = "  \u{25be}";

const ROW: f32 = 24.0;
const MENU_PAD: f32 = 5.0;
const MENU_TEXT: f32 = 15.0;

// ---- text -------------------------------------------------------------------------------------

/// A face, and what turns the scene's line height into the rasteriser's em size and baseline.
struct Face {
    id: FontId,
    /// Em size per unit of line height (ascent plus descent).
    em: f32,
    /// The ascent's share of the line height.
    rise: f32,
    /// Slot of this face in the editor's glyph cache (see `TypeSetCache`).
    slot: u8,
}

struct Fonts {
    wide: Face,
    narrow: Face,
    mono: Face,
    /// For a label with a character its own face lacks (the arrow of "20 Hz \u{2192} 20 kHz" in a bundled face).
    symbols: Face,
}

fn face(system: &str, bundled: &'static [u8], slot: u8) -> Face {
    // The faces 1.x drew with come with macOS. Elsewhere the scan would find nothing: use the bundled face at once.
    let installed = if cfg!(target_os = "macos") { text::system(system) } else { None };
    let id = installed.or_else(|| text::register(bundled)).unwrap_or(FontId::DEFAULT);
    let (ascent, descent) = text::face_of(id).horizontal_line_metrics(1.0).map_or((0.8, 0.2), |m| (m.ascent, -m.descent));
    let height = (ascent + descent).max(0.1);
    Face { id, em: 1.0 / height, rise: ascent / height, slot }
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| Fonts {
        wide: face("Avenir Next", text::bundled::INTER_REGULAR, 0),
        narrow: face("Avenir Next Condensed", text::bundled::BARLOW_CONDENSED_REGULAR, 1),
        // Always the bundled face: the system's Menlo maps "·" and "−" to other glyphs in this rasteriser.
        mono: face("", text::bundled::JETBRAINS_MONO_REGULAR, 2),
        symbols: face("", text::bundled::INTER_REGULAR, 3),
    })
}

fn has(face: &Face, c: char) -> bool {
    c == ' ' || text::face_of(face.id).lookup_glyph_index(c) != 0
}

// Editor-thread caches for `typeset`: glyph presence per face and character, and advance width
// per (face, quantised em, label). Only the editor thread calls `typeset`, so a thread-local
// `RefCell` is enough and the audio path never touches it. The maps are capped: readouts that
// change every frame would otherwise grow them without bound.
thread_local! {
    static TYPE_SET: RefCell<TypeSetCache> = RefCell::new(TypeSetCache::default());
}

struct TypeSetCache {
    /// Glyph presence of ASCII characters per face slot: 0 unknown, 1 has a glyph, 2 lacks one.
    /// Labels are ASCII almost always, and a direct index beats a map lookup here.
    ascii: [[u8; 128]; 4],
    /// Glyph presence of any other character, by (face id, char).
    glyph: HashMap<(u16, char), bool>,
    /// Advance width by (face id, quantised em size bits), then by the label.
    width: HashMap<(u16, u32), HashMap<String, f32>>,
}

impl Default for TypeSetCache {
    fn default() -> Self {
        Self { ascii: [[0; 128]; 4], glyph: HashMap::new(), width: HashMap::new() }
    }
}

impl TypeSetCache {
    fn has_glyph(&mut self, face: &Face, c: char) -> bool {
        if (c as u32) < 128 {
            let e = &mut self.ascii[face.slot as usize][c as usize];
            if *e != 0 {
                return *e == 1;
            }
            let found = has(face, c);
            *e = if found { 1 } else { 2 };
            return found;
        }
        if let Some(&found) = self.glyph.get(&(face.id.0, c)) {
            return found;
        }
        let found = has(face, c);
        if self.glyph.len() >= 4096 {
            self.glyph.clear();
        }
        self.glyph.insert((face.id.0, c), found);
        found
    }

    fn advance_width(&mut self, face: &Face, label: &str, em: f32) -> f32 {
        // `width_in` measures at the quantised size, so the key is the quantised em's bits.
        let inner = self.width.entry((face.id.0, text::quantise(em).to_bits())).or_default();
        if let Some(&w) = inner.get(label) {
            return w;
        }
        let w = text::width_in(face.id, label, em);
        if inner.len() >= 1024 {
            inner.clear();
        }
        inner.insert(label.to_string(), w);
        w
    }
}

/// Gives every label its face and moves it to where 1.x drew it. The scene says text as that
/// editor took it: `size` is the line height, a centred label stands in a box 1.35 sizes high
/// around its point, a left-aligned one in a box 1.45 sizes high that starts one size above it.
/// The SDK's rasteriser takes an em size and puts the point 0.35 em above the baseline.
///
/// Two symbols that the bundled faces lack are drawn as shapes: the arrow before RESET and the
/// triangle after a list's label.
fn typeset(scene: &mut Scene, mono: bool) {
    let fonts = fonts();
    TYPE_SET.with(|cache| {
        let mut cache = cache.borrow_mut();
        let mut out = Vec::with_capacity(scene.cmds.len() * 2);
        for cmd in scene.cmds.drain(..) {
            let Cmd::Text { at, text, color, size, center } = cmd else {
                out.push(cmd);
                continue;
            };
            let (label, arrow) = text.strip_prefix(RESET_ARROW).map_or((text.as_str(), false), |rest| (rest, true));
            let (label, triangle) = label.strip_suffix(LIST_TRIANGLE).map_or((label, false), |rest| (rest, true));
            let own = if mono {
                &fonts.mono
            } else if size >= 15.0 {
                &fonts.wide
            } else {
                &fonts.narrow
            };
            let face = if label.chars().all(|c| cache.has_glyph(own, c)) { own } else { &fonts.symbols };
            let top = if center { -0.475 } else { -0.775 };
            let baseline = at.y + (top + face.rise) * size;
            let em = size * face.em;
            // A symbol takes its place in the line: the label moves aside so the two stay centred together.
            let symbol = if arrow || triangle { 1.1 * size } else { 0.0 };
            let width = if center || triangle { cache.advance_width(face, label, em) } else { 0.0 };
            let left = if center { at.x - (width + symbol) * 0.5 } else { at.x } + if arrow { symbol } else { 0.0 };
            let middle = baseline - 0.33 * em;
            if arrow {
                let (c, r) = (Point::new(left - 0.7 * size, middle), 0.3 * size);
                let (from, to) = (-1.0f32, 3.9f32);
                out.push(Cmd::StrokeArc { center: c, radius: r, from, to, color, width: 0.1 * size });
                let tip = Point::new(c.x + r * from.cos(), c.y + r * from.sin());
                let (ahead, across) = (Point::new(from.sin(), -from.cos()), Point::new(from.cos(), from.sin()));
                let h = 0.3 * size;
                out.push(Cmd::FillPoly {
                    pts: vec![tip.add(ahead.mul(h)), tip.add(across.mul(h * 0.6)), tip.sub(across.mul(h * 0.6))],
                    top: color,
                    bottom: color,
                    diagonal: false,
                });
            }
            if triangle {
                let (x, h) = (left + width + 0.5 * size, 0.2 * size);
                out.push(Cmd::FillPoly {
                    pts: vec![Point::new(x, middle - h), Point::new(x + 4.0 * h, middle - h), Point::new(x + 2.0 * h, middle + h)],
                    top: color,
                    bottom: color,
                    diagonal: false,
                });
            }
            // With no symbol stripped the label is the whole string: move it instead of copying.
            let text = if arrow || triangle { label.to_string() } else { text };
            out.push(Cmd::Font(face.id));
            out.push(Cmd::Text { at: Point::new(left, baseline - text::MIDDLE * em), text, color, size: em, center: false });
        }
        scene.cmds = out;
    });
}

// ---- the lists ----------------------------------------------------------------------------------

struct Item {
    label: String,
    /// The value a click sets; `None` opens the text field.
    value: Option<f32>,
    ticked: bool,
}

struct Menu {
    param: usize,
    chip: usize,
    items: Vec<Item>,
    rect: Rect,
    hover: Option<usize>,
}

impl Menu {
    fn new(param: usize, chip: usize, current: f32) -> Self {
        let info = &PARAMS[param];
        let mut items: Vec<Item> = if info.choices.is_empty() {
            let presets: &[f32] = if param == idx::TARGET { &TARGET_PRESETS } else { &CEILING_PRESETS };
            let mut items: Vec<Item> =
                presets.iter().map(|v| Item { label: info.format(*v), value: Some(*v), ticked: (v - current).abs() < 0.05 }).collect();
            let on_preset = items.iter().any(|i| i.ticked);
            let label = if on_preset { "Custom value...".to_string() } else { format!("Custom value... ({})", info.format(current)) };
            items.push(Item { label, value: None, ticked: !on_preset });
            items
        } else {
            info.choices.iter().enumerate().map(|(i, c)| Item { label: (*c).to_string(), value: Some(i as f32), ticked: i as f32 == current }).collect()
        };
        items.shrink_to_fit();
        let fonts = fonts();
        let widest = items.iter().map(|i| text::width_in(fonts.wide.id, &i.label, MENU_TEXT * fonts.wide.em)).fold(0.0, f32::max);
        let anchor = chips()[chip];
        let w = (widest + 48.0).max(anchor.w);
        let h = items.len() as f32 * ROW + 2.0 * MENU_PAD;
        // Under a chip of the header, above one at the bottom edge; always inside the face.
        let y = if anchor.bottom() + 4.0 + h <= H - 4.0 { anchor.bottom() + 4.0 } else { anchor.y - 4.0 - h };
        let x = anchor.x.min(W - 8.0 - w).max(8.0);
        Self { param, chip, items, rect: Rect::new(x, y, w, h), hover: None }
    }

    fn row(&self, i: usize) -> Rect {
        Rect::new(self.rect.x, self.rect.y + MENU_PAD + i as f32 * ROW, self.rect.w, ROW)
    }

    fn at(&self, p: Point) -> Option<usize> {
        (0..self.items.len()).find(|i| self.row(*i).contains(p))
    }

    fn paint(&self, s: &mut Scene, p: skin::Palette) {
        s.shadow_round(self.rect.translated(0.0, 3.0), 8.0, 8.0, Color(0x8000_0000));
        s.fill_round(self.rect, 8.0, p.cell, p.cell, true);
        s.stroke_round(self.rect, 8.0, p.panel_edge, 1.0);
        for (i, item) in self.items.iter().enumerate() {
            let row = self.row(i);
            let lit = self.hover == Some(i);
            if lit {
                s.fill_round(row.reduced(3.0, 1.0), 5.0, p.active, p.active, true);
            }
            let ink = if lit { p.active_text } else { p.bright };
            let cy = row.center().y;
            if item.ticked {
                s.stroke_poly(vec![Point::new(row.x + 11.0, cy), Point::new(row.x + 15.0, cy + 4.0), Point::new(row.x + 22.0, cy - 5.0)], ink, 1.8, false);
            }
            // left-aligned text stands a little above its point (see `typeset`)
            s.text(Point::new(row.x + 32.0, cy + 0.275 * MENU_TEXT), item.label.as_str(), ink, MENU_TEXT, false);
        }
    }
}

// ---- the editor -----------------------------------------------------------------------------------

pub struct RadarVuEditor {
    host: EditorHost,
    shared: Option<Arc<Shared>>,
    v: [f32; COUNT],
    /// The meter on screen. It shows what the audio thread published and is never fed audio.
    meter: Meter,
    fill: bool,
    fft: bool,
    size: (u32, u32),
    zoom: f32,
    canvas: SceneCanvas,
    raster: FastRaster,
    menu: Option<Menu>,
    /// The parameter the text field is open for, and the request the view has not taken yet.
    typing: Option<usize>,
    text_request: Option<TextEdit>,
    /// The fingerprint of the View last shown in `meter`, and the key of the last painted frame.
    view_fp: Option<u64>,
    cached_key: Option<u64>,
}

pub fn make_editor(host: EditorHost) -> Option<Box<dyn Editor>> {
    Some(Box::new(RadarVuEditor::new(host)))
}

impl RadarVuEditor {
    pub fn new(host: EditorHost) -> Self {
        let mut canvas = SceneCanvas::new(W, H);
        canvas.set_background(0x0007_090c);
        let mut editor = Self {
            host,
            shared: None,
            v: defaults(),
            meter: Meter::new(48_000.0),
            fill: true,
            fft: true,
            size: (W as u32, H as u32),
            zoom: 1.0,
            canvas,
            raster: FastRaster::new(),
            menu: None,
            typing: None,
            text_request: None,
            view_fp: None,
            cached_key: None,
        };
        editor.apply();
        editor
    }

    /// The plain value the editor shows for a parameter (for tests and the preview tool).
    pub fn value(&self, index: usize) -> f32 {
        self.v[index]
    }

    /// Whether a list is open, and for which parameter.
    pub fn open_list(&self) -> Option<usize> {
        self.menu.as_ref().map(|m| m.param)
    }

    /// The centre of a list row in editor points (for tests and the preview tool).
    pub fn list_row(&self, row: usize) -> Option<(f32, f32)> {
        let m = self.menu.as_ref()?;
        (row < m.items.len()).then(|| {
            let c = m.row(row).center();
            (c.x * self.zoom, c.y * self.zoom)
        })
    }

    pub fn toggles(&self) -> (bool, bool) {
        (self.fill, self.fft)
    }

    fn apply(&mut self) {
        self.meter.setup(&setup_of(&self.v));
        self.meter.set_toggles(self.fill, self.fft);
        self.cached_key = None;
    }

    /// One whole gesture: the user chose a value.
    fn set(&mut self, i: usize, plain: f32) {
        let plain = PARAMS[i].clamp(plain);
        if plain != self.v[i] {
            self.v[i] = plain;
            self.host.set(i, plain);
            self.apply();
        }
    }

    /// The next choice, round to the first after the last.
    fn cycle(&mut self, i: usize) {
        let n = PARAMS[i].choices.len().max(1) as f32;
        self.set(i, (self.v[i] + 1.0) % n);
    }

    fn set_toggles(&mut self, fill: bool, fft: bool) {
        (self.fill, self.fft) = (fill, fft);
        if let Some(s) = &self.shared {
            s.set_toggles(fill, fft);
        }
        self.apply();
    }

    fn reset(&mut self) {
        if let Some(s) = &self.shared {
            s.request_reset();
        }
        self.meter.clear_spectrum();
        self.cached_key = None;
    }

    fn to_design(&self, x: f32, y: f32) -> Point {
        Point::new(x / self.zoom, y / self.zoom)
    }

    fn chip_points(&self, chip: usize) -> DamageRect {
        let r = chips()[chip];
        let z = self.zoom;
        DamageRect::new(r.x * z, r.y * z, r.w * z, r.h * z)
    }

    /// What a click on chip `chip` does.
    fn press(&mut self, chip: usize) {
        match chip {
            FILL => self.set_toggles(!self.fill, self.fft),
            FFT => self.set_toggles(self.fill, !self.fft),
            RESET => self.reset(),
            RADAR => self.set(idx::MODE, 0.0),
            SPECTRUM => self.set(idx::MODE, 1.0),
            _ => match CHIP_PARAM[chip] {
                Some(i @ (idx::METER | idx::REFERENCE | idx::WINDOW)) => self.cycle(i),
                Some(i) => self.menu = Some(Menu::new(i, chip, self.v[i])),
                None => {}
            },
        }
    }

    fn choose(&mut self, menu: Menu, row: usize) {
        match menu.items[row].value {
            Some(value) => self.set(menu.param, value),
            None => {
                self.typing = Some(menu.param);
                let info = &PARAMS[menu.param];
                self.text_request = Some(TextEdit {
                    rect: self.chip_points(menu.chip),
                    text: format!("{:.1}", self.v[menu.param]),
                    label: format!("{} from {:.0} to {:.0}", info.name, info.min, info.max),
                });
            }
        }
    }

    /// One accessibility node per chip: (label, value, role, on).
    fn node(&self, chip: usize) -> (String, String, AccessRole, bool) {
        let switch = |name: &str, on: bool| (name.to_string(), if on { "On" } else { "Off" }.to_string(), AccessRole::Switch, on);
        match chip {
            FILL => switch("Radar fill", self.fill),
            FFT => switch("Spectrum analyser", self.fft),
            RESET => ("Reset measurement".to_string(), String::new(), AccessRole::Button, false),
            RADAR => switch("Radar display", self.v[idx::MODE] < 0.5),
            SPECTRUM => switch("Spectrum display", self.v[idx::MODE] >= 0.5),
            _ => {
                let i = CHIP_PARAM[chip].unwrap_or(0);
                (PARAMS[i].name.to_string(), PARAMS[i].format(self.v[i]), AccessRole::Slider, false)
            }
        }
    }

    /// The parameter a slider node moves, and one step of it.
    fn slider(chip: usize) -> Option<(usize, f32)> {
        if matches!(chip, RADAR | SPECTRUM) {
            return None;
        }
        let i = (*CHIP_PARAM.get(chip)?)?;
        Some((i, if PARAMS[i].choices.is_empty() { 0.5 } else { 1.0 }))
    }
}

impl Editor for RadarVuEditor {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn size_range(&self) -> SizeRange {
        SizeRange::between((440, 224), (2200, 1120)).with_aspect(W as u32, H as u32)
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        self.zoom = width as f32 / W;
        self.canvas.invalidate_layer();
        self.menu = None;
        self.cached_key = None;
    }

    fn bind(&mut self, state: Option<EditorState>) {
        self.shared = state.and_then(|s| s.downcast::<Shared>().ok());
        self.view_fp = None;
        self.cached_key = None;
        if let Some(s) = &self.shared {
            (self.fill, self.fft) = s.toggles();
            self.meter.set_ring(s.ring());
        }
        self.apply();
    }

    fn param_changed(&mut self, index: usize, plain: f32) {
        if index < COUNT {
            self.v[index] = PARAMS[index].clamp(plain);
            self.apply();
        }
    }

    fn tick(&mut self, _dt: f32) {
        if let Some(s) = &self.shared {
            let view = s.view();
            let fp = view.fingerprint();
            if self.view_fp != Some(fp) {
                self.view_fp = Some(fp);
                self.cached_key = None;
            }
            self.meter.show(&view);
            let toggles = s.toggles();
            if toggles != (self.fill, self.fft) {
                (self.fill, self.fft) = toggles;
                self.meter.set_toggles(self.fill, self.fft);
                self.cached_key = None;
            }
        }
    }

    fn render(&mut self, scale: f32) -> Frame<'_> {
        let density = scale * self.zoom;
        let still_key = self.meter.still_key();
        let mut key = 0xcbf2_9ce4_8422_2325u64;
        macro_rules! fold {
            ($v:expr) => {{
                key = (key ^ ($v as u64)).wrapping_mul(0x0000_0100_0000_01b3);
            }};
        }
        match self.view_fp {
            None => fold!(0u64),
            Some(fp) => {
                fold!(1u64);
                fold!(fp);
            }
        }
        fold!(still_key);
        fold!(if self.v[idx::MODE] as i32 == 1 && self.fft { self.meter.ring().position() } else { 0 });
        for value in &self.v {
            fold!(value.to_bits());
        }
        fold!(self.fill as u64);
        fold!(self.fft as u64);
        fold!(self.size.0);
        fold!(self.size.1);
        fold!(self.zoom.to_bits());
        fold!(scale.to_bits());
        fold!(density.to_bits());
        match &self.menu {
            None => fold!(0u64),
            Some(menu) => {
                fold!(1u64);
                fold!(menu.param);
                fold!(menu.chip);
                for v in [menu.rect.x, menu.rect.y, menu.rect.w, menu.rect.h] {
                    fold!(v.to_bits());
                }
                match menu.hover {
                    None => fold!(0u64),
                    Some(i) => {
                        fold!(1u64);
                        fold!(i);
                    }
                }
                fold!(menu.items.len());
                for item in &menu.items {
                    fold!(item.label.len());
                    for b in item.label.bytes() {
                        fold!(b);
                    }
                    match item.value {
                        None => fold!(0u64),
                        Some(v) => {
                            fold!(1u64);
                            fold!(v.to_bits());
                        }
                    }
                    fold!(item.ticked as u64);
                }
            }
        }
        match self.typing {
            None => fold!(0u64),
            Some(i) => {
                fold!(1u64);
                fold!(i);
            }
        }
        match &self.text_request {
            None => fold!(0u64),
            Some(t) => {
                fold!(1u64);
                for v in [t.rect.x, t.rect.y, t.rect.w, t.rect.h] {
                    fold!(v.to_bits());
                }
                fold!(t.text.len());
                for b in t.text.bytes() {
                    fold!(b);
                }
                fold!(t.label.len());
                for b in t.label.bytes() {
                    fold!(b);
                }
            }
        }
        if self.cached_key == Some(key) {
            return Frame::new(&self.raster.pixels, self.raster.width, self.raster.height);
        }
        let palette = skin::palette(self.v[idx::SKIN] as i32);
        // What only a setting changes is rasterised once and kept; the moving parts are drawn over it.
        let (mut still, mut moving) = paint_layers(&mut self.meter, density);
        if let Some(menu) = &self.menu {
            menu.paint(&mut moving, palette);
        }
        typeset(&mut moving, palette.mono);
        let frame = self.raster.frame_layered(
            density,
            W,
            H,
            still_key,
            |scene| {
                typeset(&mut still, palette.mono);
                scene.cmds.append(&mut still.cmds);
            },
            &moving,
        );
        self.cached_key = Some(key);
        frame
    }

    fn mouse_down(&mut self, x: f32, y: f32, _clicks: u32) {
        self.cached_key = None;
        let p = self.to_design(x, y);
        // A click with a list open chooses a row or closes the list; it never reaches a chip.
        if let Some(menu) = self.menu.take() {
            if let Some(row) = menu.at(p) {
                self.choose(menu, row);
            }
            return;
        }
        if let Some(chip) = hit(p.x, p.y).checked_sub(1) {
            self.press(chip);
        }
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        let p = self.to_design(x, y);
        if let Some(menu) = self.menu.as_mut() {
            let hover = menu.at(p);
            if menu.hover != hover {
                menu.hover = hover;
                self.cached_key = None;
            }
        }
    }

    fn right_mouse_down(&mut self, x: f32, y: f32) -> bool {
        // The host's own menu for the parameter (automation, MIDI learn), where the host has one.
        let p = self.to_design(x, y);
        match hit(p.x, p.y).checked_sub(1).and_then(|chip| CHIP_PARAM[chip]) {
            Some(param) => {
                self.host.context_menu(param, x, y);
                true
            }
            None => false,
        }
    }

    fn wants_keys(&self) -> bool {
        self.menu.is_some()
    }

    fn key_down(&mut self, key: Key, _modifiers: Modifiers) -> bool {
        let Some(mut menu) = self.menu.take() else { return false };
        self.cached_key = None;
        let rows = menu.items.len();
        match key {
            Key::Escape => {}
            Key::Return => {
                if let Some(row) = menu.hover {
                    self.choose(menu, row);
                }
            }
            Key::Down | Key::Up => {
                let step = if key == Key::Down { 1 } else { rows - 1 };
                menu.hover = Some(menu.hover.map_or(0, |h| (h + step) % rows));
                self.menu = Some(menu);
            }
            _ => {
                self.menu = Some(menu);
                return false;
            }
        }
        true
    }

    fn focus_changed(&mut self, focused: bool) {
        if !focused {
            if self.menu.is_some() {
                self.cached_key = None;
            }
            self.menu = None;
        }
    }

    fn take_text_edit(&mut self) -> Option<TextEdit> {
        self.text_request.take()
    }

    fn text_edit_commit(&mut self, text: &str) -> bool {
        let Some(param) = self.typing else { return false };
        match PARAMS[param].parse(text) {
            Some(value) => {
                self.typing = None;
                self.set(param, value);
                true
            }
            None => false,
        }
    }

    fn text_edit_cancel(&mut self) {
        self.typing = None;
    }

    fn accessibility_nodes(&self) -> Vec<AccessNode> {
        (0..CHIP_PARAM.len())
            .map(|chip| {
                let (label, value, role, on) = self.node(chip);
                AccessNode { label, value, role, on, rect: self.chip_points(chip), focused: false, enabled: true }
            })
            .collect()
    }

    fn accessibility_action(&mut self, node: usize, action: AccessAction) -> bool {
        if node >= CHIP_PARAM.len() {
            return false;
        }
        match (Self::slider(node), action) {
            (Some((i, step)), AccessAction::Increment | AccessAction::Decrement) => {
                let before = self.v[i];
                self.set(i, before + if action == AccessAction::Increment { step } else { -step });
                self.v[i] != before
            }
            (None, AccessAction::Press) => {
                self.press(node);
                true
            }
            _ => false,
        }
    }

    fn accessibility_range(&self, node: usize) -> Option<AccessRange> {
        let (i, step) = Self::slider(node)?;
        Some(AccessRange { min: f64::from(PARAMS[i].min), max: f64::from(PARAMS[i].max), value: f64::from(self.v[i]), step: f64::from(step) })
    }

    fn accessibility_set_value(&mut self, node: usize, value: f64) -> bool {
        match Self::slider(node) {
            Some((i, _)) if value.is_finite() => {
                self.set(i, value as f32);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No label is drawn with a missing glyph, in any skin or page, with any list open: every
    /// character is in the face its label gets or in the fallback face (the two drawn symbols aside).
    #[test]
    fn every_character_on_screen_has_a_glyph() {
        let fonts = fonts();
        let mut editor = RadarVuEditor::new(EditorHost::detached());
        let mut labels = 0;
        for skin in 0..6 {
            for mode in [0.0, 1.0] {
                for meter in 0..10 {
                    editor.param_changed(idx::SKIN, skin as f32);
                    editor.param_changed(idx::MODE, mode);
                    editor.param_changed(idx::METER, meter as f32);
                    for list in [None, Some((idx::TARGET, 2)), Some((idx::CEILING, 3)), Some((idx::RESOLUTION, 10)), Some((idx::SKIN, 11))] {
                        let mut scene = radarvu_dsp::paint(&mut editor.meter);
                        if let Some((param, chip)) = list {
                            Menu::new(param, chip, 1.5).paint(&mut scene, skin::palette(skin));
                        }
                        typeset(&mut scene, skin::palette(skin).mono);
                        let mut face = FontId::DEFAULT;
                        for cmd in &scene.cmds {
                            match cmd {
                                Cmd::Font(f) => face = *f,
                                Cmd::Text { text: label, size, .. } => {
                                    labels += 1;
                                    assert!(*size > 4.0, "{label:?} is {size} high");
                                    let drawn = [&fonts.wide, &fonts.narrow, &fonts.mono, &fonts.symbols].into_iter().find(|f| f.id == face).expect("a face of ours");
                                    for c in label.chars() {
                                        assert!(has(drawn, c), "{c:?} of {label:?} has no glyph (skin {skin}, mode {mode})");
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        assert!(labels > 1000);
    }

    /// `typeset` emits the same commands with a cold cache as with a warm one, on every page,
    /// skin and with a list open (the drawn symbols included).
    #[test]
    fn typeset_is_identical_with_a_cold_and_a_warm_cache() {
        let mut editor = RadarVuEditor::new(EditorHost::detached());
        for skin in 0..6 {
            for mode in [0.0, 1.0] {
                editor.param_changed(idx::SKIN, skin as f32);
                editor.param_changed(idx::MODE, mode);
                let palette = skin::palette(skin);
                let mut scene = radarvu_dsp::paint(&mut editor.meter);
                Menu::new(idx::TARGET, 2, 1.5).paint(&mut scene, palette);
                let mut cold = scene.clone();
                let mut warm = scene;
                TYPE_SET.with(|c| *c.borrow_mut() = TypeSetCache::default());
                typeset(&mut cold, palette.mono);
                typeset(&mut warm, palette.mono);
                assert_eq!(cold.cmds, warm.cmds, "the cache changed the output (skin {skin}, mode {mode})");
            }
        }
    }

    /// A centred label with a drawn symbol stays centred on its chip.
    #[test]
    fn the_drawn_symbols_take_their_place_in_the_line() {
        let mut scene = Scene::new();
        scene.text(Point::new(100.0, 50.0), format!("{RESET_ARROW}RESET"), Color(0xffffffff), 11.0, true);
        scene.text(Point::new(100.0, 80.0), format!("POINTS 720{LIST_TRIANGLE}"), Color(0xffffffff), 11.0, true);
        typeset(&mut scene, false);
        let kinds: Vec<&str> = scene
            .cmds
            .iter()
            .map(|c| match c {
                Cmd::StrokeArc { .. } => "arc",
                Cmd::FillPoly { .. } => "poly",
                Cmd::Font(_) => "font",
                Cmd::Text { text: label, .. } if label == "RESET" || label == "POINTS 720" => "text",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["arc", "poly", "font", "text", "poly", "font", "text"]);
        let Cmd::Text { at, .. } = &scene.cmds[3] else { unreachable!() };
        let Cmd::Text { at: second, .. } = &scene.cmds[6] else { unreachable!() };
        assert!(at.x > 100.0 - 30.0 && at.x < 100.0 && second.x < 100.0 - 10.0);
    }
}
