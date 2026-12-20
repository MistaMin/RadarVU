//! Exact plugin-side replay of the GoodLookin DRI scenes RadarVU paints.
//!
//! Mirrors the SDK software rasteriser (`goodlookindri-shell`'s `raster.rs`) operation for
//! operation, with persistent still-layer pixels and bounds/culling shortcuts that skip only
//! pixels whose coverage is provably zero.

use openplugin::core::Frame;
use openplugin::dri::goodlookindri::color::Color;
use openplugin::dri::goodlookindri::scene::{Blend, Cmd, FontId, Image, Paint, Point, Rect, Scene, Shape, Stops};
use openplugin::dri::text::{self, Glyph, GlyphCache};

const BACKGROUND: u32 = 0x0007_090c;
const MAX_PIXELS: f32 = 64.0 * 1024.0 * 1024.0;

/// The scale a frame is drawn at, clamped like `SceneCanvas::begin`.
fn capped_scale(scale: f32, width: f32, height: f32) -> f32 {
    let scale = if scale.is_finite() { scale.clamp(0.25, 4.0) } else { 2.0 };
    scale.min((MAX_PIXELS / (width * height).max(1.0)).sqrt())
}

#[derive(Clone, Copy)]
struct Clip {
    cx: f32,
    cy: f32,
    hx: f32,
    hy: f32,
    r: f32,
}

enum Fill {
    Solid(Color),
    Grad { top: Color, bottom: Color, vertical: bool, bx: f32, by: f32, inv_v: f32, inv_d: f32 },
}

impl Fill {
    fn grad(top: Color, bottom: Color, vertical: bool, bx: f32, by: f32, bw: f32, bh: f32) -> Fill {
        if top == bottom {
            return Fill::Solid(top);
        }
        Fill::Grad { top, bottom, vertical, bx, by, inv_v: 1.0 / bh.max(1e-3), inv_d: 1.0 / (bw + bh).max(1e-3) }
    }
    #[inline]
    fn at(&self, x: f32, y: f32) -> Color {
        match self {
            Fill::Solid(c) => *c,
            Fill::Grad { top, bottom, vertical, bx, by, inv_v, inv_d } => {
                let t = if *vertical { (y - by) * inv_v } else { ((x - bx) + (y - by)) * inv_d };
                top.mix(*bottom, t)
            }
        }
    }
}

#[inline]
fn sd_round(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let r = r.min(hx).min(hy).max(0.0);
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn sd_ellipse(px: f32, py: f32, cx: f32, cy: f32, a: f32, b: f32) -> f32 {
    let (a, b) = (a.max(1e-3), b.max(1e-3));
    let (dx, dy) = ((px - cx) / a, (py - cy) / b);
    ((dx * dx + dy * dy).sqrt() - 1.0) * a.min(b)
}

#[inline]
fn seg_dist(px: f32, py: f32, a: Point, b: Point) -> f32 {
    let (vx, vy) = (b.x - a.x, b.y - a.y);
    let (wx, wy) = (px - a.x, py - a.y);
    let l2 = vx * vx + vy * vy;
    let t = if l2 > 0.0 { ((wx * vx + wy * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (dx, dy) = (wx - vx * t, wy - vy * t);
    (dx * dx + dy * dy).sqrt()
}

fn poly_dist(pts: &[Point], closed: bool, px: f32, py: f32) -> f32 {
    let n = pts.len();
    let mut d = f32::MAX;
    let last = if closed { n } else { n.saturating_sub(1) };
    for i in 0..last {
        d = d.min(seg_dist(px, py, pts[i], pts[(i + 1) % n]));
    }
    d
}

fn poly_signed(pts: &[Point], px: f32, py: f32) -> f32 {
    let n = pts.len();
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > py) != (b.y > py) && px < (b.x - a.x) * (py - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    let d = poly_dist(pts, true, px, py);
    if inside {
        -d
    } else {
        d
    }
}

#[derive(Clone, Copy)]
struct Sdf {
    ellipse: bool,
    cx: f32,
    cy: f32,
    hx: f32,
    hy: f32,
    r: f32,
}

impl Sdf {
    fn new(shape: Shape, s: f32) -> Sdf {
        let (rect, ellipse, r) = match shape {
            Shape::Ellipse(r) => (r, true, 0.0),
            Shape::Round(r, k) => (r, false, k),
        };
        Sdf { ellipse, cx: (rect.x + rect.w * 0.5) * s, cy: (rect.y + rect.h * 0.5) * s, hx: rect.w * 0.5 * s, hy: rect.h * 0.5 * s, r: r * s }
    }
    fn dist(&self, px: f32, py: f32) -> f32 {
        if self.ellipse {
            sd_ellipse(px, py, self.cx, self.cy, self.hx, self.hy)
        } else {
            sd_round(px, py, self.cx, self.cy, self.hx, self.hy, self.r)
        }
    }
    fn bb(&self, pad: f32) -> [f32; 4] {
        [self.cx - self.hx - pad, self.cy - self.hy - pad, self.cx + self.hx + pad, self.cy + self.hy + pad]
    }
}

enum Shader {
    Solid(Color),
    Linear { stops: Stops, ox: f32, oy: f32, dx: f32, dy: f32 },
    Radial { stops: Stops, fx: f32, fy: f32, irx: f32, iry: f32, ex: f32, ey: f32, a: f32 },
    Conic { stops: Stops, cx: f32, cy: f32, start: f32 },
}

impl Shader {
    fn new(paint: &Paint, sh: &Sdf, s: f32) -> Shader {
        match *paint {
            Paint::Solid(c) => Shader::Solid(c),
            Paint::Linear { stops, angle } => {
                let (c, n) = (angle.cos(), angle.sin());
                let he = (c.abs() * sh.hx + n.abs() * sh.hy).max(1e-3);
                Shader::Linear { stops, ox: sh.cx - c * he, oy: sh.cy - n * he, dx: c / (2.0 * he), dy: n / (2.0 * he) }
            }
            Paint::Radial { stops, center, rx, ry, focus } => {
                let (irx, iry) = (1.0 / (rx * s).max(1e-3), 1.0 / (ry * s).max(1e-3));
                let (mut ex, mut ey) = ((center.x - focus.x) * s * irx, (center.y - focus.y) * s * iry);
                let l = (ex * ex + ey * ey).sqrt();
                if l > 0.98 {
                    ex *= 0.98 / l;
                    ey *= 0.98 / l;
                }
                let (fx, fy) = (center.x * s - ex / irx, center.y * s - ey / iry);
                Shader::Radial { stops, fx, fy, irx, iry, ex, ey, a: ex * ex + ey * ey - 1.0 }
            }
            Paint::Conic { stops, center, start } => Shader::Conic { stops, cx: center.x * s, cy: center.y * s, start },
        }
    }
    #[inline]
    fn at(&self, px: f32, py: f32) -> Color {
        match self {
            Shader::Solid(c) => *c,
            Shader::Linear { stops, ox, oy, dx, dy } => stops.at((px - ox) * dx + (py - oy) * dy),
            Shader::Radial { stops, fx, fy, irx, iry, ex, ey, a } => {
                let (qx, qy) = ((px - fx) * irx, (py - fy) * iry);
                let de = qx * ex + qy * ey;
                stops.at((de - (de * de - a * (qx * qx + qy * qy)).max(0.0).sqrt()) / a)
            }
            Shader::Conic { stops, cx, cy, start } => {
                stops.at(((py - cy).atan2(px - cx) - start).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU)
            }
        }
    }
}

fn erfc(x: f32) -> f32 {
    let z = x.abs();
    let p = 1.0 + z * (0.278393 + z * (0.230389 + z * (0.000972 + z * 0.078108)));
    let p2 = p * p;
    let r = 1.0 / (p2 * p2);
    if x >= 0.0 { r } else { 2.0 - r }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn bounds(pts: &[Point]) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in pts {
        b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
    }
    b
}

/// Integer pixel index range whose centres can lie in `[lo, hi]`, conservatively padded.
fn pixel_span(lo: f32, hi: f32, limit: usize) -> (usize, usize) {
    let l = ((lo as f64 - 0.5).floor() as i64 - 1).clamp(0, limit as i64) as usize;
    let h = (((hi as f64 - 0.5).ceil() as i64) + 1).clamp(0, limit as i64) as usize;
    (l, h)
}

#[inline]
fn mark_word(bits: &mut [u64], dirty_words: &mut Vec<u32>, idx: usize, packed: u32, mask: u64) {
    let before = bits[idx];
    let after = before | mask;
    if before == 0 && after != 0 {
        dirty_words.push(packed);
    }
    bits[idx] = after;
}

#[inline]
fn mark_row(bits: &mut [u64], dirty_words: &mut Vec<u32>, words: usize, y: usize, x0: usize, x1: usize) {
    if x1 <= x0 {
        return;
    }
    let base = y * words;
    let w0 = x0 >> 6;
    let w1 = (x1 - 1) >> 6;
    let pack = |w: usize| ((y as u32) << 16) | w as u32;
    let start_mask = u64::MAX << (x0 & 63);
    let end_mask = if (x1 & 63) == 0 { u64::MAX } else { (1u64 << (x1 & 63)) - 1 };
    if w0 == w1 {
        mark_word(bits, dirty_words, base + w0, pack(w0), start_mask & end_mask);
    } else {
        mark_word(bits, dirty_words, base + w0, pack(w0), start_mask);
        for w in (w0 + 1)..w1 {
            mark_word(bits, dirty_words, base + w, pack(w), u64::MAX);
        }
        mark_word(bits, dirty_words, base + w1, pack(w1), end_mask);
    }
}

#[inline]
fn segment_row_span(a: Point, vx: f32, vy: f32, len: f64, l2: f32, rmax: f32, py: f32, sx0: usize, sx1: usize, width: usize) -> (usize, usize) {
    if vy != 0.0 && l2 > 0.0 {
        let pyd = py as f64;
        let x_line = a.x as f64 + (vx as f64) * (pyd - a.y as f64) / (vy as f64);
        let half = rmax as f64 * len / (vy as f64).abs();
        if x_line.is_finite() && half.is_finite() {
            let lo_f = (x_line - half - 0.5).floor() - 1.0;
            let hi_f = (x_line + half - 0.5).ceil() + 1.0;
            let lo = lo_f.clamp(0.0, width as f64) as usize;
            let hi = hi_f.clamp(0.0, width as f64) as usize;
            return (lo.max(sx0), hi.min(sx1));
        }
    }
    (sx0, sx1)
}

/// Fast path for one straight segment (`Line`, two-point `StrokePoly`).
#[allow(clippy::too_many_arguments)]
fn stroke_single(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    clips: &[Clip],
    a: Point,
    b: Point,
    hw: f32,
    color: Color,
    dirty: &mut [u64],
    dirty_words: &mut Vec<u32>,
    words: usize,
) {
    let margin = 0.05f32;
    let rmax = hw + 0.5 + margin;
    let qmax = rmax * rmax;
    let (sx0, sx1) = pixel_span(a.x.min(b.x) - rmax, a.x.max(b.x) + rmax, width);
    let (sy0, sy1) = pixel_span(a.y.min(b.y) - rmax, a.y.max(b.y) + rmax, height);
    if sx0 >= sx1 || sy0 >= sy1 {
        return;
    }
    let (vx, vy) = (b.x - a.x, b.y - a.y);
    let l2 = vx * vx + vy * vy;
    let len = ((vx as f64) * (vx as f64) + (vy as f64) * (vy as f64)).sqrt();
    let (ix0, ix1, iy0, iy1) = clip_interior(clips, width, height);
    for y in sy0..sy1 {
        let py = y as f32 + 0.5;
        let (xa, xb) = segment_row_span(a, vx, vy, len, l2, rmax, py, sx0, sx1, width);
        if xa >= xb {
            continue;
        }
        mark_row(dirty, dirty_words, words, y, xa, xb);
        let wy = py - a.y;
        let row_in = py >= iy0 && py <= iy1;
        let row = y * width;
        for x in xa..xb {
            let px = x as f32 + 0.5;
            let wx = px - a.x;
            let t = if l2 > 0.0 { ((wx * vx + wy * vy) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let dx = wx - vx * t;
            let dy = wy - vy * t;
            let q = dx * dx + dy * dy;
            if q > qmax {
                continue;
            }
            let d = q.sqrt();
            let shape_cov = (0.5 - (d - hw)).clamp(0.0, 1.0);
            if shape_cov <= 0.0 {
                continue;
            }
            let cov = if row_in && px >= ix0 && px <= ix1 { shape_cov } else { shape_cov * clip_coverage(clips, px, py) };
            if cov <= 0.0 {
                continue;
            }
            blend(&mut pixels[row + x], color, cov);
        }
    }
}

/// Conservative strip rasteriser for stroked polylines and arcs.
///
/// Evaluates the exact `seg_dist` / `poly_dist` formula only for pixels inside the radius of
/// interest around each segment, accumulates the minimum in a scratch map, then blends each
/// touched pixel once in `draw` order.
#[allow(clippy::too_many_arguments)]
fn stroke_path(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    clips: &[Clip],
    pts: &[Point],
    closed: bool,
    hw: f32,
    color: Color,
    scratch: &mut Vec<f32>,
    touched: &mut Vec<(u32, u32)>,
    dirty: &mut [u64],
    dirty_words: &mut Vec<u32>,
    words: usize,
) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    let margin = 0.05f32;
    let rmax = hw + 0.5 + margin;
    let qmax = rmax * rmax;
    let bb = bounds(pts);
    let (bx0, bx1) = pixel_span(bb[0] - rmax, bb[2] + rmax, width);
    let (by0, by1) = pixel_span(bb[1] - rmax, bb[3] + rmax, height);
    if bx0 >= bx1 || by0 >= by1 {
        return;
    }
    let bw = bx1 - bx0;
    let bh = by1 - by0;
    let area = bw * bh;
    if scratch.len() < area {
        scratch.resize(area, f32::MAX);
    }
    touched.clear();
    let seg_count = if closed { n } else { n - 1 };
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let (vx, vy) = (b.x - a.x, b.y - a.y);
        let l2 = vx * vx + vy * vy;
        let (sx0, sx1) = pixel_span(a.x.min(b.x) - rmax, a.x.max(b.x) + rmax, width);
        let (sy0, sy1) = pixel_span(a.y.min(b.y) - rmax, a.y.max(b.y) + rmax, height);
        let (sx0, sx1) = (sx0.max(bx0), sx1.min(bx1));
        let (sy0, sy1) = (sy0.max(by0), sy1.min(by1));
        if sx0 >= sx1 || sy0 >= sy1 {
            continue;
        }
        let len = ((vx as f64) * (vx as f64) + (vy as f64) * (vy as f64)).sqrt();
        for y in sy0..sy1 {
            let py = y as f32 + 0.5;
            let (xa, xb) = segment_row_span(a, vx, vy, len, l2, rmax, py, sx0, sx1, width);
            if xa >= xb {
                continue;
            }
            mark_row(dirty, dirty_words, words, y, xa, xb);
            let wy = py - a.y;
            let row = (y - by0) * bw;
            for x in xa..xb {
                let px = x as f32 + 0.5;
                let wx = px - a.x;
                let d = if l2 > 0.0 {
                    let t = ((wx * vx + wy * vy) / l2).clamp(0.0, 1.0);
                    let dx = wx - vx * t;
                    let dy = wy - vy * t;
                    let q = dx * dx + dy * dy;
                    if q > qmax {
                        continue;
                    }
                    q.sqrt()
                } else {
                    let t = 0.0f32;
                    let dx = wx - vx * t;
                    let dy = wy - vy * t;
                    let q = dx * dx + dy * dy;
                    if q > qmax {
                        continue;
                    }
                    q.sqrt()
                };
                let local = row + (x - bx0);
                let cur = scratch[local];
                if cur == f32::MAX {
                    scratch[local] = d;
                    touched.push((x as u32, y as u32));
                } else if d < cur {
                    scratch[local] = d;
                }
            }
        }
    }
    let (ix0, ix1, iy0, iy1) = clip_interior(clips, width, height);
    for &(xu, yu) in touched.iter() {
        let (x, y) = (xu as usize, yu as usize);
        let local = (y - by0) * bw + (x - bx0);
        let d = scratch[local];
        scratch[local] = f32::MAX;
        let shape_cov = (0.5 - (d - hw)).clamp(0.0, 1.0);
        if shape_cov <= 0.0 {
            continue;
        }
        let py = y as f32 + 0.5;
        let px = x as f32 + 0.5;
        let cov = if py >= iy0 && py <= iy1 && px >= ix0 && px <= ix1 { shape_cov } else { shape_cov * clip_coverage(clips, px, py) };
        if cov <= 0.0 {
            continue;
        }
        blend(&mut pixels[y * width + x], color, cov);
    }
    touched.clear();
}

fn pen_positions(font: FontId, label: &str, px: f32) -> (Vec<(char, f32)>, f32) {
    let f = text::face_of(font);
    let px = text::quantise(px);
    let mut pen = 0.0;
    let mut prev: Option<char> = None;
    let mut out = Vec::with_capacity(label.len());
    for c in label.chars() {
        if let Some(p) = prev {
            pen += f.horizontal_kern(p, c, px).unwrap_or(0.0);
        }
        out.push((c, pen));
        pen += f.metrics(c, px).advance_width;
        prev = Some(c);
    }
    (out, pen)
}

/// Product of the coverage of every active clip at a point.
#[inline]
fn clip_coverage(clips: &[Clip], px: f32, py: f32) -> f32 {
    let mut cov = 1.0;
    for c in clips {
        cov *= (0.5 - sd_round(px, py, c.cx, c.cy, c.hx, c.hy, c.r)).clamp(0.0, 1.0);
        if cov <= 0.0 {
            break;
        }
    }
    cov
}

/// Pixel-centre bounds where every active clip contributes coverage exactly 1.0.
#[inline]
fn clip_interior(clips: &[Clip], width: usize, height: usize) -> (f32, f32, f32, f32) {
    let mut x0 = 0.5f32;
    let mut x1 = width as f32 - 0.5;
    let mut y0 = 0.5f32;
    let mut y1 = height as f32 - 0.5;
    for c in clips {
        let r = c.r.min(c.hx).min(c.hy).max(0.0);
        let (rx, ry) = (c.hx - r, c.hy - r);
        x0 = x0.max(c.cx - rx + 0.5 + 0.01);
        x1 = x1.min(c.cx + rx - 0.5 - 0.01);
        y0 = y0.max(c.cy - ry + 0.5 + 0.01);
        y1 = y1.min(c.cy + ry - 0.5 - 0.01);
    }
    (x0, x1, y0, y1)
}

/// Source-over blend of `col` at `cov` into one opaque pixel.
#[inline]
fn blend(dst: &mut u32, col: Color, cov: f32) {
    let a = col.alpha_f() * cov;
    if a <= 0.0 {
        return;
    }
    let mix = |s: u8, d: u32| (d as f32 + (s as f32 - d as f32) * a).round() as u32;
    let (dr, dg, db) = ((*dst >> 16) & 255, (*dst >> 8) & 255, *dst & 255);
    *dst = (mix(col.r(), dr) << 16) | (mix(col.g(), dg) << 8) | mix(col.b(), db);
}

/// [`blend`] for [`Blend::Over`]; `Add` and `Screen` only brighten.
fn compose(dst: &mut u32, col: Color, cov: f32, mode: Blend) {
    let a = col.alpha_f() * cov;
    let ch = |s: u8, d: u32| -> u32 {
        let (s, d) = (s as f32, d as f32);
        let v = match mode {
            Blend::Add => d + s * a,
            _ => d + (255.0 - d) * s / 255.0 * a,
        };
        v.round().min(255.0) as u32
    };
    match mode {
        Blend::Over => blend(dst, col, cov),
        _ => {
            if a <= 0.0 {
                return;
            }
            let (dr, dg, db) = ((*dst >> 16) & 255, (*dst >> 8) & 255, *dst & 255);
            *dst = (ch(col.r(), dr) << 16) | (ch(col.g(), dg) << 8) | ch(col.b(), db);
        }
    }
}

/// Multiplies the pixel toward `col` by `cov` times its alpha.
fn darken(dst: &mut u32, col: Color, cov: f32) {
    let a = col.alpha_f() * cov;
    if a <= 0.0 {
        return;
    }
    let ch = |s: u8, d: u32| (d as f32 * (1.0 - a * (1.0 - s as f32 / 255.0))).round() as u32;
    let (dr, dg, db) = ((*dst >> 16) & 255, (*dst >> 8) & 255, *dst & 255);
    *dst = (ch(col.r(), dr) << 16) | (ch(col.g(), dg) << 8) | ch(col.b(), db);
}

/// Premultiplied `0xAARRGGBB` as `[a, r, g, b]` in 0..255.
#[inline]
fn unpack(p: u32) -> [f32; 4] {
    [(p >> 24) as f32, ((p >> 16) & 255) as f32, ((p >> 8) & 255) as f32, (p & 255) as f32]
}

/// Bilinear sample at texel coordinates (texel centres on integers), clamped at the edges.
#[inline]
fn bilinear(img: &Image, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (img.w as i64, img.h as i64);
    let (fu, fv) = (u.floor(), v.floor());
    let (tx, ty) = (u - fu, v - fv);
    let at = |x: i64, y: i64| unpack(img.px[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize]);
    let (x, y) = (fu as i64, fv as i64);
    let (p00, p10, p01, p11) = (at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1));
    let mut o = [0.0; 4];
    for i in 0..4 {
        let top = p00[i] + (p10[i] - p00[i]) * tx;
        let bot = p01[i] + (p11[i] - p01[i]) * tx;
        o[i] = top + (bot - top) * ty;
    }
    o
}

/// Premultiplied source-over of `p` scaled by `k` into one opaque pixel.
#[inline]
fn over_pre(dst: &mut u32, p: [f32; 4], k: f32) {
    let inv = 1.0 - p[0] / 255.0 * k;
    let ch = |s: f32, d: u32| (s * k + d as f32 * inv).round().clamp(0.0, 255.0) as u32;
    let (dr, dg, db) = ((*dst >> 16) & 255, (*dst >> 8) & 255, *dst & 255);
    *dst = (ch(p[1], dr) << 16) | (ch(p[2], dg) << 8) | ch(p[3], db);
}

#[inline]
fn luma(r: u8, g: u8, b: u8) -> u32 {
    2 * r as u32 + 5 * g as u32 + b as u32
}

/// Premultiplied source-over of one image pixel, with exact shortcuts for common alphas.
#[inline(always)]
fn blend_img_px(dst: &mut u32, p: u32, k: f32) {
    if p == 0 || k <= 0.0 {
        return;
    }
    if k == 1.0 {
        let a = p >> 24;
        if a == 255 {
            *dst = p & 0x00ff_ffff;
            return;
        }
        if a == 0 {
            let d = *dst;
            let ch = |shift: u32| (((d >> shift) & 255) + ((p >> shift) & 255)).min(255);
            *dst = (ch(16) << 16) | (ch(8) << 8) | ch(0);
            return;
        }
    }
    over_pre(dst, unpack(p), k);
}

/// [`blend_img_px`] with `k == 1.0` fixed, keeping the exact f32 operations.
#[inline(always)]
fn blend_img_px_k1(dst: &mut u32, p: u32) {
    let a = p >> 24;
    if a == 255 {
        *dst = p & 0x00ff_ffff;
    } else if a == 0 {
        let d = *dst;
        let ch = |shift: u32| (((d >> shift) & 255) + ((p >> shift) & 255)).min(255);
        *dst = (ch(16) << 16) | (ch(8) << 8) | ch(0);
    } else {
        let inv = 1.0 - (p >> 24) as f32 / 255.0;
        let ch = |s: u32, d: u32| ((s as f32) + (d as f32) * inv).round().clamp(0.0, 255.0) as u32;
        let (dr, dg, db) = ((*dst >> 16) & 255, (*dst >> 8) & 255, *dst & 255);
        *dst = (ch((p >> 16) & 255, dr) << 16) | (ch((p >> 8) & 255, dg) << 8) | ch(p & 255, db);
    }
}

/// Blends one glyph's coverage with its top-left corner at (`ox`, `oy`), skipping pixels off the buffer.
fn blit(pixels: &mut [u32], width: usize, height: usize, clips: &[Clip], g: &Glyph, ox: i64, oy: i64, col: Color, lift: &[f32; 256]) {
    let (ix0, ix1, iy0, iy1) = clip_interior(clips, width, height);
    let col_luma = luma(col.r(), col.g(), col.b());
    let row0 = oy.max(0);
    let row1 = (oy + g.height as i64).min(height as i64);
    let col0 = ox.max(0);
    let col1 = (ox + g.width as i64).min(width as i64);
    if row0 >= row1 || col0 >= col1 {
        return;
    }
    for row in row0..row1 {
        let py = row as f32 + 0.5;
        let gy = (row - oy) as usize;
        let row_in = py >= iy0 && py <= iy1;
        for column in col0..col1 {
            let byte = g.coverage[gy * g.width + (column - ox) as usize];
            if byte == 0 {
                continue;
            }
            let px = column as f32 + 0.5;
            let cov = byte as f32 / 255.0;
            let dst = &mut pixels[row as usize * width + column as usize];
            let cov = if col_luma > luma((*dst >> 16) as u8, (*dst >> 8) as u8, *dst as u8) { lift[byte as usize] } else { cov };
            let cov = if row_in && px >= ix0 && px <= ix1 { cov } else { cov * clip_coverage(clips, px, py) };
            blend(dst, col, cov);
        }
    }
}

pub struct FastRaster {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
    layer: Vec<u32>,
    layer_for: Option<(u64, usize, usize, u32)>,
    layered: bool,
    glyphs: GlyphCache,
    lift: [f32; 256],
    scratch: Vec<f32>,
    touched: Vec<(u32, u32)>,
    pts_buf: Vec<Point>,
    dirty: Vec<u64>,
    dirty_words: Vec<u32>,
    words: usize,
}

impl FastRaster {
    pub fn new() -> Self {
        Self {
            width: 1,
            height: 1,
            pixels: vec![0; 1],
            layer: Vec::new(),
            layer_for: None,
            layered: false,
            glyphs: GlyphCache::default(),
            lift: std::array::from_fn(|b| (b as f32 / 255.0).powf(1.0 / 1.45)),
            scratch: Vec::new(),
            touched: Vec::new(),
            pts_buf: Vec::new(),
            dirty: Vec::new(),
            dirty_words: Vec::new(),
            words: 0,
        }
    }

    /// Paints the moving scene over the cached still layer; the layer closure runs only when
    /// `key`, the pixel size or the scale changed.
    pub fn frame_layered<'a>(
        &'a mut self,
        density: f32,
        width_pts: f32,
        height_pts: f32,
        key: u64,
        layer: impl FnOnce(&mut Scene),
        moving: &Scene,
    ) -> Frame<'a> {
        let scale = capped_scale(density, width_pts, height_pts);
        let w = (width_pts * scale).round().max(1.0) as usize;
        let h = (height_pts * scale).round().max(1.0) as usize;
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.pixels = vec![0; w * h];
            self.words = (w + 63) / 64;
            self.dirty = vec![0; h * self.words];
            self.dirty_words.clear();
        }
        let wanted = (key, w, h, scale.to_bits());
        let layer_ready = self.layer_for == Some(wanted);
        if !layer_ready {
            self.layered = false;
            self.clear();
            let mut scene = Scene::new();
            layer(&mut scene);
            self.replay(&scene, scale);
            self.layer.clear();
            self.layer.extend_from_slice(&self.pixels);
            self.layer_for = Some(wanted);
        } else if self.layered {
            let (w, h) = (self.width, self.height);
            let marked: usize = self
                .dirty_words
                .iter()
                .map(|&p| {
                    let y = (p >> 16) as usize;
                    let wi = (p & 0xffff) as usize;
                    self.dirty[y * self.words + wi].count_ones() as usize
                })
                .sum();
            if marked * 2 > h * self.words {
                self.pixels.copy_from_slice(&self.layer);
            } else {
                for &packed in &self.dirty_words {
                    let y = (packed >> 16) as usize;
                    let wi = (packed & 0xffff) as usize;
                    let row = y * w;
                    let mut word = self.dirty[y * self.words + wi];
                    while word != 0 {
                        let start = word.trailing_zeros() as usize;
                        let len = (!(word >> start)).trailing_zeros() as usize;
                        let x0 = (wi << 6) + start;
                        let x1 = (x0 + len).min(w);
                        if x1 > x0 {
                            self.pixels[row + x0..row + x1].copy_from_slice(&self.layer[row + x0..row + x1]);
                        }
                        if start + len >= 64 {
                            word = 0;
                        } else {
                            word &= !(((1u64 << len) - 1) << start);
                        }
                    }
                }
            }
        } else {
            self.pixels.copy_from_slice(&self.layer);
        }
        self.replay(moving, scale);
        self.layered = true;
        Frame::new(&self.pixels, w, h)
    }

    fn clear(&mut self) {
        for p in self.pixels.iter_mut() {
            *p = BACKGROUND;
        }
    }

    fn shade<F: FnMut(&mut u32, f32, f32, f32)>(&mut self, clips: &[Clip], bb: [f32; 4], mut f: F) {
        let x0 = ((bb[0].floor() as i64) - 1).max(0) as usize;
        let y0 = ((bb[1].floor() as i64) - 1).max(0) as usize;
        let x1 = (((bb[2].ceil() as i64) + 1).max(0) as usize).min(self.width);
        let y1 = (((bb[3].ceil() as i64) + 1).max(0) as usize).min(self.height);
        if x1 > x0 && y1 > y0 {
            let words = self.words;
            for y in y0..y1 {
                mark_row(&mut self.dirty, &mut self.dirty_words, words, y, x0, x1);
            }
        }
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (ix0, ix1, iy0, iy1) = clip_interior(clips, self.width, self.height);
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row_in = py >= iy0 && py <= iy1;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let cc = if row_in && px >= ix0 && px <= ix1 { 1.0 } else { clip_coverage(clips, px, py) };
                if cc > 0.0 {
                    f(&mut self.pixels[y * self.width + x], px, py, cc);
                }
            }
        }
    }

    fn image(&mut self, clips: &[Clip], img: &Image, dest: Rect, opacity: f32, s: f32) {
        let op = opacity.clamp(0.0, 1.0);
        let (x, y, w, h) = (dest.x * s, dest.y * s, dest.w * s, dest.h * s);
        let (iw, ih) = (img.w as usize, img.h as usize);
        if op <= 0.0 || iw == 0 || ih == 0 || !(w > 0.0 && h > 0.0) {
            return;
        }
        let whole = |v: f32| (v - v.round()).abs() < 1e-3;
        if whole(x) && whole(y) && (w - iw as f32).abs() < 1e-3 && (h - ih as f32).abs() < 1e-3 {
            let (ox, oy) = (x.round() as i64, y.round() as i64);
            let (ix0, ix1, iy0, iy1) = clip_interior(clips, self.width, self.height);
            let i_start = if ox < 0 { (-ox).min(iw as i64) } else { 0 } as usize;
            let i_end = (self.width as i64 - ox).clamp(0, iw as i64) as usize;
            let j_start = if oy < 0 { (-oy).min(ih as i64) } else { 0 } as usize;
            let j_end = (self.height as i64 - oy).clamp(0, ih as i64) as usize;
            if i_start >= i_end || j_start >= j_end {
                return;
            }
            let (px_start, px_end) = (ox + i_start as i64, ox + i_end as i64);
            for j in j_start..j_end {
                let py_i = oy + j as i64;
                let py = py_i as f32 + 0.5;
                let row_off = py_i as usize * self.width;
                let img_row = &img.px[j * iw..j * iw + iw];
                let (mut row_lo, mut row_hi) = (i_end, 0usize);
                let (ilo, ihi) = if py >= iy0 && py <= iy1 {
                    let lo = ((ix0 - 0.5).ceil() as i64).clamp(px_start, px_end) - ox;
                    let hi = (((ix1 - 0.5).floor() as i64) + 1).clamp(px_start, px_end) - ox;
                    let ilo = lo.clamp(i_start as i64, i_end as i64) as usize;
                    let ihi = hi.clamp(i_start as i64, i_end as i64) as usize;
                    (ilo, ihi.max(ilo))
                } else {
                    (i_start, i_start)
                };
                for i in i_start..ilo {
                    let p = img_row[i];
                    if p != 0 {
                        row_lo = row_lo.min(i);
                        row_hi = row_hi.max(i + 1);
                        let px = (ox + i as i64) as f32 + 0.5;
                        let k = op * clip_coverage(clips, px, py);
                        blend_img_px(&mut self.pixels[row_off + (ox + i as i64) as usize], p, k);
                    }
                }
                if op == 1.0 {
                    let xs = (ox + ilo as i64) as usize;
                    let xe = (ox + ihi as i64) as usize;
                    let src = &img_row[ilo..ihi];
                    let dsts = &mut self.pixels[row_off + xs..row_off + xe];
                    let mut k0 = 0usize;
                    while k0 + 8 <= src.len() {
                        let c = &src[k0..k0 + 8];
                        if (c[0] | c[1] | c[2] | c[3] | c[4] | c[5] | c[6] | c[7]) != 0 {
                            for j in 0..8 {
                                let p = c[j];
                                if p != 0 {
                                    let idx = k0 + j;
                                    row_lo = row_lo.min(ilo + idx);
                                    row_hi = row_hi.max(ilo + idx + 1);
                                    blend_img_px_k1(&mut dsts[idx], p);
                                }
                            }
                        }
                        k0 += 8;
                    }
                    while k0 < src.len() {
                        let p = src[k0];
                        if p != 0 {
                            row_lo = row_lo.min(ilo + k0);
                            row_hi = row_hi.max(ilo + k0 + 1);
                            blend_img_px_k1(&mut dsts[k0], p);
                        }
                        k0 += 1;
                    }
                } else {
                    for i in ilo..ihi {
                        let p = img_row[i];
                        if p != 0 {
                            row_lo = row_lo.min(i);
                            row_hi = row_hi.max(i + 1);
                            blend_img_px(&mut self.pixels[row_off + (ox + i as i64) as usize], p, op);
                        }
                    }
                }
                for i in ihi..i_end {
                    let p = img_row[i];
                    if p != 0 {
                        row_lo = row_lo.min(i);
                        row_hi = row_hi.max(i + 1);
                        let px = (ox + i as i64) as f32 + 0.5;
                        let k = op * clip_coverage(clips, px, py);
                        blend_img_px(&mut self.pixels[row_off + (ox + i as i64) as usize], p, k);
                    }
                }
                if row_lo < row_hi {
                    mark_row(&mut self.dirty, &mut self.dirty_words, self.words, py_i as usize, (ox + row_lo as i64) as usize, (ox + row_hi as i64) as usize);
                }
            }
            return;
        }
        let (su, sv) = (iw as f32 / w, ih as f32 / h);
        let (cx, cy, hx, hy) = (x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5);
        self.shade(clips, [x, y, x + w, y + h], |dst, px, py, cc| {
            let k = (0.5 - sd_round(px, py, cx, cy, hx, hy, 0.0)).clamp(0.0, 1.0) * cc * op;
            if k > 0.0 {
                over_pre(dst, bilinear(img, (px - x) * su - 0.5, (py - y) * sv - 0.5), k);
            }
        });
    }

    fn draw<D: Fn(f32, f32) -> f32>(&mut self, clips: &[Clip], bb: [f32; 4], dist: D, fill: &Fill) {
        let x0 = ((bb[0].floor() as i64) - 1).max(0) as usize;
        let y0 = ((bb[1].floor() as i64) - 1).max(0) as usize;
        let x1 = (((bb[2].ceil() as i64) + 1).max(0) as usize).min(self.width);
        let y1 = (((bb[3].ceil() as i64) + 1).max(0) as usize).min(self.height);
        if x1 > x0 && y1 > y0 {
            let words = self.words;
            for y in y0..y1 {
                mark_row(&mut self.dirty, &mut self.dirty_words, words, y, x0, x1);
            }
        }
        let (ix0, ix1, iy0, iy1) = clip_interior(clips, self.width, self.height);
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row_in = py >= iy0 && py <= iy1;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let shape_cov = (0.5 - dist(px, py)).clamp(0.0, 1.0);
                if shape_cov <= 0.0 {
                    continue;
                }
                let cov = if row_in && px >= ix0 && px <= ix1 { shape_cov } else { shape_cov * clip_coverage(clips, px, py) };
                if cov <= 0.0 {
                    continue;
                }
                blend(&mut self.pixels[y * self.width + x], fill.at(px, py), cov);
            }
        }
    }

    fn replay(&mut self, scene: &Scene, s: f32) {
        let words = self.words;
        for packed in self.dirty_words.drain(..) {
            let y = (packed >> 16) as usize;
            let wi = (packed & 0xffff) as usize;
            self.dirty[y * words + wi] = 0;
        }
        let mut clips: Vec<Clip> = Vec::new();
        let mut font = FontId::DEFAULT;
        for cmd in &scene.cmds {
            match cmd {
                Cmd::FillEllipse { rect, top, bottom, diagonal } => {
                    let (x, y, w, h) = (rect.x * s, rect.y * s, rect.w * s, rect.h * s);
                    let fill = Fill::grad(*top, *bottom, !*diagonal, x, y, w, h);
                    let (cx, cy, a, b) = (x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5);
                    self.draw(&clips, [x, y, x + w, y + h], |px, py| sd_ellipse(px, py, cx, cy, a, b), &fill);
                }
                Cmd::StrokeEllipse { rect, color, width } => {
                    let (x, y, w, h) = (rect.x * s, rect.y * s, rect.w * s, rect.h * s);
                    let hw = (width * s).max(1.0) * 0.5;
                    let (cx, cy, a, b) = (x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5);
                    self.draw(&clips, [x - hw, y - hw, x + w + hw, y + h + hw], |px, py| sd_ellipse(px, py, cx, cy, a, b).abs() - hw, &Fill::Solid(*color));
                }
                Cmd::FillRoundRect { rect, radius, top, bottom, vertical } => {
                    let (x, y, w, h) = (rect.x * s, rect.y * s, rect.w * s, rect.h * s);
                    let fill = Fill::grad(*top, *bottom, *vertical, x, y, w, h);
                    let (cx, cy, hx, hy, r) = (x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, radius * s);
                    self.draw(&clips, [x, y, x + w, y + h], |px, py| sd_round(px, py, cx, cy, hx, hy, r), &fill);
                }
                Cmd::FillRect { rect, top, bottom, vertical } => {
                    let (x, y, w, h) = (rect.x * s, rect.y * s, rect.w * s, rect.h * s);
                    let fill = Fill::grad(*top, *bottom, *vertical, x, y, w, h);
                    let (cx, cy, hx, hy) = (x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5);
                    self.draw(&clips, [x, y, x + w, y + h], |px, py| sd_round(px, py, cx, cy, hx, hy, 0.0), &fill);
                }
                Cmd::StrokeRoundRect { rect, radius, color, width } => {
                    let (x, y, w, h) = (rect.x * s, rect.y * s, rect.w * s, rect.h * s);
                    let hw = (width * s).max(1.0) * 0.5;
                    let (cx, cy, hx, hy, r) = (x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5, radius * s);
                    self.draw(
                        &clips,
                        [x - hw, y - hw, x + w + hw, y + h + hw],
                        |px, py| sd_round(px, py, cx, cy, hx, hy, r).abs() - hw,
                        &Fill::Solid(*color),
                    );
                }
                Cmd::Line { a, b, color, width } => {
                    let (a, b) = (a.mul(s), b.mul(s));
                    let hw = (width * s).max(1.0) * 0.5;
                    stroke_single(
                        &mut self.pixels,
                        self.width,
                        self.height,
                        &clips,
                        a,
                        b,
                        hw,
                        *color,
                        &mut self.dirty,
                        &mut self.dirty_words,
                        self.words,
                    );
                }
                Cmd::FillPoly { pts, top, bottom, diagonal } => {
                    if pts.len() < 3 {
                        continue;
                    }
                    let pts: Vec<Point> = pts.iter().map(|p| p.mul(s)).collect();
                    let bb = bounds(&pts);
                    let fill = Fill::grad(*top, *bottom, !*diagonal, bb[0], bb[1], bb[2] - bb[0], bb[3] - bb[1]);
                    self.draw(&clips, bb, |px, py| poly_signed(&pts, px, py), &fill);
                }
                Cmd::StrokePoly { pts, color, width, closed } => {
                    if pts.len() < 2 {
                        continue;
                    }
                    let hw = (width * s).max(1.0) * 0.5;
                    if !*closed && pts.len() == 2 {
                        stroke_single(
                            &mut self.pixels,
                            self.width,
                            self.height,
                            &clips,
                            pts[0].mul(s),
                            pts[1].mul(s),
                            hw,
                            *color,
                            &mut self.dirty,
                            &mut self.dirty_words,
                            self.words,
                        );
                        continue;
                    }
                    self.pts_buf.clear();
                    self.pts_buf.extend(pts.iter().map(|p| p.mul(s)));
                    stroke_path(
                        &mut self.pixels,
                        self.width,
                        self.height,
                        &clips,
                        &self.pts_buf,
                        *closed,
                        hw,
                        *color,
                        &mut self.scratch,
                        &mut self.touched,
                        &mut self.dirty,
                        &mut self.dirty_words,
                        self.words,
                    );
                }
                Cmd::StrokeArc { center, radius, from, to, color, width } => {
                    let (c, r) = (center.mul(s), radius * s);
                    let steps = (((to - from).abs() * r / 2.0).ceil() as usize).clamp(4, 512);
                    self.pts_buf.clear();
                    for i in 0..=steps {
                        let a = from + (to - from) * i as f32 / steps as f32;
                        self.pts_buf.push(Point::new(c.x + r * a.cos(), c.y + r * a.sin()));
                    }
                    let hw = (width * s).max(1.0) * 0.5;
                    stroke_path(
                        &mut self.pixels,
                        self.width,
                        self.height,
                        &clips,
                        &self.pts_buf,
                        false,
                        hw,
                        *color,
                        &mut self.scratch,
                        &mut self.touched,
                        &mut self.dirty,
                        &mut self.dirty_words,
                        self.words,
                    );
                }
                Cmd::Text { at, text: label, color, size, center } => {
                    let px = text::quantise(size * s);
                    let (pens, total) = pen_positions(font, label, px);
                    let x0 = if *center { at.x * s - total * 0.5 } else { at.x * s };
                    let baseline = at.y * s + px * text::MIDDLE;
                    for (c, pen) in pens {
                        let g = self.glyphs.get_in(font, c, px);
                        let ox = (x0 + pen).round() as i64 + g.left as i64;
                        let oy = (baseline - g.top as f32).round() as i64;
                        let (gw, gh) = (g.width as i64, g.height as i64);
                        if gw > 0 && gh > 0 {
                            let (gx0, gx1) = (ox.max(0), (ox + gw).min(self.width as i64));
                            let (gy0, gy1) = (oy.max(0), (oy + gh).min(self.height as i64));
                            if gx1 > gx0 && gy1 > gy0 {
                                let words = self.words;
                                for y in gy0..gy1 {
                                    mark_row(&mut self.dirty, &mut self.dirty_words, words, y as usize, gx0 as usize, gx1 as usize);
                                }
                            }
                        }
                        blit(&mut self.pixels, self.width, self.height, &clips, g, ox, oy, *color, &self.lift);
                    }
                }
                Cmd::ClipRound { rect, radius } => {
                    clips.push(Clip { cx: (rect.x + rect.w * 0.5) * s, cy: (rect.y + rect.h * 0.5) * s, hx: rect.w * 0.5 * s, hy: rect.h * 0.5 * s, r: radius * s });
                }
                Cmd::PopClip => {
                    clips.pop();
                }
                Cmd::Font(f) => font = *f,
                Cmd::Fill { shape, paint, feather, blend } => {
                    let sh = Sdf::new(*shape, s);
                    let shader = Shader::new(paint, &sh, s);
                    let (f, mode) = (feather * s, *blend);
                    self.shade(&clips, sh.bb(0.0), |dst, px, py, cc| {
                        let d = sh.dist(px, py);
                        let cov = if f > 1.0 { smooth(-d / f) } else { (0.5 - d).clamp(0.0, 1.0) } * cc;
                        if cov > 0.0 {
                            compose(dst, shader.at(px, py), cov, mode);
                        }
                    });
                }
                Cmd::Shadow { shape, sigma, color } => {
                    let sh = Sdf::new(*shape, s);
                    let sg = (sigma * s).max(0.3);
                    let k = std::f32::consts::FRAC_1_SQRT_2 / sg;
                    self.shade(&clips, sh.bb(sg * 3.5), |dst, px, py, cc| darken(dst, *color, 0.5 * erfc(sh.dist(px, py) * k) * cc));
                }
                Cmd::InnerShadow { shape, offset, sigma, color } => {
                    let sh = Sdf::new(*shape, s);
                    let moved = Sdf::new(shape.translated(*offset), s);
                    let k = std::f32::consts::FRAC_1_SQRT_2 / (sigma * s).max(0.3);
                    self.shade(&clips, sh.bb(0.0), |dst, px, py, cc| {
                        let mask = (0.5 - sh.dist(px, py)).clamp(0.0, 1.0) * cc;
                        if mask > 0.0 {
                            darken(dst, *color, mask * 0.5 * erfc(-moved.dist(px, py) * k));
                        }
                    });
                }
                Cmd::Image { img, dest, opacity } => self.image(&clips, img, *dest, *opacity, s),
                _ => {}
            }
        }
    }
}
