# RadarVU optimize-100x QA ledger (2026-12-20)

Source of scope: the owner's request ("fullsend on all the new updates than run /pluginqa") after merging PR #1; the product profile `qa/PROJECT.md`; the 2.0.0 port ledger `qa/2026-11-28-rust-port/ledger.md` (P1–P20); the 2.0.0 release ledger `qa/2026-11-29-radarvu-2.0.0/ledger.md` (R1–R15); `docs/USER_MANUAL.md`; `plugin/src/params.rs`; and the optimize-100x scope ledger `opt100x-evidence/scope-ledger.md` (S1–S25).

Build under test: commit `ac6a031f51a8d4814a18c00a3a24a956ec9882fa` (PR #1 merge of `opt100x/integration` `747c05e`, tree `eb42dd511cf1cc3c00faecd5ccf4fd3023dc764d`, equal to the reviewed tree), OpenPluginSDK `/Volumes/Developer 2/Dependencies/OpenPluginSDK`, rustc 1.98.0, release profile opt-level 3 / codegen-units 1 / thin LTO. Universal macOS bundles built from this commit into `build/release-macos/bundles` (`bundles.txt`).

Summary: **42 items: 38 verified, 4 unverified (2 need owner/admin, 1 visible-window measurement not requested, 1 OpenGrid9 headless runtime dyld failure), 0 failed; 4 out of scope by prior owner/product decisions.** Exceptions: no new exceptions; existing port/QA exceptions carried forward with reasons below. No source fixes were needed during QA (no code changed).

| ID | Item | Source | Code | GUI | Test | Evidence | Status |
|---|---|---|---|---|---|---|---|
| S1 | Identity equals 1.1.0 (CLAP id, VST3 class ids, AU type/subtype/manufacturer, AAX codes, LV2 URI) | port P1; qa/PROJECT.md | plugin/src/lib.rs:24, plugin/src/lib.rs:243 | none: host identity | plugin/src/params.rs ids test; golden params.txt | `opt100x-evidence/golden/params.txt`; both-arch gates pass on this build | verified |
| S2 | Eight parameters, same ids, order, ranges, defaults and value text as 1.1.0 | port P2 | plugin/src/params.rs:75 | header chips | params tests; features.rs defaults_are_those_of_1_x | `opt100x-evidence/golden/params.txt`; REAPER VST3 12 / AU 11 host params (`report-vst3.md`, `report-au.md`) | verified |
| S3 | Audio passes through bit for bit, mono and stereo | port P6 | plugin/src/lib.rs:169 | none: no processing | features.rs the_audio_passes_bit_for_bit | 926 golden files byte-identical both arches; REAPER finite/non-silent/deterministic PASS | verified |
| S4 | Meter type: VU, RMS, K-12, K-14, K-20, DIN, Nordic, BBC, EBU, Loudness | params.rs | plugin/src/params.rs:76; dsp/src/ballistics.rs | chip 0, cycles | ballistics tests; features.rs every_chip | gate golden sig/* and gui/meter-*; REAPER visual ok for Meter type | verified |
| S5 | Reference level: -20 / -18 / -14 dBFS | params.rs | plugin/src/params.rs:28,77 | chip 1, cycles | features.rs every_chip | gate golden param/reference*; REAPER visual ok | verified |
| S6 | Target level, -40 to -6 LUFS, 0.1 steps, typed text and presets | params.rs | plugin/src/params.rs:78 | chip 2 list and text field | features.rs a_typed_level | gate golden param/target*; gui/list-target*; REAPER visual ok | verified |
| S7 | True-peak ceiling, -6 to 0 dBTP, presets and typed text | params.rs | plugin/src/params.rs:79 | chip 3 list and text field | features.rs a_typed_level; loudness true-peak cases | gate golden param/ceiling*; gui/list-ceiling*; REAPER visual ok | verified |
| S8 | Sweep window 5/10/15/20/30 s | params.rs | plugin/src/params.rs:80 | chip 4, cycles | features.rs every_chip; loudness sliding window | gate golden param/window*; REAPER visual ok | verified |
| S9 | Display mode radar or spectrum | params.rs | plugin/src/params.rs:81 | chips 8 and 9 | features.rs every_skin_and_page | gate golden gui/radar* and gui/spectrum*; REAPER visual ok | verified |
| S10 | Radar resolution 180/360/720/1440 points | params.rs | plugin/src/params.rs:82 | chip 10 list | features.rs every_chip | gate golden param/resolution*; gui/list-resolution*; REAPER visual ok | verified |
| S11 | Six colour skins | params.rs; dsp/src/skin.rs | plugin/src/params.rs:83 | chip 11 list | skin.rs readability test; features.rs every_skin_and_page | gate golden gui/*-skin0..5*; 104 screenshots pixel-identical; contact sheets reviewed (`screenshots-contact-1..5.png`); REAPER visual ok | verified |
| S12 | FILL and FFT switches, not parameters, survive a closed editor | editor.rs:39 | plugin/src/editor.rs:349 | chips 5 and 6 | features.rs fill_and_fft_outlive_the_editor_window | gate golden gui/radar-nofill*, spec-nofft*; REAPER visual ok | verified |
| S13 | RESET clears the measurement at the next audio block | port ledger; lib.rs:145 | plugin/src/lib.rs:170; editor.rs:331 | chip 7 | features.rs reset_from_the_editor | gate golden auto/resets*; gui/controls.txt | verified |
| S14 | BS.1770-5 / EBU 3341 / 3342 loudness, 4x true peak always on (no oversampling control) | qa/PROJECT.md | dsp/src/loudness.rs | readouts on the face | dsp loudness tests (EBU cases, LRA, true peak) | `cargo-test-dsp.txt` (60 passed); gate golden dsp/* | verified |
| S15 | Ballistics for VU and the PPM family at supported rates | dsp tests | dsp/src/ballistics.rs | meter chip | dsp ballistics tests | `cargo-test-dsp.txt`; gate golden | verified |
| S16 | Sample rates 22050, 44100, 48000, 88200, 96000, 176400, 192000, 384000 | optimize-100x corpus | plugin/src/lib.rs:139 | none | host_behaviour rate change; golden rate/* | gate golden/rate/* | verified |
| S17 | Block sizes 1, 37, 333, 64, 512, 4096, 48000; process before prepare; rate change without reset | optimize-100x corpus; ST-9 | plugin/src/lib.rs:169 | none | host_behaviour.rs | gate golden auto/* and rate/* | verified |
| S18 | State round-trip, refused junk changes nothing, 1.1.0 CLAP/VST3/AU/AAX documents load | port P3 P4; ST-6 | plugin/src/state.rs | none | features.rs every_setting_survives_save_and_load, sessions_of_1_1_0_open | gate golden/state/; REAPER state survives save and reopen (VST3/AU) | verified |
| S19 | Reported latency is 0 and the tail is none | Plugin defaults | plugin/src/lib.rs | none | golden params.txt latency lines | gate golden/params.txt | verified |
| S20 | Window sizes 440x224, 1100x560, 2200x1120, aspect locked | editor.rs size_range | plugin/src/editor.rs:410 | the window | features.rs every_skin_and_page | 104 screenshots pixel-identical and reviewed; REAPER editor opens 1100x613 | verified |
| S21 | Lists, keys, right-click host menu, screen-reader nodes | port P8 | plugin/src/editor.rs | every chip | features.rs list, right-click, screen-reader tests | gate golden/gui/controls.txt (217 lines); `cargo-test-plugin.txt` | verified |
| S22 | Editor still paints when the host is not running audio | editor.rs | plugin/src/lib.rs:108 | the face | features.rs a_setting_changed_while_no_audio_runs | `cargo-test-plugin.txt`; bench idle CPU test | verified |
| S23 | Non-finite input passes through and does not poison readings | port P6 P7 | plugin/src/lib.rs:169 | none | features.rs non_finite_input | gate golden sig/*-nonfinite*; `cargo-test-plugin.txt` | verified |
| S24 | Conformance kit and dsp tests at release | plugin/AGENTS.md | plugin/tests/conformance.rs; dsp/src | none | cargo test --release (soak ignored) | `cargo-test-dsp.txt` 60 passed; `cargo-test-plugin.txt` 33 passed/2 ignored; `conformance-quick.txt` passed; `clippy-plugin.txt` clean | verified |
| Q1 | REAPER VST3 host suite: load, audio sweep, visual sweep, state, editor lifecycle | plugin-qa step 6; plugin-daw-test | bundle VST3 | editor | `report-vst3.md`, `reaper-vst3-suite.txt` | all PASS, 12 params, lsof shows fresh `~/Library/Audio/Plug-Ins/VST3/RadarVU-opt100x.vst3` (`reaper-vst3-loaded.txt`) | verified |
| Q2 | REAPER AU host suite, same checks | plugin-qa step 6 | bundle AU | editor | `report-au.md`, `reaper-au-suite.txt` | all PASS, 11 params, lsof shows fresh `~/Library/Audio/Plug-Ins/Components/RadarVU.component` (`reaper-au-loaded.txt`) | verified |
| Q3 | Apple `auval` on fresh AU | plugin-qa step 5 | bundle AU | n/a | `auval.txt` | AU VALIDATION SUCCEEDED, Component Version 2.0.0 | verified |
| Q4 | AAX Validator on built AAX | plugin-qa step 5 | bundle AAX | n/a | `aax-validate.log`, `aax/aaxval_summary.txt` | 6/6 PASS (one warning: algorithm-context gaps on older hosts) | verified |
| Q5 | CLAP in REAPER on fresh build | plugin-qa step 6 | bundle CLAP | editor | `reaper-clap-loaded.txt` | root-owned `/Library/Audio/Plug-Ins/CLAP/RadarVU.clap` shadows user bundle; REAPER loads that copy (lsof) and `sudo -n` needs a password | unverified: system-copy obstacle |
| Q6 | Pro Tools AAX host run | plugin-qa step 8; plugin-daw-test | bundle AAX | editor | not run | needs owner PACE Eden/Developer ID signing and admin install (`/Library/Application Support/Avid/Audio/Plug-Ins` root-owned); AAX validator passes | unverified: needs owner |
| Q7 | Windows x64 hosted build, tests, validators, installer | qa/PROJECT.md; workflow `windows-linux.yml` | workflow run 50659903454 | editor | hosted CI | Windows x64 job success: tests, CLAP/LV2/VST3 build, clap-validator, VST3 SDK validator, pluginval, installer; artifact `RadarVU-windows-x64` (`ci-run.json`, `ci-summary.txt`) | verified |
| Q8 | Linux x86_64 hosted build, tests, validators, archive | qa/PROJECT.md; workflow `windows-linux.yml` | workflow run 50659903454 | editor | hosted CI | Linux x86_64 job success: tests, CLAP/LV2/VST3 build, clap-validator, VST3 SDK validator, pluginval, archive; artifact `RadarVU-linux-x86_64` (`ci-run.json`, `ci-summary.txt`) | verified |
| Q9 | Bit-identical gate on shipped architectures | optimize-100x gate | all changed files | all | `gate.sh` arm64 + `--arch x86_64` | 926 golden files, 104 screenshots, 8/8 coverage, exit 0 both; separate x86_64 golden trees; determinism proven | verified |
| Q10 | Performance preserved/improved | owner request; optimize-100x | dsp/plugin | editor | `bench.sh` | `bench.txt`: DSP loudness 1.1555 ms vs 2.2709 baseline (1.97x), loudness stage 2.19x, radar 2x 1.4127 ms (6.04x), spectrum 2x 4.1004 ms (2.98x), radar-nofill 2.30x, spec-nofft 2.70x; idle CPU radar 2.12%, spectrum 1.68% | verified |
| Q11 | GUI static coverage and visual review | plugin-qa step 2/7 | plugin/src/params.rs, editor.rs | all controls | `gui-coverage.txt`; contact sheets | 8/8 parameters bound; all 104 screenshots reviewed on 5 contact sheets, pages/skins/sizes/lists present and readable | verified |
| Q12 | Text/readability unchanged | plugin-qa knob/display rules | editor.rs typeset; fast_raster | labels | pixel compare + new typeset cold/warm test | 104 screenshots pixel-identical; no text/display string changed; plugin tests include `typeset_is_identical_with_a_cold_and_a_warm_cache` | verified |
| Q13 | Meter standards/ballistics calibration | plugin-qa meter checks | dsp loudness/ballistics | readouts | dsp release tests | 60 dsp tests pass: EBU 3341/3342 loudness/LRA/true peak, VU IEC 60268-17, PPM fall times, rate/block invariance; gate golden dsp bytes identical | verified |
| Q14 | On-screen visible-host GPU/WindowServer measurement | plugin-qa performance checks | editor | editor | not run (hidden-window preference; owner did not request visible measurement) | in-process frame benchmark + idle/animating CPU measured in `bench.txt` | unverified: skipped, visible-window measurement not requested |
| Q15 | State and identity compatibility with 1.x sessions | port P3/P4; release QA | plugin/src/state.rs, params ids | n/a | features.rs, golden state fixtures, REAPER state round trip | state golden byte-identical both arches; REAPER VST3/AU state survives save/reopen | verified |
| Q16 | Universal macOS bundle packaging metadata | release QA | installer/build_macos.sh | n/a | `bundles.txt`, `build-macos.log` | VST3/AU/CLAP/LV2/AAX built x86_64+arm64, minos 11.0, `OGBuildClass modern`, `OGMinOS 11.0`, version 2.0.0, ad-hoc signed (not release-signed) | verified |
| Q17 | Host parameter trace (three legs) | plugin-qa rule 2 | params + editor + host params | chips/lists | REAPER reports + gate | 8 RadarVU params present in host list (VST3 12 incl. wrapper Bypass×2/Wet/Delta; AU 11); every visual ok; pass-through audio params excused with existing reasons, Delta ok | verified |
| Q18 | LV2 in OpenGrid9 headless host | plugin-qa step 6; plugin-daw-test 2b | bundle LV2 | editor | not run | OpenGrid9 exits code -6 at start: dyld cannot load `/Volumes/Developer/Dev Projects/OpenGrid9/build/libs/ctrl-interface/control_protocol/libardourcp.dylib` in its runtime even after `og9_setup.py --force` (`og9-lv2-launch.txt`, `og9-lv2-error.txt`) | unverified: OpenGrid9 headless runtime dyld failure |

## Parameters (host list vs ledger)

Host list: 8 RadarVU parameters (`params.rs`, same ids/order/ranges/defaults as 1.1.0); REAPER confirms VST3 12 and AU 11 parameters including wrapper controls. All appear in S4–S11 / Q17.

| id | name | range | default | GUI control |
|---|---|---|---|---|
| meter | Meter type | 0..9 choice | 0 VU | chip 0 (cycles) |
| reference | Reference level | 0..2 choice | 1 (-18 dBFS) | chip 1 (cycles) |
| target | Target level | -40..-6 LUFS | -14 | chip 2 list + text field |
| ceiling | True-peak ceiling | -6..0 dBTP | -1 | chip 3 list + text field |
| window | Sweep window | 0..4 choice | 1 (10 s) | chip 4 (cycles) |
| mode | Display mode | 0..1 choice | 0 Radar | chips 8/9 |
| resolution | Radar resolution | 0..3 choice | 2 (720) | chip 10 list |
| skin | Colour skin | 0..5 choice | 0 Stock Dark | chip 11 list |

## Exceptions (each needs a reason; no new exceptions)

| Parameter / check | Exception | Reason | Decided by |
|---|---|---|---|
| strict_hostile_output, strict_denormals | off in soak/fuzz | A meter passes input bit for bit; NaN/denormals at input leave unchanged; readings stay finite (S23). | port ledger P7, plugin/tests/soak.rs |
| VST3 Bypass id | not equal to 1.x | SDK shell owns Bypass. | port ledger P14 |
| choice value exactly halfway | rounds up (1.x rounded even) | Hosts write stepped values. | port ledger P15 |
| audio:`Meter type`, `Reference level`, `Target level`, `True-peak ceiling`, `Sweep window`, `Display mode`, `Radar resolution`, `Colour skin` | pass-through meter | The plug-in only measures; all eight are display-only for audio (audio=excused in REAPER, visual=ok). | `qa/2026-11-29-radarvu-2.0.0/exceptions.txt`; owner 2026-11-07 |
| visual:`Bypass`×2, `Wet`, `Delta` | wrapper controls | Owned by the host format shell, not the plug-in GUI. | same exceptions file |
| Autogain | out of scope | Pass-through meter; a gain stage would break the bit-exact gate. | port ledger exceptions |
| Delta mode | out of scope | Host format shell owns Delta; plug-in adds nothing to listen to. | same |
| AAX validator algorithm-context gaps warning | known warning | Older-host warning only; all 6 validator tests PASS. | integration/QA 2026-12-20 |

## Open questions / not done

- Q5 CLAP in REAPER: a root-owned `/Library/Audio/Plug-Ins/CLAP/RadarVU.clap` (same CLAP id) shadows the user test bundle. Test with user consent to replace the system copy, or run CLAP in a host that searches the user folder first.
- Q6 Pro Tools AAX host: requires owner PACE Eden/Developer ID signing (`installer/build_pkg.sh` / `RADARVU_PACE_ACCOUNT`) and an administrator password to install the AAX.
- Q14 On-screen GPU/WindowServer: skipped; hidden-window preference and no request for visible measurement.
- Q18 LV2 host: OpenGrid9 headless fails to start (missing `libardourcp.dylib` in its runtime), and REAPER has no LV2 bridge in the QA tooling; LV2 bundle was built and packaged, validator coverage on LV2 is not available locally (CI archive includes LV2 on Linux/Windows).

## Out of scope

| Item | Decided by | Where |
|---|---|---|
| Autogain | pass-through meter, 2026-11-28 port | port ledger exceptions |
| Delta mode | host feature, 2026-11-28 port | port ledger exceptions |
| Standalone application | no target in 2.0.0 | qa/PROJECT.md |
| Oversampling control | 4x true peak always on | golden manifest |

## Final counts

42 items in the ledger: **38 verified**, **4 unverified** (Q5 CLAP system-copy shadow, Q6 Pro Tools signing/admin, Q14 visible-window GPU measurement skipped, Q18 OpenGrid9 headless runtime dyld failure), **0 failed**; **4 out of scope** (Autogain, Delta, Standalone, oversampling control — prior owner/product decisions). No exceptions added during this QA run; no code fixes were made.
