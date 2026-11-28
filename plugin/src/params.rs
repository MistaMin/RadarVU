//! The host-facing parameter table, with the identity and value space of RadarVU 1.x so its
//! sessions and automation keep working:
//!
//! - order and string ids as 1.x (AAX addresses parameters by the string id);
//! - in CLAP, VST3 and Audio Unit the id is 1.x's hash of the string id (CLAP all 32 bits, VST3 and
//!   Audio Unit the low 31), read from the 1.1.0 bundles with `openplugin-port scan`
//!   (qa/2026-11-28-rust-port/scan);
//! - 1.x showed hosts 0..1 travel for the two level parameters in every format, and in CLAP also for
//!   the choices, so those are shown normalized there. The plug-in itself keeps plain units.

use openplugin::prelude::*;

pub const COUNT: usize = 8;

/// Positions in [`PARAMS`].
pub mod idx {
    pub const METER: usize = 0;
    pub const REFERENCE: usize = 1;
    pub const TARGET: usize = 2;
    pub const CEILING: usize = 3;
    pub const WINDOW: usize = 4;
    pub const MODE: usize = 5;
    pub const RESOLUTION: usize = 6;
    pub const SKIN: usize = 7;
}

/// What the choice positions stand for.
pub const REFERENCES: [f32; 3] = [-20.0, -18.0, -14.0];
pub const WINDOWS: [f32; 5] = [5.0, 10.0, 15.0, 20.0, 30.0];
pub const HISTORY_POINTS: [usize; 4] = [180, 360, 720, 1440];

/// 1.x's hash of a parameter's string id: h = 31 h + c over the characters.
pub const fn host_hash(id: &str) -> u32 {
    let b = id.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        h = h.wrapping_mul(31).wrapping_add(b[i] as u32);
        i += 1;
    }
    h
}

fn lufs_text(v: f32) -> String {
    format!("{v:.1} LUFS")
}

fn dbtp_text(v: f32) -> String {
    format!("{v:.1} dBTP")
}

/// A typed level: a minus sign or the typographic one, the unit ignored if it is typed.
pub fn level_parse(text: &str) -> Option<f32> {
    let t: String = text.replace('\u{2212}', "-").chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+')).collect();
    t.parse().ok()
}

const fn pinned(p: ParamInfo, space: HostSpace) -> ParamInfo {
    let hash = host_hash(p.id);
    p.with_normalized_in(space).with_clap_id(hash).with_vst3_id(hash & 0x7fff_ffff).with_au_id(hash & 0x7fff_ffff)
}

const fn choice(id: &'static str, name: &'static str, choices: &'static [&'static str], default: f32) -> ParamInfo {
    pinned(ParamInfo::new(id, name, 0.0, (choices.len() - 1) as f32, default, Unit::Choice).with_choices(choices), HostSpace::CLAP)
}

/// A level in steps of 0.1, as 1.x.
const fn level(id: &'static str, name: &'static str, min: f32, max: f32, default: f32, steps: u32, text: fn(f32) -> String) -> ParamInfo {
    pinned(
        ParamInfo::new(id, name, min, max, default, Unit::None).with_steps(steps).with_text(text, level_parse),
        HostSpace::CLAP.union(HostSpace::SHELLS),
    )
}

pub static PARAMS: [ParamInfo; COUNT] = [
    choice("meter", "Meter type", &["VU", "RMS", "K-12", "K-14", "K-20", "DIN", "Nordic", "BBC", "EBU", "Loudness"], 0.0),
    choice("reference", "Reference level", &["-20 dBFS", "-18 dBFS", "-14 dBFS"], 1.0),
    level("target", "Target level", -40.0, -6.0, -14.0, 341, lufs_text),
    level("ceiling", "True-peak ceiling", -6.0, 0.0, -1.0, 61, dbtp_text),
    choice("window", "Sweep window", &["5 s", "10 s", "15 s", "20 s", "30 s"], 1.0),
    choice("mode", "Display mode", &["Radar", "Spectrum"], 0.0),
    choice("resolution", "Radar resolution", &["180 points", "360 points", "720 points", "1440 points"], 2.0),
    choice("skin", "Colour skin", &["Stock Dark", "Retro Console", "Ivory Terminal", "Matrix", "Modern Console", "Studio Amber"], 0.0),
];

pub fn defaults() -> [f32; COUNT] {
    std::array::from_fn(|i| PARAMS[i].default)
}

pub fn index_of(id: &str) -> Option<usize> {
    PARAMS.iter().position(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ids the 1.1.0 bundles report (qa/2026-11-28-rust-port/scan): VST3 and Audio Unit masked, CLAP in full.
    #[test]
    fn ids_are_those_of_1_1_0() {
        let scanned: [(u32, u32); COUNT] = [
            (103_787_401, 103_787_401),
            (1_222_328_139, 3_369_811_787),
            (1_266_577_809, 3_414_061_457),
            (660_387_005, 660_387_005),
            (1_359_731_696, 3_507_215_344),
            (3_357_091, 3_357_091),
            (547_453_100, 2_694_936_748),
            (3_532_157, 3_532_157),
        ];
        for (p, (shell, clap)) in PARAMS.iter().zip(scanned) {
            assert_eq!(host_hash(p.id) & 0x7fff_ffff, shell, "{}", p.id);
            assert_eq!(host_hash(p.id), clap, "{}", p.id);
        }
        assert_eq!(openplugin::core::identity::check_pins(&crate::RadarVu::default()), []);
    }

    /// Hosts saw 0..1 for the levels in 1.x, with these defaults (the scan's `default_normalized`).
    #[test]
    fn host_values_are_those_of_1_1_0() {
        let both = HostSpace::CLAP.union(HostSpace::SHELLS);
        assert!((PARAMS[idx::TARGET].to_host(both, -14.0) - 0.764_705_9).abs() < 1e-6);
        assert!((PARAMS[idx::CEILING].to_host(both, -1.0) - 0.833_333_3).abs() < 1e-6);
        assert!((PARAMS[idx::WINDOW].to_host(HostSpace::CLAP, 1.0) - 0.25).abs() < 1e-6);
        assert_eq!(PARAMS[idx::WINDOW].to_host(HostSpace::SHELLS, 1.0), 1.0, "Audio Unit choices were positions");
    }

    #[test]
    fn level_text_reads_what_it_prints_and_a_typographic_minus() {
        let p = &PARAMS[idx::TARGET];
        assert_eq!(p.format(-20.5), "-20.5 LUFS");
        assert_eq!(p.parse("-20.5 LUFS"), Some(p.clamp(-20.5)));
        assert_eq!(p.parse("\u{2212}20.5 LUFS"), Some(p.clamp(-20.5)));
        assert_eq!(p.parse("-90"), Some(-40.0));
        assert_eq!(p.parse("LUFS"), None);
        assert_eq!(PARAMS[idx::CEILING].format(-0.1), "-0.1 dBTP");
    }
}
