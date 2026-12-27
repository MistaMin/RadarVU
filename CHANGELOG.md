# Changelog

## Unreleased

- Built on the current OpenPluginSDK. Parameters, IDs, saved projects, readings and the audio are unchanged.

## 2.0.1 (2026-12-20)

- Faster metering and drawing with the same audio and the same pixels. The loudness and meter paths produce bit-identical readings, and the radar and spectrum draw pixel-identical frames.
- The loudness engine folds only the histogram bins a window can reach, caches its readings and uses NEON for the stereo true-peak and K-weighting work on Apple silicon. The meter caches its ballistic coefficients and traces the same points in fewer passes.
- The radar trail fill runs four pixels at a time and only over the pixels a sweep can reach. The editor caches unchanged frames, typesetting and geometry, and restores stationary layers from cached tiles.
- In-process frame benchmark at double resolution: the radar is about 6x faster (8.55 ms to 1.41 ms), the spectrum about 3x (12.2 ms to 4.1 ms), and the meter engine about 2x (2.27 ms to 1.16 ms per audio second). Editor idle CPU at 30 Hz drops from about 24% to 2% (radar) and 23% to 2% (spectrum).
- No parameter, format ID, saved state, display string, layout or control changed. The audio still passes through untouched.

## 2.0.0 (2026-11-29)

- RadarVU is now written in Rust throughout, on OpenPluginSDK; it contains no JUCE code. The plug-in IDs, the parameter IDs and the saved state are those of 1.x, so projects, presets and automation made with 1.x open in 2.0.0.
- The audio thread no longer shares a lock with the editor: it hands the editor a copy of the meter about sixty times a second.
- Target, ceiling, resolution and skin open a list drawn inside the editor; "Custom value" opens a text field over the control. The lists take the arrow keys, Return and Escape.
- A screen reader finds every control and can work it.
- A right-click on a control opens the host's menu for its parameter, where the host has one.
- The radar's colour fill is drawn without the fine radial seams it had.
- The spectrum shows a soft fill under the curve.
- The Matrix and Ivory Terminal skins use JetBrains Mono on every system. On Windows and Linux the other skins use Inter and Barlow Condensed.
- The window resizes from 440 x 224 to 2200 x 1120 (the upper limit was 4000 x 2036).
- VST3: the Bypass parameter has the SDK's ID, so bypass automation written with 1.x does not carry over. A choice automated exactly half-way between two values rounds up, where 1.x rounded to the even one.
- No Standalone application.
- Windows and Linux: built from the same code with the SDK's own VST3 shell, CLAP and LV2.

## 1.1.0 (not released; these changes ship in 2.0.0)

- Fixed mono tracks: a mono bus only had the first half of every host block metered, each sample doubled, so the second half was ignored and the frequencies read an octave low. It is now metered in full as one channel. Stereo is unchanged.
- The meter is shared between the audio thread and the editor under one lock, so a parameter change during playback cannot tear the radar history.
- Host blocks larger than the size announced to `prepareToPlay` no longer allocate memory on the audio thread.
- The editor no longer allocates its drawing buffer on every repaint.
- Builds again with the current GoodLookin DRI (v0.2.1); the dependency now requires that version.
- Pro Tools: the Plug-In Automation dialog now lists the eight parameters and Master Bypass. The AAX page-table file had no default (`PgTL`) table, so the list was empty and nothing could be automated in Pro Tools.
- True peak no longer reads up to 1 dB high after RESET, or after inserting the plug-in, while a signal is already running.
- macOS now ships as a signed, notarised installer package (`.pkg`) with one choice per format.
- New: Windows (x64) installer and Linux (x86_64) archive with VST3, CLAP and LV2.
- README: removed the AES-17 and EBU slow-mode options, which the plug-in never exposed.

## 1.0.1 (2026-11-07)

- Radar resolution menu: 180, 360, 720 (default) or 1440 points per revolution, sampled at their capture times independent of the host buffer size. A thin contour stays visible over the dimmed fill. In Loudness mode the trace follows the 400 ms momentary measurement.
- Six colour skins (Stock Dark, Retro Console, Ivory Terminal, Matrix, Modern Console, Studio Amber) covering Radar and Spectrum modes, controls and menus.
- Two new host parameters, Radar resolution and Colour skin, which automate and save with the project. Older projects reopen with 720 points and Stock Dark. AAX page tables list both.
- Target loudness and true-peak ceiling are now free values (−40…−6 LUFS and −6…0 dBTP, 0.1 steps) instead of fixed lists. Clicking the chip opens a menu of common presets plus **Custom value…**, which takes typed input. Older projects reopen with the value they had. Existing automation of these two parameters should be re-recorded, because their ranges changed.
- Fixed the Loudness Range card sitting against and slightly past the bottom of the readout panel in every skin; the five cards now have equal margins. The true-peak ceiling tick no longer gets cut off at the ends of its bar.
- QA: UI audit exports every skin in both modes at 440, 1100 and 4000 px with contact sheets; optional real-music and hosted-VST3 audit.

## 1.0.0

First release by OpenGrid.

- A polar radar display: the sweep turns once per window (5 to 30 s) and the radius is the level on the selected meter's own scale, with a multicolour heat-map fill that fades with age.
- Meters: VU (IEC 60268-17), RMS (absolute dBFS), K-12/K-14/K-20, the DIN, Nordic, BBC and EBU peak programme meters, and Loudness. Peak with hold, over and clip counters, and a phase-correlation gauge.
- Loudness panel measured to ITU-R BS.1770-5 and checked against the EBU Tech 3341 and 3342 test signals: momentary, short-term, integrated, true peak and loudness range, with a selectable target and true-peak ceiling.
- Stereo goniometer and a multicolour spectrum analyser mode. The colour fill and the analyser can be switched off.
- The phase-correlation window is the same length at every sample rate.
- Host-automatable parameters for meter type, reference, target, ceiling, sweep window and display mode, saved with the project.
- The audio passes through unchanged.
- Formats: VST3, Audio Unit, CLAP, LV2, AAX (macOS) and Standalone.
