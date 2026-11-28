# Third-party licenses

RadarVU's own source code is MIT licensed (see `LICENSE`). Official complete binaries are proprietary freeware (see `BINARY_LICENSE.txt`). From version 2.0.0 RadarVU is built on OpenPluginSDK and contains no JUCE code. The full text of each licence below is in `Licenses/third-party/` and is installed with the binaries.

| Component | Used for | License | Text |
|---|---|---|---|
| OpenPluginSDK | plug-in framework: the CLAP, LV2 and editor code in Rust, and the VST3, Audio Unit and AAX shells | MIT (also offered under Apache License 2.0) | `OpenPluginSDK-LICENSE-MIT.txt` |
| GoodLookin DRI | the editor's drawing toolkit | MIT | `GoodLookinDri-LICENSE.txt` |
| Rust crates (`plugin/Cargo.lock`) and the Rust standard library | fonts, FFT, serialisation and platform bindings | MIT, Apache License 2.0, or both (some also Zlib, BSD or the Unlicense, as their authors chose) | `Rust-crates-LICENSES.txt`, written by `tools/collect_licenses.py` |
| Source Sans Pro, Inter, Barlow Condensed, JetBrains Mono | the editor's typefaces, where the system's own are not used | SIL Open Font License 1.1 | `SourceSansPro-OFL.txt`, `Inter-OFL.txt`, `BarlowCondensed-OFL.txt`, `JetBrainsMono-OFL.txt` |
| VST3 SDK (Steinberg Media Technologies GmbH) | VST3 format | MIT | `VST3-SDK-LICENSE-MIT.txt`, `VST3-Usage-Guidelines.pdf`, `VST-TRADEMARK-NOTICE.txt` |
| Audio Unit SDK (Apple, macOS only) | Audio Unit format | Apache License 2.0 | `AudioUnitSDK-LICENSE-Apache-2.0.txt` |
| CLAP (the format's interface, implemented in OpenPluginSDK) | CLAP format | MIT | `CLAP-LICENSE.txt` |
| LV2 (the format's interface, implemented in OpenPluginSDK) | LV2 format | ISC | `LV2-lv2-COPYING.txt` |
| AAX SDK (Avid, macOS only) | AAX format | Avid AAX Developer Agreement / SDK License | `AAX-SDK-LICENSE.txt` |

On macOS the editor draws its labels with Avenir Next where the system has it; that face is read from the system at run time and is not part of the binaries.

The AAX SDK is an external proprietary dependency under the Avid AAX Developer Agreement and is not committed to this repository. Official AAX binaries are digitally signed with PACE Eden for Pro Tools compatibility.

VST is a trademark of Steinberg Media Technologies GmbH. AAX and Pro Tools are trademarks of Avid Technology, Inc. Other format names are used only to describe compatibility.

Versions up to 1.1.0 were built with JUCE under the publisher's commercial JUCE licence; their notices are in those releases.
