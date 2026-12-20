# RadarVU — plugin QA report (2026-12-20)

Build under test: merged `main` commit `ac6a031f51a8d4814a18c00a3a24a956ec9882fa` (PR #1, tree `eb42dd511cf1cc3c00faecd5ccf4fd3023dc764d`, identical to reviewed `opt100x/integration` `747c05e`). QA was run on branch `qa/opt100x-2026-12-20` with no source edits. Full ledger: [`ledger.md`](ledger.md).

```text
Scope: 42 items, 38 verified, 4 unverified (Q5 CLAP shadowed by root-owned system copy; Q6 Pro Tools needs owner signing/admin; Q14 visible-window GPU measurement not requested; Q18 OpenGrid9 headless runtime dyld failure), 4 out of scope (Autogain, Delta, Standalone, oversampling control — prior owner/product decisions)
Builds: macOS universal (x86_64 + arm64, minos 11.0, OGBuildClass modern) VST3, AU, CLAP, LV2, AAX from commit ac6a031f51a8d4814a18c00a3a24a956ec9882fa (OpenPluginSDK 247999b, rustc 1.98.0 release, opt-level 3 / codegen-units 1 / thin LTO, ad-hoc signed); Windows x64 and Linux x86_64 CI builds from workflow run 50659903454 (artifacts RadarVU-windows-x64, RadarVU-linux-x86_64)
Checks: 0 FAIL, all executed checks PASS; 4 unverified/skipped (see table)
Exceptions: no new exceptions; existing port/QA exceptions carried forward with written reasons
Fixes made: none — QA found no defect, no source or test change needed
Not done / needs the user: CLAP-in-REAPER system-copy replacement (needs admin consent), Pro Tools AAX host run (needs PACE Eden/Developer ID signing + admin install), visible-window GPU/WindowServer measurement (owner request needed), LV2 host run (OpenGrid9 runtime broken)
```

## Checks

| Check | Status | Evidence |
|---|---|---|
| Bit-identical gate arm64: 926 golden + 104 screenshots + 8/8 coverage | **PASS** | `opt100x-evidence/baseline/gate.txt`; re-run on this checkout before merge; final tip logs in `opt100x-evidence/integration/gate-arm64.txt` |
| Bit-identical gate x86_64 (Rosetta): 926 golden + 104 screenshots + 8/8 coverage | **PASS** | `opt100x-evidence/integration/gate-x86_64.txt`; re-run on this checkout before merge (separate `golden-x86_64/`, `screenshots-x86_64/` because 60 golden files and 11 screenshots differ across arch) |
| Release tests — engine (`cargo test --release` dsp) | **PASS** | 60 passed, 0 failed (`cargo-test-dsp.txt`) — EBU Tech 3341/3342 loudness/LRA/true peak, VU IEC 60268-17, PPM fall times, rate/block invariance |
| Release tests — plug-in (`cargo test --release` plugin) | **PASS** | 33 passed, 0 failed, 2 ignored (`cargo-test-plugin.txt`) — 10 lib incl. new typeset cold/warm identity test, 1 conformance, 18 features, 4 host behaviour |
| Quick tier conformance (`cargo test --test conformance`) | **PASS** | 1 passed (`conformance-quick.txt`) |
| Plug-in clippy (`cargo clippy --all-targets -- -D warnings`) | **PASS** | exit 0 (`clippy-plugin.txt`) |
| Static GUI coverage (parameter ↔ editor binding) | **PASS** | `gui-coverage.txt`: `== regex: 8/8 parameters bound`; gate byte-compares `golden/params.txt` and `golden/gui/controls.txt` |
| Visual screenshot review — every page, skin, size, list | **PASS** | All 104 screenshots reviewed on contact sheets `screenshots-contact-1..5.png` (from `opt100x-evidence/screenshots`, pixel-identical to fresh build): radar/radar-nofill/spectrum/spec-nofft, six skins, 440×224/1100×560/2200×1120, open lists; no missing/clipped/overlapping text; every parameter control present |
| Performance benchmark — DSP, GUI frames, idle/animating CPU | **PASS** | `bench.txt`: DSP loudness 48k/512/st 1.1555 ms vs 2.2709 baseline (1.97x), loudness stage 2.19x, radar 2x 1.4127 ms (6.04x), spectrum 2x 4.1004 ms (2.98x), radar-nofill 2x 2.30x, spec-nofft 2x 2.70x; idle CPU radar 2.12% / spectrum 1.68%; animating radar 6.27% / spectrum 14.94% |
| REAPER VST3 scripted suite | **PASS** | `report-vst3.md`, `reaper-vst3-suite.txt`: loads 12 params, finite −3.5 dBFS, non-silent −14.9 dBFS, deterministic −240 dB, editor opens 1100×613, every parameter changes sound/shown, state survives save/reopen, editor reopens 5 cycles; `reaper-vst3-loaded.txt` confirms fresh `~/Library/Audio/Plug-Ins/VST3/RadarVU-opt100x.vst3` loaded |
| REAPER AU scripted suite | **PASS** | `report-au.md`, `reaper-au-suite.txt`: loads 11 params, all checks PASS; `reaper-au-loaded.txt` confirms fresh `~/Library/Audio/Plug-Ins/Components/RadarVU.component` loaded |
| `auval` (AU validator) | **PASS** | `auval.txt`: `AU VALIDATION SUCCEEDED`, Component Version 2.0.0 |
| AAX Validator | **PASS** | `aax-validate.log`, `aax/aaxval_summary.txt`: 6/6 PASS (describe_validation, parameters, parameter_traversal.random.fast, page_table.load, page_table.automation_list, load_unload); one known older-host warning |
| Windows x64 hosted build/tests/validators/installer | **PASS** | GitHub Actions run [50659903454](https://github.com/MistaMin/RadarVU/actions/runs/50659903454) job Windows x64 success; tests, CLAP/LV2/VST3 build, clap-validator, VST3 SDK validator, pluginval, installer; artifact `RadarVU-windows-x64` (`ci-run.json`, `ci-summary.txt`) |
| Linux x86_64 hosted build/tests/validators/archive | **PASS** | Same run job Linux x86_64 success; tests, build, clap-validator, VST3 SDK validator, pluginval, archive; artifact `RadarVU-linux-x86_64` |
| Bundle packaging metadata | **PASS** | `bundles.txt`, `build-macos.log`: all five formats universal x86_64+arm64, minos 11.0, `OGBuildClass modern`, `OGMinOS 11.0`, `CFBundleShortVersionString 2.0.0`; ad-hoc signed |
| Meter standards/ballistics | **PASS** | 60 dsp release tests cover BS.1770-5/EBU 3341/3342 (momentary/short-term/gating/LRA/true peak), VU IEC 60268-17, PPM DIN/Nordic/BBC/EBU fall times; golden bytes identical to baseline both arches |
| State/identity/1.x compatibility | **PASS** | Golden state/params/identity bytes identical; features tests; REAPER state save/reopen PASS for VST3 and AU |
| CLAP in REAPER | **SKIPPED** | Root-owned `/Library/Audio/Plug-Ins/CLAP/RadarVU.clap` shadows the fresh user bundle; `reaper-clap-loaded.txt` shows REAPER loaded the system copy; `sudo -n` needs a password. Fresh CLAP bundle built at `build/release-macos/bundles/RadarVU.clap`; hosted CI validates CLAP on Windows/Linux |
| Pro Tools AAX host | **SKIPPED** | Needs PACE Eden/Developer ID signing (`installer/build_pkg.sh`, owner credentials) and administrator install to `/Library/Application Support/Avid/Audio/Plug-Ins`; AAX Validator passes 6/6 |
| LV2 host (OpenGrid9 headless) | **SKIPPED** | OpenGrid9 headless exits code -6 at start: dyld cannot load `/Volumes/Developer/Dev Projects/OpenGrid9/build/libs/ctrl-interface/control_protocol/libardourcp.dylib` in its runtime, even after `og9_setup.py --force` (`og9-lv2-launch.txt`, `og9-lv2-error.txt`); no LV2 host in REAPER QA bridge |
| On-screen visible-window GPU / WindowServer CPU | **SKIPPED** | Hidden-window host preference; owner did not request visible measurement. In-process frame times and editor CPU measured instead (`bench.txt`) |
| Local pluginval / clap-validator | **SKIPPED** | Not installed on this Mac (no download without owner approval); both ran successfully in hosted Windows/Linux CI |
| Version 2.0.0 / release packaging (signing, notarization, installer) | **SKIPPED / out of scope for this QA** | QA tests the merged code build and bundles; release signing/notarization/installer is a separate owner release step (`qa/2026-11-29-radarvu-2.0.0/`) |

## Parameter trace (three legs)

- **Host list:** 8 RadarVU parameters (`params.rs`) confirmed in REAPER: VST3 reports 12 parameters (8 + Bypass×2 + Wet + Delta), AU reports 11 (8 + Bypass + Wet + Delta).
- **GUI:** every one of the 8 shows a control and changes pixels in the REAPER visual sweep (`visual=ok` for Meter type, Reference level, Target level, True-peak ceiling, Sweep window, Display mode, Radar resolution, Colour skin); all 104 screenshots reviewed. Bypass×2/Wet/Delta are host-shell controls (`visual=excused` with reason).
- **Audio:** RadarVU is a pass-through meter; the 8 display parameters are `audio=excused` with the recorded reason (`qa/2026-11-29-radarvu-2.0.0/exceptions.txt`), Delta `audio=ok`. All eight still traverse `set_param`, `setup_of` and the meter/paint path without changing audio output bit-for-bit (gates + tests).

## Exceptions

- Carried forward without change from `qa/2026-11-29-radarvu-2.0.0/exceptions.txt` and the port ledger: pass-through audio parameters excused in REAPER (`audio:` lines with reasons), wrapper controls `visual:` excused, strict hostile output/denormals off in soak/fuzz (meter passes input bit-for-bit; readings stay finite), VST3 Bypass id differs from 1.x (SDK shell owns it), halfway choice rounds up, Autogain/Delta out of scope.
- **New exceptions: none.** Known warning in AAX Validator (algorithm-context gaps between registered fields on older hosts) is unchanged and all 6 tests pass.

## Fixes made

None. QA on the merged commit found no failure and no source change was needed; the branch `qa/opt100x-2026-12-20` contains QA evidence only.

## Evidence layout

All files are under `qa/2026-12-20-opt100x/`: `ledger.md`, `report.md`, `source-revision.txt`, `build-macos.log`, `bundles.txt`, `ci-run.json`, `ci-summary.txt`, `cargo-test-dsp.txt`, `cargo-test-plugin.txt`, `conformance-quick.txt`, `clippy-plugin.txt`, `gui-coverage.txt`, `bench.txt`, `auval.txt`, `aax-validate.log`, `report-vst3.md`, `reaper-vst3-suite.txt`, `reaper-vst3-loaded.txt`, `report-au.md`, `reaper-au-suite.txt`, `reaper-au-loaded.txt`, `reaper-vst3/report.md`, `reaper-au/report.md`, `og9-lv2-error.txt`, `og9-lv2-launch.txt`, and the reviewed contact sheets `screenshots-contact-1..5.png`. Gitignored bulky host-render outputs remain on disk under `reaper-vst3/`, `reaper-au/`, and `aax/`; temporary user plug-in copies were removed after testing.

## Not done / needs the user

- Replace/inspect the root-owned `/Library/Audio/Plug-Ins/CLAP/RadarVU.clap` to run CLAP-in-REAPER against the fresh build, or accept the hosted CI CLAP validation as the CLAP host-validator coverage.
- Sign/install the AAX for a Pro Tools run (owner PACE/Developer ID credentials and admin password).
- Optional visible-window GPU/WindowServer measurement on the owner's display.
- Fix or update OpenGrid9's headless runtime to run the LV2 host suite.
