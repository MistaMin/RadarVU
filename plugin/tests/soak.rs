//! Soak and fuzz. Ignored in a plain `cargo test`; the commit tester runs them with `--ignored`.
//! OPENPLUGIN_SOAK_SEEDS sets the number of seeds (24 per commit, 200 for a release).
use openplugin::testing::{conformance, Options};
use radarvu::RadarVu;

openplugin::testing::install_allocator!();

fn seeds() -> u64 {
    std::env::var("OPENPLUGIN_SOAK_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(24)
}

#[test]
#[ignore]
fn soak_many_seeds() {
    for seed in 1..=seeds() {
        let report = conformance(RadarVu::default, Options { fuzz_sessions: 12, ..Options::default() }.with_seed(seed));
        assert!(report.passed(), "seed {seed}:\n{report}");
    }
}

/// Extra parameter fuzz. The kit's two strict output options stay off, and that is the product: a
/// meter passes its input on bit for bit, so NaN or a denormal at the input is what leaves it.
/// That the meter itself stays finite under such input is tested in tests/features.rs.
#[test]
#[ignore]
fn fuzz_strict() {
    conformance(RadarVu::default, Options { fuzz_sessions: 32, ..Options::default() }).assert_pass();
}
