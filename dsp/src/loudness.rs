//! Loudness: ITU-R BS.1770-5 K-weighting, gating and true peak, with the EBU Tech 3341 time scales
//! (momentary 0.4 s, short-term 3 s) and the EBU Tech 3342 loudness range.
//!
//! Energy is kept in 1 ms sub-blocks, so every window is a sliding rectangular window and the
//! 400 ms gating blocks (75 % overlap, one every 100 ms) are exact at any sample rate.
//! A mono input is one channel with weight 1, as BS.1770 defines it. Stereo is L + R, both weight 1.
//!
//! This engine is the verified implementation shared with ArcVu; the EBU 3341/3342 calibration
//! tests live at the bottom and must not be weakened.

use std::cell::Cell;

pub const FLOOR: f32 = -200.0;
const RING: usize = 30_008;
const BINS: usize = 10_000; // 0.01 LU steps from -70 to +30 LUFS
const BIN_LU: f64 = 0.01;
const ABS_GATE: f64 = -70.0;
const OFFSET: f64 = -0.691;

#[derive(Clone, Copy, Default)]
struct Biquad { b0: f64, b1: f64, b2: f64, a1: f64, a2: f64, z1: f64, z2: f64 }

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Stage 1 (head shelf) and stage 2 (RLB high-pass). At 48 kHz these are the BS.1770 Table 1 and 2
/// values; other rates keep the same frequency response through the analogue prototype.
pub fn k_weighting(sr: f64) -> ([f64; 5], [f64; 5]) {
    if (sr - 48_000.0).abs() < 0.5 {
        return ([1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585],
                [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621]);
    }
    let (f0, g, q) = (1681.974450955533_f64, 3.999843853973347_f64, 0.7071752369554196_f64);
    let k = (std::f64::consts::PI * f0 / sr).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let s1 = [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0,
              2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    let (f0, q) = (38.13547087602444_f64, 0.5003270373238773_f64);
    let k = (std::f64::consts::PI * f0 / sr).tan();
    let a0 = 1.0 + k / q + k * k;
    let s2 = [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0];
    (s1, s2)
}

fn biquad(c: [f64; 5]) -> Biquad { Biquad { b0: c[0], b1: c[1], b2: c[2], a1: c[3], a2: c[4], z1: 0.0, z2: 0.0 } }

/// BS.1770-5 Annex 2, 4x interpolating FIR, 12 taps per phase (rows are taps, columns are phases).
const TP_FIR: [[f64; 4]; 12] = [
    [0.0017089843750, -0.0291748046875, -0.0189208984375, -0.0083007812500],
    [0.0109863281250, 0.0292968750000, 0.0330810546875, 0.0148925781250],
    [-0.0196533203125, -0.0517578125000, -0.0582275390625, -0.0266113281250],
    [0.0332031250000, 0.0891113281250, 0.1015625000000, 0.0476074218750],
    [-0.0594482421875, -0.1665039062500, -0.2003173828125, -0.1022949218750],
    [0.1373291015625, 0.4650878906250, 0.7797851562500, 0.9721679687500],
    [0.9721679687500, 0.7797851562500, 0.4650878906250, 0.1373291015625],
    [-0.1022949218750, -0.2003173828125, -0.1665039062500, -0.0594482421875],
    [0.0476074218750, 0.1015625000000, 0.0891113281250, 0.0332031250000],
    [-0.0266113281250, -0.0582275390625, -0.0517578125000, -0.0196533203125],
    [0.0148925781250, 0.0330810546875, 0.0292968750000, 0.0109863281250],
    [-0.0083007812500, -0.0189208984375, -0.0291748046875, 0.0017089843750],
];

/// Counts and energies of block loudness values in 0.01 LU bins, for the gated statistics.
struct Histogram {
    count: Vec<u32>,
    energy: Vec<f64>,
    /// Populated bins sit in `lo..hi`; empty when `lo >= hi`.
    lo: usize,
    hi: usize,
}

impl Histogram {
    fn new() -> Self { Self { count: vec![0; BINS], energy: vec![0.0; BINS], lo: BINS, hi: 0 } }
    fn clear(&mut self) {
        if self.lo < self.hi {
            self.count[self.lo..self.hi].fill(0);
            self.energy[self.lo..self.hi].fill(0.0);
        }
        self.lo = BINS;
        self.hi = 0;
    }
    fn add(&mut self, loudness: f64, z: f64) {
        if loudness <= ABS_GATE { return; }
        let i = (((loudness - ABS_GATE) / BIN_LU) as usize).min(BINS - 1);
        self.count[i] += 1;
        self.energy[i] += z;
        self.lo = self.lo.min(i);
        self.hi = self.hi.max(i + 1);
    }
    /// First bin above the threshold that sits `rel` LU below the absolute-gated mean, or None when empty.
    fn relative_start(&self, rel: f64) -> Option<usize> {
        let (n, e) = (self.lo..self.hi).fold((0u64, 0.0f64), |a, i| (a.0 + self.count[i] as u64, a.1 + self.energy[i]));
        if n == 0 { return None; }
        let threshold = OFFSET + 10.0 * (e / n as f64).log10() + rel;
        Some((((threshold - ABS_GATE) / BIN_LU).floor() + 1.0).clamp(0.0, BINS as f64) as usize)
    }
    fn integrated(&self) -> Option<f64> {
        let start = self.relative_start(-10.0)?;
        let (n, e) = (start.max(self.lo)..self.hi).fold((0u64, 0.0f64), |a, i| (a.0 + self.count[i] as u64, a.1 + self.energy[i]));
        if n == 0 { return None; }
        Some(OFFSET + 10.0 * (e / n as f64).log10())
    }
    fn range(&self) -> Option<f64> {
        let start = self.relative_start(-20.0)?;
        let from = start.max(self.lo);
        if from >= self.hi { return None; }
        let n: u64 = self.count[from..self.hi].iter().map(|c| *c as u64).sum();
        if n == 0 { return None; }
        let pick = |percent: f64| -> f64 {
            // Tech 3342 reference: sorted(round((n - 1) * p / 100 + 1)), one-based.
            let rank = (((n - 1) as f64) * percent / 100.0 + 1.0).round() as u64;
            let mut seen = 0u64;
            for i in from..self.hi {
                seen += self.count[i] as u64;
                if seen >= rank { return ABS_GATE + (i as f64 + 0.5) * BIN_LU; }
            }
            ABS_GATE + (BINS as f64) * BIN_LU
        };
        Some(pick(95.0) - pick(10.0))
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Readings {
    pub momentary: f32,
    pub short_term: f32,
    pub sliding: f32,
    pub integrated: f32,
    pub range: f32,
    pub true_peak: f32,
    pub max_momentary: f32,
    pub max_short_term: f32,
    /// 1 once 60 s have been measured since the reset (the range reading is not stable before that).
    pub range_stable: i32,
    /// Seconds measured since the reset.
    pub elapsed: f32,
    /// Highest absolute sample value since the reset, in dBFS.
    pub sample_peak: f32,
}

pub struct Loudness {
    sr: f64,
    stage1: [Biquad; 2],
    stage2: [Biquad; 2],
    tp_hist: [[f64; 24]; 2],
    tp_pos: usize,
    tp_fill: u8,
    tp_max: f64,
    sample_max: f64,
    ring_e: Vec<f64>,
    ring_n: Vec<u32>,
    n_sub: u64,
    sub_energy: f64,
    sub_start: u64,
    samples: u64,
    edge: f64,
    win: [usize; 3],
    win_e: [f64; 3],
    win_n: [u64; 3],
    integrated_hist: Histogram,
    range_hist: Histogram,
    integrated: f64,
    range: f64,
    max_m: f64,
    max_s: f64,
    /// The z (mean energy) that produced max_m/max_s; db() is monotone in z, so a push whose z
    /// does not beat these skips the log10 without changing the max.
    max_m_z: f64,
    max_s_z: f64,
    /// The readings of the last push-derived state; `None` after push/reset/set_window changed it.
    cached: Cell<Option<Readings>>,
    /// Last true_peak/sample_peak, keyed on the tp_max/sample_max bits: the maxima only change
    /// when a new peak arrives, so repeated readings between peaks skip the two log10.
    peak_cache: Cell<(u64, u64, f32, f32)>,
}

fn db(z: f64) -> f64 { if z < 1.0e-14 { FLOOR as f64 } else { OFFSET + 10.0 * z.log10() } }

impl Loudness {
    pub fn new(sample_rate: f64) -> Self {
        let mut l = Self {
            sr: 48_000.0, stage1: [Biquad::default(); 2], stage2: [Biquad::default(); 2],
            tp_hist: [[0.0; 24]; 2], tp_pos: 0, tp_fill: 0, tp_max: 0.0, sample_max: 0.0,
            ring_e: vec![0.0; RING], ring_n: vec![0; RING], n_sub: 0, sub_energy: 0.0, sub_start: 0,
            samples: 0, edge: 48.0, win: [400, 3000, 10_000], win_e: [0.0; 3], win_n: [0; 3],
            integrated_hist: Histogram::new(), range_hist: Histogram::new(),
            integrated: FLOOR as f64, range: 0.0, max_m: FLOOR as f64, max_s: FLOOR as f64,
            max_m_z: 0.0, max_s_z: 0.0, cached: Cell::new(None),
            peak_cache: Cell::new((0, 0, FLOOR, FLOOR)),
        };
        l.set_sample_rate(sample_rate);
        l
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sr = sample_rate.clamp(8_000.0, 768_000.0);
        let (s1, s2) = k_weighting(self.sr);
        self.stage1 = [biquad(s1); 2];
        self.stage2 = [biquad(s2); 2];
        self.reset();
    }

    pub fn sample_rate(&self) -> f64 { self.sr }

    /// Length of the extra sliding window, 1 to 30 s.
    pub fn set_window(&mut self, seconds: f32) {
        let w = ((seconds.clamp(1.0, 30.0) * 1000.0).round() as usize).min(RING - 8);
        if w == self.win[2] { return; }
        self.win[2] = w;
        self.cached.set(None);
        let (mut e, mut n) = (0.0, 0u64);
        let have = (self.n_sub as usize).min(w);
        for k in 0..have {
            let i = (self.n_sub as usize - 1 - k) % RING;
            e += self.ring_e[i];
            n += self.ring_n[i] as u64;
        }
        self.win_e[2] = e;
        self.win_n[2] = n;
    }

    pub fn reset(&mut self) {
        for c in 0..2 {
            self.stage1[c].z1 = 0.0; self.stage1[c].z2 = 0.0;
            self.stage2[c].z1 = 0.0; self.stage2[c].z2 = 0.0;
        }
        self.tp_hist = [[0.0; 24]; 2];
        self.tp_fill = 0;
        self.tp_max = 0.0;
        self.sample_max = 0.0;
        self.ring_e.iter_mut().for_each(|v| *v = 0.0);
        self.ring_n.iter_mut().for_each(|v| *v = 0);
        self.n_sub = 0; self.sub_energy = 0.0; self.sub_start = 0; self.samples = 0;
        self.edge = self.sr / 1000.0;
        self.win_e = [0.0; 3];
        self.win_n = [0; 3];
        self.integrated_hist.clear();
        self.range_hist.clear();
        self.integrated = FLOOR as f64;
        self.range = 0.0;
        self.max_m = FLOOR as f64;
        self.max_s = FLOOR as f64;
        self.max_m_z = 0.0;
        self.max_s_z = 0.0;
        self.cached.set(None);
    }

    /// One frame. With `stereo` false only `l` is measured (a mono input, weight 1).
    #[inline]
    pub fn process(&mut self, l: f32, r: f32, stereo: bool) {
        // Keep the once-per-millisecond block push out of the per-frame hot path's registers.
        #[inline(never)]
        fn push_slow(l: &mut Loudness, e: f64, n: u32) { l.push(e, n); }
        let x0 = l as f64;
        let pos = self.tp_pos;
        let fill = self.tp_fill;
        let mut tp_max = self.tp_max;
        let mut sample_max = self.sample_max;
        let energy;
        if stereo {
            let x1 = r as f64;
            #[cfg(target_arch = "aarch64")]
            {
                // Both channels share the same K-weighting coefficients (set_sample_rate builds them alike).
                // SAFETY: NEON is baseline on aarch64 and every lane performs the same IEEE ops as Biquad::run.
                unsafe {
                    use std::arch::aarch64::*;
                    let xv = vcombine_f64(vdup_n_f64(x0), vdup_n_f64(x1));
                    let c = self.stage1[0];
                    let mut z1 = vcombine_f64(vdup_n_f64(c.z1), vdup_n_f64(self.stage1[1].z1));
                    let mut z2 = vcombine_f64(vdup_n_f64(c.z2), vdup_n_f64(self.stage1[1].z2));
                    let y1 = vaddq_f64(vmulq_f64(vdupq_n_f64(c.b0), xv), z1);
                    z1 = vaddq_f64(vsubq_f64(vmulq_f64(vdupq_n_f64(c.b1), xv), vmulq_f64(vdupq_n_f64(c.a1), y1)), z2);
                    z2 = vsubq_f64(vmulq_f64(vdupq_n_f64(c.b2), xv), vmulq_f64(vdupq_n_f64(c.a2), y1));
                    self.stage1[0].z1 = vgetq_lane_f64::<0>(z1);
                    self.stage1[1].z1 = vgetq_lane_f64::<1>(z1);
                    self.stage1[0].z2 = vgetq_lane_f64::<0>(z2);
                    self.stage1[1].z2 = vgetq_lane_f64::<1>(z2);
                    let c = self.stage2[0];
                    let mut z1 = vcombine_f64(vdup_n_f64(c.z1), vdup_n_f64(self.stage2[1].z1));
                    let mut z2 = vcombine_f64(vdup_n_f64(c.z2), vdup_n_f64(self.stage2[1].z2));
                    let y = vaddq_f64(vmulq_f64(vdupq_n_f64(c.b0), y1), z1);
                    z1 = vaddq_f64(vsubq_f64(vmulq_f64(vdupq_n_f64(c.b1), y1), vmulq_f64(vdupq_n_f64(c.a1), y)), z2);
                    z2 = vsubq_f64(vmulq_f64(vdupq_n_f64(c.b2), y1), vmulq_f64(vdupq_n_f64(c.a2), y));
                    self.stage2[0].z1 = vgetq_lane_f64::<0>(z1);
                    self.stage2[1].z1 = vgetq_lane_f64::<1>(z1);
                    self.stage2[0].z2 = vgetq_lane_f64::<0>(z2);
                    self.stage2[1].z2 = vgetq_lane_f64::<1>(z2);
                    let ya = vgetq_lane_f64::<0>(y);
                    let yb = vgetq_lane_f64::<1>(y);
                    let mut e = 0.0;
                    e += ya * ya;
                    e += yb * yb;
                    energy = e;
                }
            }
            #[cfg(not(target_arch = "aarch64"))]
            {
                let c1 = self.stage1[0];
                let c2 = self.stage2[0];
                let mut a1 = c1.z1;
                let mut a2 = c1.z2;
                let mut b1 = self.stage1[1].z1;
                let mut b2 = self.stage1[1].z2;
                let y1a = c1.b0 * x0 + a1;
                a1 = c1.b1 * x0 - c1.a1 * y1a + a2;
                a2 = c1.b2 * x0 - c1.a2 * y1a;
                let y1b = c1.b0 * x1 + b1;
                b1 = c1.b1 * x1 - c1.a1 * y1b + b2;
                b2 = c1.b2 * x1 - c1.a2 * y1b;
                self.stage1[0].z1 = a1;
                self.stage1[0].z2 = a2;
                self.stage1[1].z1 = b1;
                self.stage1[1].z2 = b2;
                let mut a1 = c2.z1;
                let mut a2 = c2.z2;
                let mut b1 = self.stage2[1].z1;
                let mut b2 = self.stage2[1].z2;
                let ya = c2.b0 * y1a + a1;
                a1 = c2.b1 * y1a - c2.a1 * ya + a2;
                a2 = c2.b2 * y1a - c2.a2 * ya;
                let yb = c2.b0 * y1b + b1;
                b1 = c2.b1 * y1b - c2.a1 * yb + b2;
                b2 = c2.b2 * y1b - c2.a2 * yb;
                self.stage2[0].z1 = a1;
                self.stage2[0].z2 = a2;
                self.stage2[1].z1 = b1;
                self.stage2[1].z2 = b2;
                let mut e = 0.0;
                e += ya * ya;
                e += yb * yb;
                energy = e;
            }
            sample_max = sample_max.max(x0.abs());
            sample_max = sample_max.max(x1.abs());
            let h0 = self.tp_hist[0].as_mut_ptr();
            let h1 = self.tp_hist[1].as_mut_ptr();
            // SAFETY: tp_pos is kept in 0..12 by new/reset and this function, so these indices fit 24.
            unsafe {
                *h0.add(pos) = x0;
                *h0.add(pos + 12) = x0;
                *h1.add(pos) = x1;
                *h1.add(pos + 12) = x1;
            }
            // Until the filter holds 12 real samples, the zeros before a signal already running
            // (insert, RESET) would read as a step and overshoot by up to 1 dB: use the sample peak.
            if fill < 11 {
                tp_max = tp_max.max(x0.abs());
                tp_max = tp_max.max(x1.abs());
            } else {
                #[cfg(target_arch = "aarch64")]
                {
                    // SAFETY: pos + 1..pos + 13 is 12 taps inside tp_hist; TP_FIR has 48 doubles; lane indices 0/1 are valid.
                    unsafe {
                        use std::arch::aarch64::*;
                        // tp_pos < 12, so the shifted offset is zero; it keeps all coefficient loads on one base.
                        let fir = (TP_FIR.as_ptr() as *const f64).add(pos >> 63);
                        let mut p0 = h0.add(pos + 1);
                        let mut p1 = h1.add(pos + 1);
                        let mut a01 = vdupq_n_f64(0.0);
                        let mut a23 = vdupq_n_f64(0.0);
                        let mut b01 = vdupq_n_f64(0.0);
                        let mut b23 = vdupq_n_f64(0.0);
                        for k in 0..12 {
                            let c01 = vld1q_f64(fir.add(k * 4));
                            let c23 = vld1q_f64(fir.add(k * 4 + 2));
                            let v0 = vdupq_n_f64(*p0);
                            let v1 = vdupq_n_f64(*p1);
                            p0 = p0.add(1);
                            p1 = p1.add(1);
                            a01 = vaddq_f64(a01, vmulq_f64(c01, v0));
                            a23 = vaddq_f64(a23, vmulq_f64(c23, v0));
                            b01 = vaddq_f64(b01, vmulq_f64(c01, v1));
                            b23 = vaddq_f64(b23, vmulq_f64(c23, v1));
                        }
                        tp_max = tp_max.max(vgetq_lane_f64::<0>(a01).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<1>(a01).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<0>(a23).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<1>(a23).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<0>(b01).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<1>(b01).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<0>(b23).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<1>(b23).abs());
                    }
                }
                #[cfg(not(target_arch = "aarch64"))]
                {
                    // SAFETY: pos + 1..pos + 13 is 12 taps inside tp_hist.
                    let (t0, t1) = unsafe { (h0.add(pos + 1), h1.add(pos + 1)) };
                    let mut acc0 = [0.0f64; 4];
                    let mut acc1 = [0.0f64; 4];
                    for k in 0..12 {
                        let f = TP_FIR[k];
                        // SAFETY: k is below 12 and each tap buffer holds 12 entries.
                        let (a, b) = unsafe { (*t0.add(k), *t1.add(k)) };
                        for p in 0..4 {
                            acc0[p] += f[p] * a;
                            acc1[p] += f[p] * b;
                        }
                    }
                    for p in 0..4 { tp_max = tp_max.max(acc0[p].abs()); }
                    for p in 0..4 { tp_max = tp_max.max(acc1[p].abs()); }
                }
            }
        } else {
            let mut s1 = self.stage1[0];
            let mut s2 = self.stage2[0];
            let y = s2.run(s1.run(x0));
            self.stage1[0].z1 = s1.z1;
            self.stage1[0].z2 = s1.z2;
            self.stage2[0].z1 = s2.z1;
            self.stage2[0].z2 = s2.z2;
            let mut e = 0.0;
            e += y * y;
            energy = e;
            sample_max = sample_max.max(x0.abs());
            let h0 = self.tp_hist[0].as_mut_ptr();
            // SAFETY: tp_pos is kept in 0..12 by new/reset and this function, so these indices fit 24.
            unsafe {
                *h0.add(pos) = x0;
                *h0.add(pos + 12) = x0;
            }
            if fill < 11 {
                tp_max = tp_max.max(x0.abs());
            } else {
                #[cfg(target_arch = "aarch64")]
                {
                    // SAFETY: pos + 1..pos + 13 is 12 taps inside tp_hist; TP_FIR has 48 doubles; lane indices 0/1 are valid.
                    unsafe {
                        use std::arch::aarch64::*;
                        // tp_pos < 12, so the shifted offset is zero; it keeps all coefficient loads on one base.
                        let fir = (TP_FIR.as_ptr() as *const f64).add(pos >> 63);
                        let mut p0 = h0.add(pos + 1);
                        let mut c01 = vdupq_n_f64(0.0);
                        let mut c23 = vdupq_n_f64(0.0);
                        for k in 0..12 {
                            let f01 = vld1q_f64(fir.add(k * 4));
                            let f23 = vld1q_f64(fir.add(k * 4 + 2));
                            let a = vdupq_n_f64(*p0);
                            p0 = p0.add(1);
                            c01 = vaddq_f64(c01, vmulq_f64(f01, a));
                            c23 = vaddq_f64(c23, vmulq_f64(f23, a));
                        }
                        tp_max = tp_max.max(vgetq_lane_f64::<0>(c01).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<1>(c01).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<0>(c23).abs());
                        tp_max = tp_max.max(vgetq_lane_f64::<1>(c23).abs());
                    }
                }
                #[cfg(not(target_arch = "aarch64"))]
                {
                    // SAFETY: pos + 1..pos + 13 is 12 taps inside tp_hist.
                    let t0 = unsafe { h0.add(pos + 1) };
                    let mut acc = [0.0f64; 4];
                    for k in 0..12 {
                        let f = TP_FIR[k];
                        // SAFETY: k is below 12 and the tap buffer holds 12 entries.
                        let a = unsafe { *t0.add(k) };
                        for p in 0..4 { acc[p] += f[p] * a; }
                    }
                    for p in 0..4 { tp_max = tp_max.max(acc[p].abs()); }
                }
            }
        }
        if fill < 11 { self.tp_fill = fill + 1; }
        self.tp_pos = if pos == 11 { 0 } else { pos + 1 };
        self.tp_max = tp_max;
        self.sample_max = sample_max;
        self.sub_energy += energy;
        self.samples += 1;
        if self.samples as f64 >= self.edge - 1.0e-9 {
            let n = (self.samples - self.sub_start) as u32;
            self.sub_start = self.samples;
            let e = std::mem::take(&mut self.sub_energy);
            push_slow(self, e, n);
            self.edge = (self.n_sub + 1) as f64 * self.sr / 1000.0;
        }
    }

    pub fn process_interleaved(&mut self, samples: &[f32], channels: usize) {
        if channels == 0 { return; }
        for frame in samples.chunks_exact(channels) {
            self.process(frame[0], if channels > 1 { frame[1] } else { 0.0 }, channels > 1);
        }
    }

    fn push(&mut self, e: f64, n: u32) {
        let index = self.n_sub as usize % RING;
        self.ring_e[index] = e;
        self.ring_n[index] = n;
        for w in 0..3 {
            self.win_e[w] += e;
            self.win_n[w] += n as u64;
            if self.n_sub as usize >= self.win[w] {
                let old = (self.n_sub as usize - self.win[w]) % RING;
                self.win_e[w] = (self.win_e[w] - self.ring_e[old]).max(0.0);
                self.win_n[w] -= self.ring_n[old] as u64;
            }
        }
        self.n_sub += 1;
        self.cached.set(None);
        let every_100 = self.n_sub % 100 == 0;
        if self.n_sub >= 400 {
            // db() is monotone in z, so the log10 only runs when z beats the z that produced max_m;
            // the 100 ms histogram add reuses the same z and db(z).
            let z = self.win_e[0] / self.win_n[0].max(1) as f64;
            if z > self.max_m_z || every_100 {
                let ld = db(z);
                if z > self.max_m_z {
                    self.max_m = self.max_m.max(ld);
                    self.max_m_z = z;
                }
                if every_100 {
                    self.integrated_hist.add(ld, z);
                    self.integrated = self.integrated_hist.integrated().unwrap_or(FLOOR as f64);
                }
            }
        }
        if self.n_sub >= 3000 {
            let z = self.win_e[1] / self.win_n[1].max(1) as f64;
            if z > self.max_s_z || every_100 {
                let ld = db(z);
                if z > self.max_s_z {
                    self.max_s = self.max_s.max(ld);
                    self.max_s_z = z;
                }
                if every_100 {
                    self.range_hist.add(ld, z);
                    self.range = self.range_hist.range().unwrap_or(0.0);
                }
            }
        }
    }

    fn window_db(&self, w: usize) -> f64 {
        db(self.win_e[w] / self.win_n[w].max(1) as f64)
    }

    pub fn readings(&self) -> Readings {
        // tp_max/sample_max are running maxima: they change only when a new peak arrives, so the
        // two log10 are cached on their exact bits and every reading stays fresh.
        let key = (self.tp_max.to_bits(), self.sample_max.to_bits());
        let (kt, ks, c_tp, c_sp) = self.peak_cache.get();
        let (tp, sp) = if kt == key.0 && ks == key.1 {
            (c_tp, c_sp)
        } else {
            let t = if self.tp_max > 1.0e-9 { 20.0 * self.tp_max.log10() } else { FLOOR as f64 };
            let p = if self.sample_max > 1.0e-9 { (20.0 * self.sample_max.log10()) as f32 } else { FLOOR };
            self.peak_cache.set((key.0, key.1, t as f32, p));
            (t as f32, p)
        };
        let mut r = match self.cached.get() {
            Some(r) => r,
            None => {
                let heard = self.n_sub > 0;
                let r = Readings {
                    momentary: if heard { self.window_db(0) as f32 } else { FLOOR },
                    short_term: if heard { self.window_db(1) as f32 } else { FLOOR },
                    sliding: if heard { self.window_db(2) as f32 } else { FLOOR },
                    integrated: self.integrated as f32,
                    range: self.range as f32,
                    true_peak: tp,
                    max_momentary: self.max_m as f32,
                    max_short_term: self.max_s as f32,
                    range_stable: (self.n_sub >= 60_000) as i32,
                    elapsed: (self.n_sub as f32) / 1000.0,
                    sample_peak: sp,
                };
                self.cached.set(Some(r));
                r
            }
        };
        r.true_peak = tp;
        r.sample_peak = sp;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    fn tone(l: &mut Loudness, seconds: f64, dbfs: f64) {
        tone_at(l, seconds, dbfs, 1000.0, 0.0);
    }

    fn tone_at(l: &mut Loudness, seconds: f64, dbfs: f64, hz: f64, phase_deg: f64) {
        let amp = 10f64.powf(dbfs / 20.0);
        let n = (seconds * l.sample_rate()).round() as usize;
        let p = phase_deg.to_radians();
        for i in 0..n {
            let v = (amp * (std::f64::consts::TAU * hz * i as f64 / l.sample_rate() + p).sin()) as f32;
            l.process(v, v, true);
        }
    }

    fn silence(l: &mut Loudness, seconds: f64) {
        for _ in 0..(seconds * l.sample_rate()).round() as usize { l.process(0.0, 0.0, true); }
    }

    fn near(value: f32, expect: f64, tol: f64, what: &str) {
        assert!((value as f64 - expect).abs() <= tol, "{what}: {value} vs {expect} +/- {tol}");
    }

    #[test]
    fn k_weighting_at_other_rates_matches_the_48k_table_where_both_exist() {
        let (f0, g, q) = (1681.974450955533_f64, 3.999843853973347_f64, 0.7071752369554196_f64);
        let k = (std::f64::consts::PI * f0 / SR).tan();
        let vh = 10f64.powf(g / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let b0 = (vh + vb * k / q + k * k) / a0;
        let a1 = 2.0 * (k * k - 1.0) / a0;
        let (table1, _) = k_weighting(SR);
        assert!((b0 - table1[0]).abs() < 1.0e-6 && (a1 - table1[3]).abs() < 1.0e-6);
    }

    #[test]
    fn ebu_3341_case_1_to_2_calibration_tone() {
        let mut l = Loudness::new(SR);
        tone(&mut l, 20.0, -23.0);
        let r = l.readings();
        near(r.momentary, -23.0, 0.1, "M"); near(r.short_term, -23.0, 0.1, "S"); near(r.integrated, -23.0, 0.1, "I");
        let mut l = Loudness::new(SR);
        tone(&mut l, 20.0, -33.0);
        near(l.readings().integrated, -33.0, 0.1, "I at -33");
    }

    #[test]
    fn ebu_3341_case_3_and_4_the_relative_gate() {
        let mut l = Loudness::new(SR);
        tone(&mut l, 10.0, -36.0); tone(&mut l, 60.0, -23.0); tone(&mut l, 10.0, -36.0);
        near(l.readings().integrated, -23.0, 0.1, "case 3");
        let mut l = Loudness::new(SR);
        tone(&mut l, 20.0, -26.0); tone(&mut l, 20.1, -20.0); tone(&mut l, 20.0, -26.0);
        near(l.readings().integrated, -23.0, 0.1, "case 4");
    }

    #[test]
    fn ebu_3341_case_9_short_term_of_alternating_tones() {
        let mut l = Loudness::new(SR);
        for _ in 0..5 { tone(&mut l, 1.34, -20.0); tone(&mut l, 1.66, -30.0); }
        near(l.readings().short_term, -23.0, 0.1, "S");
    }

    #[test]
    fn ebu_3341_case_12_momentary_of_alternating_tones() {
        let mut l = Loudness::new(SR);
        for _ in 0..25 { tone(&mut l, 0.18, -20.0); tone(&mut l, 0.22, -30.0); }
        near(l.readings().momentary, -23.0, 0.1, "M");
    }

    #[test]
    fn ebu_3341_case_10_and_13_the_maximum_over_bursts() {
        for i in 0..20 {
            let mut l = Loudness::new(SR);
            silence(&mut l, i as f64 * 0.02);
            tone(&mut l, 0.4, -23.0);
            silence(&mut l, 1.0);
            near(l.readings().max_momentary, -23.0, 0.1, "max M");
        }
        for i in [0usize, 7, 19] {
            let mut l = Loudness::new(SR);
            silence(&mut l, i as f64 * 0.15);
            tone(&mut l, 3.0, -23.0);
            silence(&mut l, 1.0);
            near(l.readings().max_short_term, -23.0, 0.1, "max S");
        }
    }

    #[test]
    fn ebu_3342_loudness_range_cases_1_to_4() {
        let run = |levels: &[f64]| -> f32 {
            let mut l = Loudness::new(SR);
            for lv in levels { tone(&mut l, 20.0, *lv); }
            l.readings().range
        };
        near(run(&[-20.0, -30.0]), 10.0, 1.0, "case 1");
        near(run(&[-20.0, -15.0]), 5.0, 1.0, "case 2");
        near(run(&[-40.0, -20.0]), 20.0, 1.0, "case 3");
        near(run(&[-50.0, -35.0, -20.0, -35.0, -50.0]), 15.0, 1.0, "case 4");
    }

    #[test]
    fn true_peak_matches_ebu_3341_cases_15_to_19() {
        let tp = |hz_div: f64, amp_db: f64, phase: f64| -> f32 {
            let mut l = Loudness::new(SR);
            let amp = 10f64.powf(amp_db / 20.0);
            let n = (0.2 * SR) as usize;
            let fade = (0.01 * SR) as usize;
            for i in 0..n {
                let edge = i.min(n - 1 - i);
                let w = if edge < fade { 0.5 - 0.5 * (std::f64::consts::PI * edge as f64 / fade as f64).cos() } else { 1.0 };
                let v = (w * amp * (std::f64::consts::TAU * i as f64 / hz_div + phase.to_radians()).sin()) as f32;
                l.process(v, v, true);
            }
            l.readings().true_peak
        };
        let within = |v: f32, expect: f64, what: &str| assert!(v as f64 >= expect - 0.4 && v as f64 <= expect + 0.2, "{what}: {v} vs {expect}");
        within(tp(4.0, -6.0206, 0.0), -6.0, "case 15");
        within(tp(4.0, -6.0206, 45.0), -6.0, "case 16");
        within(tp(6.0, -6.0206, 60.0), -6.0, "case 17");
        within(tp(8.0, -6.0206, 67.5), -6.0, "case 18");
        within(tp(4.0, 20.0 * 1.41f64.log10(), 45.0), 3.0, "case 19");
    }

    #[test]
    fn reset_during_a_tone_does_not_raise_the_true_peak() {
        // Seen in Pro Tools: RESET on a steady -20 dBFS tone read up to -19.0 dBTP.
        let mut l = Loudness::new(SR);
        let v = |i: usize| (0.1 * (std::f64::consts::TAU * 1000.0 * i as f64 / SR).sin()) as f32;
        for i in 0..24_012 { l.process(v(i), v(i), true); }
        l.reset(); // sample 24_012 is the crest of the wave
        for i in 24_012..48_000 { l.process(v(i), v(i), true); }
        let tp = l.readings().true_peak;
        assert!((tp + 20.0).abs() < 0.1, "true peak after reset {tp}");
    }

    #[test]
    fn the_sliding_window_follows_its_length() {
        let mut l = Loudness::new(SR);
        l.set_window(10.0);
        tone(&mut l, 10.0, -30.0); tone(&mut l, 5.0, -20.0);
        let r = l.readings();
        let expect = 10.0 * ((10f64.powf(-2.0) + 10f64.powf(-3.0)) / 2.0).log10();
        near(r.sliding, expect, 0.15, "10 s window");
        l.set_window(2.0);
        near(l.readings().sliding, -20.0, 0.1, "2 s window");
    }

    #[test]
    fn other_sample_rates_read_the_same_level() {
        for sr in [44_100.0, 88_200.0, 96_000.0] {
            let mut l = Loudness::new(sr);
            tone(&mut l, 12.0, -23.0);
            near(l.readings().integrated, -23.0, 0.15, &format!("I at {sr}"));
        }
    }

    #[test]
    fn mono_is_a_single_channel_and_reset_clears() {
        let mut l = Loudness::new(SR);
        let amp = 10f32.powf(-23.0 / 20.0);
        for i in 0..(SR as usize * 6) { l.process(amp * (std::f32::consts::TAU * 1000.0 * i as f32 / SR as f32).sin(), 0.0, false); }
        near(l.readings().short_term, -26.0, 0.15, "mono reads 3 dB under dual mono");
        l.reset();
        let r = l.readings();
        assert!(r.integrated <= FLOOR && r.true_peak <= FLOOR && r.elapsed == 0.0);
    }
}
