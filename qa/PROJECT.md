# RadarVU — project profile

RadarVU 2.0.0 is Rust on OpenPluginSDK (branch `rust-port`). Versions up to 1.1.0 were JUCE; their profile is in the history of this file.

| Path | What |
|---|---|
| `dsp/` | the meter engine and the face's drawing (`radarvu_dsp`) |
| `plugin/` | the plug-in on OpenPluginSDK (`radarvu`): parameters, state, the editor, the tests |
| `scripts/sdk_env.sh` | finds the OpenPluginSDK checkout and points cargo at it (`OPENPLUGIN_SDK` overrides) |
| `scripts/cargo_sdk` | `cargo` with the SDK patched in; the OpenPluginSDK test runner and edit hook use it |

## Repeatable commands

```sh
. scripts/sdk_env.sh
cargo test --release --manifest-path dsp/Cargo.toml          # 60 tests: calibration, ballistics, radar
cargo test --release --manifest-path plugin/Cargo.toml       # conformance kit, features, host behaviour
python3 "<DSP Engineering Tool>/scripts/run_tests.py" --tier full --dir plugin   # lint, clippy, tests, soak, fuzz, bench
cargo run --release --manifest-path plugin/Cargo.toml --example frames           # editor frame times
cargo run --release --manifest-path plugin/Cargo.toml --bin radarvu-preview -- out.ppm scale=2 skin=3 mode=1
VST3_SDK=<vst3sdk> AU_SDK=<AudioUnitSDK> installer/build_macos.sh               # universal bundles in build/release-macos/bundles
installer/build_pkg.sh                                                          # sign, PACE, notarise, .pkg (needs the owner)
```

## Formats

macOS: VST3, AU, CLAP, LV2, AAX (when `../aax-sdk-2-8-1` is present). Windows x64 and Linux x86_64: VST3, CLAP, LV2, built by `.github/workflows/windows-linux.yml`. No Standalone.

## Identity (never changes)

CLAP `com.opengrid.radarvu`; VST3 class IDs `ABCDEF019182FAEB4F70477252645655` / `ABCDEF011234ABCD4F70477252645655`; Audio Unit `aufx` / `RdVU` / `OpGr`; AAX `OpGr` / `RdVU` / `jcbb` (mono) / `jccc` (stereo); LV2 `urn:opengrid:radarvu`. Parameter IDs: the string IDs in AAX, their 1.x hash in CLAP (32 bits), VST3 and Audio Unit (31 bits); `plugin/src/params.rs`. State: 1.x's document, `plugin/src/state.rs`.

## Scope documents

- `dsp/src/loudness.rs` is the ArcVu-verified BS.1770-5 / EBU 3341 / 3342 engine; do not weaken its gating or windows without rerunning the calibration tests.
- Port ledger: `qa/2026-11-28-rust-port/ledger.md`.

## Known constraints

- The GoodLookin DRI rasteriser tests every segment of a shape at every pixel of its box. Curves are drawn in short runs, the radar fill is one image, and the still parts of the face are a cached layer; measure with the `frames` example after any drawing change.
- RESET from the editor takes effect at the next audio block.
- Every host parameter has a header chip or a list (see the user manual); the unit (LU/LUFS) is not exposed (follow-up).
