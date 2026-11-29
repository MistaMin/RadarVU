# RadarVU

**A full-set metering plugin with a polar radar display, by OpenGrid.** RadarVU carries ArcVu's measurement set — VU, RMS, K-12/K-14/K-20, DIN/Nordic/BBC/EBU peak-programme meters, peak + hold, and phase correlation — plus the BS.1770-5 loudness engine. The radar sweep plots the selected meter in polar coordinates (angle is time, radius is level), with a stereo goniometer inset. The audio passes through unchanged.

![RadarVU concept sketch](docs/concept/RadarVU-concept.png)

## Screenshots

| Radar mode | Spectrum mode |
|---|---|
| ![Radar display](docs/images/radarvu-radar.png) | ![Spectrum display](docs/images/radarvu-spectrum.png) |

*(Rendered from the plug-in's own editor by `radarvu-preview`, without a host window.)*

## Version 2.0.0

- RadarVU is now written in Rust throughout, on OpenPluginSDK. Projects, presets and automation made with 1.x open unchanged, except VST3 bypass automation.
- Mono tracks are metered in full. Before, a mono track read low and its spectrum sat an octave off.
- True peak no longer reads up to 1 dB high after RESET on a signal that is already running.
- The target, ceiling, resolution and skin lists are drawn inside the editor and take the keyboard, and a screen reader can reach every control.
- macOS ships as an installer package, and there are now Windows and Linux builds.

## Download

| System | File | Formats |
|---|---|---|
| macOS 11 or later, Apple silicon and Intel | [RadarVU-2.0.0-macos.pkg](https://github.com/MistaMin/RadarVU/releases/download/v2.0.0/RadarVU-2.0.0-macos.pkg) | VST3, Audio Unit, CLAP, LV2, AAX |
| Windows 10 or later, x64 | [RadarVU-2.0.0-windows-x64-setup.exe](https://github.com/MistaMin/RadarVU/releases/download/v2.0.0/RadarVU-2.0.0-windows-x64-setup.exe) | VST3, CLAP, LV2 |
| Linux x86_64, glibc 2.35 or later | [RadarVU-2.0.0-linux-x86_64.tar.gz](https://github.com/MistaMin/RadarVU/releases/download/v2.0.0/RadarVU-2.0.0-linux-x86_64.tar.gz) | VST3, CLAP, LV2 |

- **macOS:** the installer lets you choose the formats. It is signed with an Apple Developer ID and notarised by Apple, and the AAX plug-in is signed for Pro Tools.
- **Windows:** the installer lets you choose the formats. It is not code-signed, so Windows may show a warning before it runs.
- **Linux:** unpack the archive and copy the folders under `usr/lib` to `~/.vst3`, `~/.clap` and `~/.lv2`.

Not included: a Standalone application, AAX for Windows, and builds for Windows on ARM or Linux on ARM. The Windows and Linux builds pass the automated plug-in validators but have not been tried in a DAW by hand.

## User guide

- [User manual](docs/USER_MANUAL.md)
- [Changelog](CHANGELOG.md)
- [Release notes](RELEASE_NOTES.md)

## The radar display

The centre of the face is a radar scope. The sweep rotates once per **window** (10 s by default), filling the scope with a multicolour heat-map of the selected meter's history:

- **Radius** is the selected meter's level, on that meter's own scale (VU −20…+3, RMS −40…+4 dBFS, K −24…+12, PPM per type, loudness −60…0 LUFS), with grid rings and labels.
- **Angle** is time, so the filled history is the last `window`, drawn as a comet that fades with age.
- The **POINTS** menu selects **180, 360, 720 (default), or 1440 points per revolution** (2°, 1°, 0.5°, or 0.25° spacing), sampled at their capture times independently of the host buffer size. A thin contour remains visible over the dimmed colour fill, or on its own with **FILL** off. In Loudness mode the trace follows the **400 ms momentary LUFS** measurement.
- The fill uses a continuous **heat ramp** suited to the selected skin, with a dashed ring at the 0 / reference point (or the delivery target in loudness mode). Warning readouts retain distinct green, amber and red states.
- A **STEREO** goniometer sits at 8 o'clock, to the lower-left of the scope, and a numeric readout under the scope shows the level, peak, over/clip and a phase-correlation gauge.
- The colour fill and the FFT can each be switched off from the header (**FILL** / **FFT** toggles).

The right-hand panel reads **Momentary**, **Short-Term**, **Integrated**, **True Peak** and **Loudness Range**. A **SPECTRUM** mode swaps the scope for a full multicolour FFT analyser (20 Hz → 20 kHz).

## Features

- **ArcVu's full measurement set.** VU (IEC 60268-17 galvanometer), RMS absolute dBFS, K-12/K-14/K-20, and the DIN/Nordic/BBC/EBU peak-programme meters (ITU-R BS.645-2, EBU Tech 3205-E), plus digital peak + hold, a 3-sample over counter, clip, and a phase-correlation gauge.
- **Loudness to ITU-R BS.1770-5** (K-weighting, gating) with the EBU Tech 3341 time scales and Tech 3342 loudness range, and 4× oversampled true peak. The engine is the verified implementation shared with ArcVu and is checked against the EBU 3341/3342 calibration signals.
- **Radar and Spectrum display modes** — the radar is a filled multicolour polar history (deep-blue → cyan → green → amber → orange → red heat ramp), and Spectrum is a full multicolour FFT analyser. Both freely resizable, and the fill / FFT can be toggled off.
- **Clickable header** to pick the meter type (VU…EBU, Loudness), the reference (−20/−18/−14 dBFS), the loudness target (presets or any value from −40 to −6 LUFS), true-peak ceiling (presets or any value from −6 to 0 dBTP) and sweep window (5/10/15/20/30 s), plus reset.
- **Resolution and skin menus** beneath the readouts choose the radar density and one of six colour skins. Both settings are host parameters, automate, and save with the project. Changing resolution starts a fresh trail while retaining loudness statistics; changing skin retains the trail. Older projects use 720 points and Stock Dark.
- **Layouts.** Mono and stereo. Surround and immersive layouts are not currently supported.
- **Formats.** VST3, Audio Unit, CLAP, LV2 and AAX on macOS; VST3, CLAP and LV2 on Windows and Linux. AAX needs the Avid AAX SDK to build and is released only after PACE signing.

## Skins

All six skins cover Radar and Spectrum modes, including the controls and menus. The vintage and white terminals use monospaced typography, inset screens and subtle scanlines; Modern Console uses a slate hardware frame and pale phosphor trace.

| Stock Dark | Retro Console | Ivory Terminal |
|---|---|---|
| ![Stock Dark](docs/images/skins/stock-dark.png) | ![Retro Console](docs/images/skins/retro-console.png) | ![Ivory Terminal](docs/images/skins/ivory-terminal.png) |

| Matrix | Modern Console | Studio Amber |
|---|---|---|
| ![Matrix](docs/images/skins/matrix.png) | ![Modern Console](docs/images/skins/modern-console.png) | ![Studio Amber](docs/images/skins/studio-amber.png) |

## How it works

RadarVU is written in Rust. The meter and the drawing are in `dsp/`: the BS.1770 loudness engine, the VU, RMS and PPM detectors, and the face, painted as [GoodLookin DRI](https://github.com/MistaMin/GoodLookinDri) drawing commands. The plug-in is in `plugin/`, on [OpenPluginSDK](https://github.com/MistaMin/OpenPluginSDK), which supplies every format and hosts the editor. The audio passes through untouched. The audio thread owns the meter and hands the editor a copy of what it shows about sixty times a second, without a lock; the editor never touches the meter. Versions 1.x were built with JUCE; 2.0.0 keeps their plug-in and parameter IDs and their saved state, so their projects open in it.

## Build

```sh
cd RadarVU
. scripts/sdk_env.sh                              # finds OpenPluginSDK, or set OPENPLUGIN_SDK=<checkout>
cargo test --release --manifest-path dsp/Cargo.toml
cargo test --release --manifest-path plugin/Cargo.toml
VST3_SDK=<vst3sdk> AU_SDK=<AudioUnitSDK> installer/build_macos.sh    # macOS: VST3, AU, CLAP, LV2, AAX
```

On Windows and Linux the SDK's `scripts/windows/build_plugin.ps1` and `scripts/build_plugin_linux.sh` build the CLAP, LV2 and VST3; `.github/workflows/windows-linux.yml` shows the exact calls.

| Needed | What | For |
|---|---|---|
| Rust 1.85 or later | `cargo` | every build |
| [OpenPluginSDK](https://github.com/MistaMin/OpenPluginSDK) | a checkout next to this repository or in a `Dependencies` folder; it carries GoodLookin DRI. The commit the releases use is `SDK_REF` in the workflow | every build |
| [VST3 SDK](https://github.com/steinbergmedia/vst3sdk) | `VST3_SDK` | VST3 |
| AudioUnitSDK (Apple) | `AU_SDK` | Audio Unit |
| `../aax-sdk-2-8-1` | Avid AAX SDK (not distributed) | AAX |

See [qa/PROJECT.md](qa/PROJECT.md) for the QA commands.

## Quality

The engine's `cargo test` (60 tests) runs the EBU 3341/3342 calibration suite, the detector calibration (VU, RMS, K-12, PPM, correlation), the meter ballistics (VU and PPM response, sample-rate and block-size invariance), the radar's history timing and drawing, non-finite input and the true peak after a reset. The plug-in's `cargo test` runs OpenPluginSDK's conformance kit (every host sample rate and block size, hostile input, parameter fuzz, state round trips, no allocation on the audio thread) and the feature tests in `plugin/tests/features.rs`: bit-exact pass-through, mono and stereo, every control and every setting on screen, and the saved states of 1.x in every format.

```sh
cargo run --release --manifest-path plugin/Cargo.toml --bin radarvu-preview -- out.ppm skin=3 mode=1   # the editor as an image, no window
cargo run --release --manifest-path plugin/Cargo.toml --example frames                                 # time to draw one frame, per page
```

## Licence

The source code is MIT licensed, copyright (c) 2026 Marcos Quirino Deida: see [LICENSE](LICENSE). The official installers and binaries, distributed by OpenGrid, are freeware under [BINARY_LICENSE.txt](BINARY_LICENSE.txt). The third-party components and their licences are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

VST is a trademark of Steinberg Media Technologies GmbH. AAX and Pro Tools are trademarks of Avid Technology, Inc. Other format names are used only to describe compatibility.
