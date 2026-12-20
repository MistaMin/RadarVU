# RadarVU 2.0.1

RadarVU is a metering plug-in with a polar radar display: VU, RMS, K-System, peak-programme meters and BS.1770-5 loudness. The audio passes through unchanged. Version 2.0.1 makes the metering engine and the editor markedly faster without changing the audio, the editor pixels, the parameters, the saved state or the host identities.

## What changed

- **Metering up to about 2x faster.** The loudness engine folds only the histogram bins a window can reach, caches its readings and uses NEON for the stereo work on Apple silicon, keeping the reference arithmetic order. The meter caches its ballistic coefficients and feeds blocks in fewer passes. Every reading is bit-identical to 2.0.0.
- **Radar about 6x faster, spectrum about 3x faster.** The radar trail fill works four pixels at a time with the same arithmetic and skips pixels a sweep cannot reach. Unchanged frames are reused, typesetting and geometry are cached, and stationary layers are restored from cached tiles. In the in-process benchmark at double resolution the radar frame falls from 8.55 ms to 1.41 ms and the spectrum frame from 12.2 ms to 4.1 ms.
- **Lower editor CPU.** At 30 Hz the editor's idle CPU falls from about 24% to 2% on the radar and from 23% to 2% on the spectrum.
- **No behaviour changes.** The eight parameters, their ids, ranges and text, the format identities, the saved state, the window sizes, every skin and every control are unchanged. The audio still passes through sample for sample, and all 104 reference screenshots are pixel-identical.

The full list is in the [changelog](CHANGELOG.md).

## Files

| File | System | Formats |
|---|---|---|
| `RadarVU-2.0.1-macos.pkg` | macOS 11 or later, Apple silicon and Intel | VST3, Audio Unit, CLAP, LV2, AAX |
| `RadarVU-2.0.1-windows-x64-setup.exe` | Windows 10 or later, x64 | VST3, CLAP, LV2 |
| `RadarVU-2.0.1-linux-x86_64.tar.gz` | Linux x86_64, glibc 2.35 or later | VST3, CLAP, LV2 |
| `RadarVU-User-Manual.pdf` | | the manual |
| `opengrid-manifest.json`, `*.sha256` | | sizes and SHA-256 checksums |

## Install

- **macOS:** open the `.pkg` and choose the formats. It is signed with an Apple Developer ID and notarised by Apple; the AAX plug-in is signed for Pro Tools.
- **Windows:** run the setup program and choose the formats. It is not code-signed, so Windows may show a warning first.
- **Linux:** unpack the archive and copy the folders under `usr/lib` to `~/.vst3`, `~/.clap` and `~/.lv2`.

## Checks

- Full OpenPluginSDK test tier on the release commit, including a 200-seed soak.
- Bit-identical audio and pixel-identical GUI on arm64 and x86_64: every golden reading and reference screenshot matches 2.0.0, including the EBU Tech 3341 and 3342 loudness signals, meter ballistics, mono and stereo, odd block sizes and non-finite input.
- The plug-in and format identities and the parameter table were compared with 2.0.0 and are unchanged.
- macOS, on the signed files: `auval`, AAX Validator, and scripted REAPER suites for VST3, Audio Unit and CLAP (load, audio, every parameter, visual coverage, state save/reopen, editor lifecycle); LV2 audio and state in headless OpenGrid9.
- Windows and Linux, on the hosted build machines: the same automated tests, the CLAP validator, VST3 SDK validator and pluginval at strictness 10.

## Known limits

- Not tried in Pro Tools. The AAX passes the AAX Validator, including its page-table and automation-list tests; a Pro Tools host run needs PACE signing and an administrator install.
- A project saved with 1.x was not reopened in a DAW with 2.0.1. Loading 1.x states is covered by the automated tests only.
- The Windows and Linux builds were made and validated on hosted build machines. They have not been tried in a DAW by hand, and no installer was run on a fresh system.
- The Windows installer is not code-signed.
- The editor's frame time was measured in process without a visible window; its frame rate in a DAW window was not measured.
- No Standalone application, no AAX for Windows, and no builds for Windows on ARM or Linux on ARM.
- Existing automation of the target and ceiling parameters from 1.0.0 should be re-recorded (their ranges changed in 1.0.1).
