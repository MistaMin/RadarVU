//! Plugin state: the document RadarVU 1.x saved, which this version writes too, so a project moves
//! between the versions in either direction.
//!
//! `VC2!`, the length of the text as 32 bits, the text and a zero byte. The text is XML:
//! `<RadarVU><PARAM id=".." value=".."/>...</RadarVU>`. A choice stores its position in `value`. The
//! target and the ceiling store the level in `real`; their `value` is the nearest position in the
//! fixed lists of 1.0.0, for that version. Documents of 1.0.0 have `<P id=".." index=".."/>` and no
//! resolution or skin: those open with their defaults.

use crate::params::{defaults, idx, index_of, COUNT, PARAMS};
use openplugin::core::foreign_state::xml;

const MAGIC: &[u8; 4] = b"VC2!";
/// The values the fixed lists of 1.0.0 offered.
const LEGACY_TARGETS: [f32; 4] = [-23.0, -18.0, -16.0, -14.0];
const LEGACY_CEILINGS: [f32; 3] = [-1.0, -2.0, -3.0];

fn legacy(index: usize) -> Option<&'static [f32]> {
    match index {
        idx::TARGET => Some(&LEGACY_TARGETS),
        idx::CEILING => Some(&LEGACY_CEILINGS),
        _ => None,
    }
}

fn nearest(table: &[f32], value: f32) -> usize {
    (0..table.len()).min_by(|a, b| (table[*a] - value).abs().total_cmp(&(table[*b] - value).abs())).unwrap_or(0)
}

pub fn encode(values: &[f32; COUNT]) -> Vec<u8> {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?> <RadarVU>");
    for (i, (p, v)) in PARAMS.iter().zip(values).enumerate() {
        match legacy(i) {
            Some(table) => text.push_str(&format!("<PARAM id=\"{}\" real=\"{}\" value=\"{}\"/>", p.id, v, nearest(table, *v))),
            None => text.push_str(&format!("<PARAM id=\"{}\" value=\"{}\"/>", p.id, *v as i32)),
        }
    }
    text.push_str("</RadarVU>");
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    out
}

/// Every value, or `None` when the bytes are not a RadarVU document or it is damaged (nothing is
/// applied then).
pub fn decode(data: &[u8]) -> Option<[f32; COUNT]> {
    let body = data.strip_prefix(MAGIC)?;
    let (len, rest) = body.split_first_chunk::<4>()?;
    let text = rest.get(..u32::from_le_bytes(*len) as usize)?;
    let end = text.iter().rposition(|b| *b == b'>')?;
    let root = xml::parse(&text[..=end]).ok()?;
    if root.name != "RadarVU" {
        return None;
    }
    let mut values = defaults();
    for (tag, number) in [("PARAM", "value"), ("P", "index")] {
        for e in root.children_named(tag) {
            let Some(i) = e.attr("id").and_then(index_of) else { continue };
            let stored = e.attr(number)?.trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
            let value = match (legacy(i), e.attr("real")) {
                (Some(_), Some(real)) => real.trim().parse::<f32>().ok().filter(|v| v.is_finite())?,
                (Some(table), None) => table[(stored.max(0.0) as usize).min(table.len() - 1)],
                (None, _) => stored,
            };
            values[i] = PARAMS[i].clamp(value);
        }
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../qa/2026-11-28-rust-port/capture");

    fn blob(name: &str) -> Vec<u8> {
        std::fs::read(format!("{CAPTURE}/{name}")).expect("captured 1.1.0 state")
    }

    #[test]
    fn own_state_round_trips_byte_for_byte() {
        let mut v = defaults();
        v[idx::METER] = 9.0;
        v[idx::TARGET] = PARAMS[idx::TARGET].clamp(-20.5);
        v[idx::CEILING] = PARAMS[idx::CEILING].clamp(-0.1);
        v[idx::SKIN] = 4.0;
        let bytes = encode(&v);
        assert_eq!(decode(&bytes), Some(v));
        assert_eq!(encode(&decode(&bytes).unwrap()), bytes);
        assert_eq!(decode(b"junk"), None);
        assert_eq!(decode(&bytes[..bytes.len() / 2]), None, "a cut document changes nothing");
    }

    /// Every state captured from 1.1.0 (CLAP and the VST3 component) loads with the values the
    /// capture read back from the plug-in.
    #[test]
    fn states_of_1_1_0_load() {
        // capture --set: meter 9, target and ceiling at their minimum, window 4, resolution 3, skin 5
        let set = [9.0, 1.0, -40.0, -6.0, 4.0, 0.0, 3.0, 5.0];
        assert_eq!(decode(&blob("radarvu.clap.blobs/000-default.clap-state.bin")), Some(defaults()));
        assert_eq!(decode(&blob("radarvu.clap.blobs/001-set.clap-state.bin")), Some(set));
        assert_eq!(decode(&blob("radarvu.vst3.blobs/000-default.vst3-component.bin")), Some(defaults()));
        assert_eq!(decode(&blob("radarvu.vst3.blobs/001-set.vst3-component.bin")), Some(set));
    }

    /// What this version writes is what 1.1.0 wrote for the same settings, but for the spelling of
    /// a whole level ("-40" here, "-40.0" there).
    #[test]
    fn the_document_is_the_one_1_1_0_wrote() {
        let old = blob("radarvu.clap.blobs/001-set.clap-state.bin");
        let new = encode(&decode(&old).unwrap());
        let text = |b: &[u8]| String::from_utf8_lossy(&b[8..]).replace(".0\"", "\"");
        assert_eq!(text(&new), text(&old));
    }

    #[test]
    fn a_document_of_1_0_0_opens_with_its_list_values_and_the_later_defaults() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?> <RadarVU><P id="meter" index="9"/><P id="reference" index="2"/><P id="target" index="0"/><P id="ceiling" index="2"/><P id="window" index="3"/><P id="mode" index="1"/></RadarVU>"#;
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        bytes.push(0);
        assert_eq!(decode(&bytes), Some([9.0, 2.0, -23.0, -3.0, 3.0, 1.0, 2.0, 0.0]));
        // a value that is not a number refuses the document
        let bad = xml.replace("index=\"9\"", "index=\"x\"");
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&(bad.len() as u32).to_le_bytes());
        bytes.extend_from_slice(bad.as_bytes());
        assert_eq!(decode(&bytes), None);
    }
}
