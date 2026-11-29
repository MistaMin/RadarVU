# RadarVU 2.0.0

RadarVU is a metering plug-in with a polar radar display: VU, RMS, K-System, peak-programme meters and BS.1770-5 loudness. The audio passes through unchanged. Version 2.0.0 is a rewrite in Rust on OpenPluginSDK that replaces 1.x in place, fixes three metering and host faults of 1.0.1, and adds Windows and Linux builds.

## What changed

- **Rewritten in Rust, same plug-in.** RadarVU no longer contains JUCE code. The plug-in IDs, the parameter IDs and the saved state are those of 1.x, so projects, presets and automation made with 1.x open in 2.0.0.
- **Mono tracks are metered in full.** In 1.0.1 a mono track had only the first half of every host block metered, so it read low and its spectrum sat an octave off. Stereo was not affected.
- **True peak after RESET.** The reading could be up to 1 dB high after RESET, or after inserting the plug-in, while a signal was already running.
- **Pro Tools automation list.** In 1.0.1 the Plug-In Automation dialog was empty for RadarVU. The AAX now carries a page table with the eight parameters.
- **Lists inside the editor.** Target, ceiling, resolution and skin open a list drawn in the editor; "Custom value" opens a text field over the control. The lists take the arrow keys, Return and Escape.
- **Screen readers** find every control and can work it. A right-click on a control opens the host's menu for its parameter, where the host has one.
- macOS now ships as an installer package. Windows and Linux builds are new.

The full list is in the [changelog](CHANGELOG.md).

## What is different from 1.x

- VST3: the Bypass parameter has a new ID, so bypass automation written with 1.x does not carry over.
- The window resizes from 440 x 224 to 2200 x 1120 (the upper limit was 4000 x 2036).
- The Matrix and Ivory Terminal skins use JetBrains Mono on every system. The radar's colour fill has no fine radial seams, and the spectrum shows a soft fill under its curve.
- RESET takes effect at the next audio block, so it needs the host's audio engine to be running.
- No Standalone application.

## Files

| File | System | Formats |
|---|---|---|
| `RadarVU-2.0.0-macos.pkg` | macOS 11 or later, Apple silicon and Intel | VST3, Audio Unit, CLAP, LV2, AAX |
| `RadarVU-2.0.0-windows-x64-setup.exe` | Windows 10 or later, x64 | VST3, CLAP, LV2 |
| `RadarVU-2.0.0-linux-x86_64.tar.gz` | Linux x86_64, glibc 2.35 or later | VST3, CLAP, LV2 |
| `RadarVU-User-Manual.pdf` | | the manual |
| `opengrid-manifest.json`, `*.sha256` | | sizes and SHA-256 checksums |

## Install

- **macOS:** open the `.pkg` and choose the formats. It is signed with an Apple Developer ID and notarised by Apple; the AAX plug-in is signed for Pro Tools.
- **Windows:** run the setup program and choose the formats. It is not code-signed, so Windows may show a warning first.
- **Linux:** unpack the archive and copy the folders under `usr/lib` to `~/.vst3`, `~/.clap` and `~/.lv2`.

## Checks

- 92 automated tests on every system: the EBU Tech 3341 and 3342 loudness signals, meter ballistics and calibration, the radar history, mono and stereo, odd block sizes and non-finite input, every control of the editor, and saved states captured from 1.x in CLAP, VST3 and Audio Unit form.
- The plug-in IDs and parameter IDs were read from the 1.x and 2.0.0 files and are equal in VST3, Audio Unit, CLAP and AAX.
- macOS, on the files unpacked from the notarised installer: the CLAP validator (0 failed), the VST3 SDK validator (47 of 47), a plug-in validator on the VST3 at its strictest level, Apple's Audio Unit validation, the AAX validator (6 of 6) and a scripted host run of the CLAP (9 of 9 checks).
- Windows and Linux, on the build machines: the same 92 tests, the CLAP validator (0 failed), the VST3 SDK validator (47 of 47) and a plug-in validator on the VST3 at its strictest level, editor included.

## Known limits

- Not tried in Pro Tools. The AAX passes the AAX validator, including its page-table and automation-list tests. Sessions saved with the 1.x AAX should restore their settings, but that path has no test.
- A project saved with 1.x was not reopened in a DAW with 2.0.0. Loading 1.x states is covered by the automated tests only.
- On macOS the VST3 and the LV2 were not run in a DAW, and the scripted host run of the Audio Unit was made on the unsigned build of the same code, not on the signed file.
- The Windows and Linux builds were made and validated on hosted build machines. They have not been tried in a DAW by hand, and no installer was run on a fresh system.
- The Windows installer is not code-signed.
- The editor's frame time was measured without a window (about 3 ms at normal and 13 ms at double resolution); its frame rate in a DAW window was not measured. Automating target, ceiling, reference, resolution or skin continuously redraws the background on every change and can make the display stutter.
- No Standalone application, no AAX for Windows, and no builds for Windows on ARM or Linux on ARM.
- Existing automation of the target and ceiling parameters from 1.0.0 should be re-recorded (their ranges changed in 1.0.1).
