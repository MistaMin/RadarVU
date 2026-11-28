//! The SDK's conformance kit: rates 22.05 to 384 kHz, hostile block sizes and input, parameter fuzz,
//! state round trips, and no allocation on the audio path. Debug builds run Options::quick().
use openplugin::testing::{conformance, Options};
use radarvu::RadarVu;

openplugin::testing::install_allocator!();

#[test]
fn radarvu_conforms() {
    let options = if cfg!(debug_assertions) { Options::quick() } else { Options::default() };
    conformance(RadarVu::default, options).assert_pass();
}
