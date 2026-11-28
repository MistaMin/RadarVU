# RadarVU 2.0.0: the port from JUCE to OpenPluginSDK, 2026-11-28 / 29

Request (owner, 2026-11-28): "port this project onto the new main 1777483", then "onto the new main 247999b".
Read as: move RadarVU from JUCE onto OpenPluginSDK at its main `247999b` as a drop-in for 1.x.

Source: branch `rust-port`, from `release/1.1.0` (65985f5). OpenPluginSDK `247999b364e2dac75458713f44e7f50ac17d7008`
(a private clone under `build/`). macOS: this Mac (arm64, macOS 15.7), universal, VST3 SDK v3.8.1 (Water Channel's
checkout), AudioUnitSDK, AAX SDK 2.8.1. Bundles signed ad hoc only: nothing was signed with the Developer ID or
PACE, notarised, pushed or installed system-wide. The machine was shared with other test runs (load average
30 to 230), which stretches every timing below.

| ID | Item | Evidence | Status |
|---|---|---|---|
| P1 | Identity equals 1.1.0: CLAP id, VST3 class ids, AU type/subtype/manufacturer, AAX manufacturer/product/plug-in ids | `scan/` (1.1.0 bundles) against `scan-port/` (2.0.0 bundles), `openplugin-port scan`: equal in every format | verified |
| P2 | Parameter ids, order, ranges, defaults and value text equal 1.1.0 | Same scans: Audio Unit and CLAP lists equal; VST3 equal but for Bypass (P14) and the mid-point rounding (P15). `plugin/src/params.rs` tests hold the scanned ids | verified |
| P3 | 1.1.0's saved state opens: CLAP, VST3 component, Audio Unit ClassInfo | `capture/` blobs from the 1.1.0 bundles load with the values the capture read back (`state.rs`, `tests/features.rs`). VST3 also through the real shell: `openplugin-port capture --load-component` restores the 1.1.0 state (`old-state-vst3/`) | verified |
| P4 | 1.1.0's AAX sessions open | Written to the JUCE chunk convention (chunk id, then the document); tested with a made-up chunk only. No tool captures an AAX state and Pro Tools was not run | unverified |
| P5 | A 1.1.0 project opens in a real host | Tried with the REAPER project of the 1.1.0 Audio Unit run: REAPER stopped on its own audio-device dialog, and on the retry loaded the 1.0.1 copy in `/Library`. Result discarded | unverified |
| P6 | The audio passes bit for bit; mono and stereo are metered as before | `tests/features.rs`: bit-exact pass-through, mono 3.01 dB under dual mono, block sizes 1 to 144000, NaN and infinity pass on and never reach a reading. Engine: 60 of 60 (`dsp`), the 56 of 1.1.0 unchanged plus 4 for the port | verified |
| P7 | No allocation, lock or panic on the audio thread; every host rate and block size; hostile input; state round trip | OpenPluginSDK full tier: rt-lint, clippy, tests with the conformance kit, soak over 24 seeds, fuzz: PASSED (`test-tier-full.txt`). The kit's two strict output options are off for the fuzz run: a meter passes NaN and denormals on unchanged (reason in `tests/soak.rs`) | verified |
| P8 | Every control reaches its own parameter; lists, typed values, keys, RESET, FILL and FFT | `tests/features.rs` (18 tests) on the real editor through a recording host: chips, list rows, presets, typed target and ceiling with a typographic minus, refused text, Escape, arrows, resize, right-click, screen-reader nodes and actions | verified (no host, no pointer) |
| P9 | Every parameter and both switches show on screen, every skin and page, three sizes | `tests/features.rs`: pixels change for each; 6 skins x 2 pages x 440, 1100 and 2200 wide. Glyph audit: no character without a glyph (`editor.rs` test). Screenshots looked at: radar, spectrum, Matrix, Ivory with the skin list, Amber with the target list, 440 wide | verified |
| P10 | Formats build universal, macOS 11.0 | `build-macos.log`: VST3, AU, CLAP, LV2, AAX, arm64 + x86_64 | verified |
| P11 | Validators on the built bundles | clap-validator 0.3.2: 34 passed, 0 failed, 0 warnings, 10 skipped. VST3 SDK validator: 47 of 47. pluginval strictness 10 on the VST3: SUCCESS (GUI tests skipped). auval: AU VALIDATION SUCCEEDED, component version 2.0.0. AAX Validator on the unsigned AAX: 6 of 6 PASS, page-table automation list included (summary kept local in `aax/`). `validators/` | verified |
| P12 | Real host: REAPER 7.80, hidden instance | Audio Unit: 9 of 9 PASS (`report-au.md`), REAPER had the 2.0.0 file in `~/Library` open (`which-loaded-au.log`). CLAP: 9 of 9 PASS (`report-clap.md`, `which-loaded-clap.log`). Both: loads, finite, deterministic, editor opens, every parameter shown, state survives save and reopen, editor reopens 5 times. The test copies in `~/Library` were removed afterwards | verified |
| P13 | VST3, LV2 and AAX in a real host | VST3: REAPER loads the 1.0.1 copy in `/Library` in preference (as on 2026-11-27). LV2: not tried. AAX: needs PACE signing and Pro Tools | unverified |
| P14 | VST3 Bypass parameter | 1.x: id 1652125811. The SDK's shell: 1113149523. Bypass automation written with 1.x does not carry over; a bypassed 1.x instance may reopen active unless the host keeps its own bypass | known difference |
| P15 | A choice automated exactly half-way between two values | 1.x rounded to the even value, 2.0.0 rounds up (`scan` against `scan-port`, value text at 0.5). Hosts write the plug-in's own stepped values, so this needs a hand-drawn point | known difference |
| P16 | Editor frame time | Table below. The first build took about 590 ms per radar frame at 2x: the rasteriser tests every edge of a shape at every pixel of its box. Now the still parts are a cached layer, the radar fill is one image from a per-pixel table, and curves are drawn in short runs | verified (in process) |
| P17 | Frame rate and CPU on a visible window in a host | Not measured: every host run was hidden, and a hidden window does not draw at its normal rate. In the hidden REAPER the display changed 10 % over 1.5 s while stopped, so it is live | unverified |
| P18 | Windows and Linux | `.github/workflows/windows-linux.yml` rewritten for the SDK's build scripts. Not run: it needs a push | unverified |
| P19 | Installer package, Developer ID, PACE, notarisation | `installer/build_pkg.sh` adapted to the new bundle folder, syntax checked only | unverified |
| P20 | Bench baseline (`bench/baseline.json`) | Not written: it needs a quiet machine | not done |

## Frame time, in process (`cargo run --release --example frames`), ms per frame, median of 40

| Page | Scale | First port build | Now |
|---|---|---|---|
| Radar, fill on | 1x | 134 to 151 | 3.3 |
| Radar, fill on | 2x | 579 to 592 | 12 to 14 |
| Radar, fill off | 2x | 175 to 179 | 4.4 |
| Spectrum | 2x | 126 to 148 | 15 to 16 |
| Spectrum, FFT off | 2x | 100 to 113 | 0.5 |

Load average 180 to 230 for the first column and for the first "now" run, 29 for the second (`frames-after.txt`); the
medians were the same in both. A change of setting repaints the still layer once (50 to 140 ms at 2x under that load).

## What differs from 1.1.0 by design or by the new renderer

- Lists for target, ceiling, resolution and skin are drawn inside the editor (1.x: the system's pop-up menu); a typed
  value uses the SDK's text field over the chip (1.x: a dialog window).
- The radar fill has no radial seams; the spectrum has a soft fill under the curve (1.x's replay dropped it).
- Matrix and Ivory Terminal use the bundled JetBrains Mono (the system's Menlo maps two characters wrongly in the
  SDK's rasteriser). Other skins: Avenir Next from the system on macOS, as 1.x; Inter and Barlow Condensed elsewhere.
- The window's largest size is 2200 x 1120 (1.x: 4000 x 2036).
- RESET from the editor takes effect at the next audio block (1.x: at once).
- No Standalone target.
- The binary licence and the third-party notices no longer name JUCE; `Licenses/third-party/` holds the texts.

## Exceptions

- `exceptions.txt` (REAPER suite): the eight parameters change no audio (a pass-through meter); REAPER's own Bypass,
  Wet and Delta are the host's. Unchanged from 1.x.
- `tests/soak.rs`: `strict_hostile_output` and `strict_denormals` off, see P7.
