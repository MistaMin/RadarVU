# RadarVU 1.1.0

RadarVU is a metering plug-in with a polar radar display: VU, RMS, K-System, peak-programme meters and BS.1770-5 loudness. The audio passes through unchanged. This release fixes three metering and host faults of 1.0.1 and adds Windows and Linux builds.

## What changed

- **Mono tracks are metered in full.** In 1.0.1 a mono track had only the first half of every host block metered, so it read low and its spectrum sat an octave off. Stereo was not affected.
- **Pro Tools can automate all eight parameters.** In 1.0.1 the Plug-In Automation dialog was empty for RadarVU.
- **True peak after RESET.** The reading could be up to 1 dB high after RESET, or after inserting the plug-in, while a signal was already running.
- A parameter change during playback can no longer disturb the radar history, and the audio thread no longer allocates memory on large host blocks.
- macOS now ships as an installer package. Windows and Linux builds are new.

The full list is in the [changelog](CHANGELOG.md).

## Files

| File | System | Formats |
|---|---|---|
| `RadarVU-1.1.0-macos.pkg` | macOS 11 or later, Apple silicon and Intel | VST3, Audio Unit, CLAP, LV2, AAX |
| `RadarVU-1.1.0-windows-x64-setup.exe` | Windows 10 or later, x64 | VST3, CLAP, LV2 |
| `RadarVU-1.1.0-linux-x86_64.tar.gz` | Linux x86_64, glibc 2.35 or later | VST3, CLAP, LV2 |
| `RadarVU-User-Manual.pdf` | | the manual |
| `opengrid-manifest.json`, `*.sha256` | | sizes and SHA-256 checksums |

## Install

- **macOS:** open the `.pkg` and choose the formats. It is signed with an Apple Developer ID and notarised by Apple; the AAX plug-in is signed for Pro Tools.
- **Windows:** run the setup program and choose the formats. It is not code-signed, so Windows may show a warning first.
- **Linux:** unpack the archive and copy the folders under `usr/lib` to `~/.vst3`, `~/.clap` and `~/.lv2`.

## Checks

- 56 unit tests on every system: the EBU Tech 3341 and 3342 loudness signals, meter ballistics and calibration, the radar history, and the faults fixed here.
- The offscreen editor audit on every system: every skin and display mode, state save and restore, mono and stereo, large host blocks, and threads.
- macOS: Apple's Audio Unit validation, a scripted host run of the Audio Unit and the VST3, and the AAX validator, on the signed files.
- Pro Tools 2025.10 on macOS: loading, readings on a reference tone (stereo and mono), every menu, a typed custom target, save and reopen, and the automation list.
- Windows and Linux: a plug-in validator on the VST3 at its strictest level and a CLAP validator, on the build machines.

## Known limits

- The Windows and Linux builds were made and validated on hosted build machines. They have not been tried in a DAW by hand.
- The Windows installer is not code-signed.
- No Standalone application in the installers; it builds from the source.
- No AAX for Windows, and no builds for Windows on ARM or Linux on ARM.
- In Pro Tools the parameters were listed and enabled for automation; writing and playing back automation was not tested, and the true-peak fix was confirmed by a unit test, not re-read in Pro Tools.
- Existing automation of the target and ceiling parameters from 1.0.0 should be re-recorded (their ranges changed in 1.0.1).
