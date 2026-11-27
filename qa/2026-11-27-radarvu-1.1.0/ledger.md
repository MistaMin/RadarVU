# RadarVU 1.1.0 release ledger (2026-11-27)

Source of scope: the owner's release request of 2026-11-27 (wiki Make-Plugin-Release), with these decisions: version 1.1.0, no Standalone in the installers, Windows and Linux built with GitHub Actions, old commits left as they are. Every binary is built from commit `76d6519` (`source-revision.txt`). The fixes themselves are in `qa/2026-11-17-radarvu/ledger.md` (M1 to M13).

Summary: 11 rows verified, 2 unverified (R8 VST3 in REAPER, R12 installers run on a real system), 0 failed. Exceptions: none new.

| ID | Item | Evidence | Status |
|---|---|---|---|
| R1 | Version 1.1.0 in the build, manual, changelog, README and release notes | Bundles report 1.1.0 (`signing-check.txt`); manual PDF rebuilt and pages viewed | verified |
| R2 | macOS: all formats built, universal, minimum macOS 11.0, build class `modern` | `verify_formats.sh` lists VST3, AU, CLAP, LV2, AAX, Standalone; `lipo` shows x86_64 and arm64 and both slices have minimum 11.0; Info.plist `OGBuildClass` modern, `OGMinOS` 11.0 | verified |
| R3 | macOS unit tests and UI audit on the release build | 56 of 56 (`cargo-test.txt`); UI audit 57 PASS, 0 FAIL, with the new typed-minus check (`ui-audit.txt`) | verified |
| R4 | macOS signing: Developer ID on every format, PACE on the AAX | `signing-check.txt`, checked on the files unpacked from the installer; `wraptool verify` passes; no AppleDouble entries | verified |
| R5 | macOS installer: signed, notarised, stapled, one choice per format, no Standalone, fixed install locations | `build-pkg.log` (notary status Accepted, stapled, `spctl` "Notarized Developer ID"); Distribution lists vst3, au, clap, lv2, aax, docs; every component has `relocatable="false"` | verified (built and inspected); running the installer is R12 |
| R6 | AAX Validator on the shipped AAX | 6 of 6 PASS (summary kept local in `aax/`). The first attempt had two tests not run because another validator held the port; the rerun passed | verified |
| R7 | Audio Unit: Apple validation and a real host | `auval.txt`: AU VALIDATION SUCCEEDED, component version 1.1.0. Hidden REAPER, `AU: RadarVU (OpenGrid)`, 11 parameters, 9 of 9 PASS (`suite-au.log`, `report-au.md`); REAPER had the 1.1.0 file open (`which-loaded.log`) | verified |
| R8 | VST3 in a real host | The JUCE-hosted audit loaded the VST3 from the installer: audio bit-exact, state round trip, editor recreated (`music-audit.txt`). In REAPER the VST3 run loaded the 1.0.1 copy in `/Library` instead (`which-loaded.log`), so that run was discarded | verified (hosted audit); unverified in REAPER until 1.1.0 is installed system-wide |
| R9 | Windows x64: build, tests, validators, installer | Hosted `windows-2022` runner, rustc 1.100.0, MSVC (`windows/toolchain.txt`). 56 of 56; UI audit 57 PASS, 0 FAIL; pluginval strictness 10 on the VST3: SUCCESS; clap-validator: 0 failed, 1 warning (accepts a random state blob). Installer built with VST3, CLAP and LV2. Not code-signed | verified (build machine) |
| R10 | Linux x86_64: build, tests, validators, archive | Hosted `ubuntu-22.04` runner, glibc 2.35, rustc 1.100.0 (`linux/toolchain.txt`). 56 of 56; UI audit 57 PASS, 0 FAIL; pluginval strictness 10: SUCCESS; clap-validator: 0 failed, 1 warning (same). Archive layout in `linux/archive-contents.txt` | verified (build machine) |
| R11 | Manifest (schema 2) and checksums | Three archives with `os`, `arch`, `min_os`, `build_class`, size and SHA-256 computed from the final files; `shasum -c` passes for all three; macOS `modern` with 11.0 agrees with the binaries | verified |
| R12 | The installers work on a real system | Not run: the macOS installer needs an administrator password, and no Windows or Linux desktop was available | unverified: needs the owner |
| R13 | Dependencies recorded | macOS: JUCE `22c3b22937` (9.0.5 plus three local patches to networking, interprocess and Audio Unit code), GoodLookin DRI `3fe0426`, clap-juce-extensions `6bde108`. Windows and Linux: JUCE `d60b7a7803` (9.0.5, the public commit under those patches), the same GoodLookin DRI and CLAP commits | verified |

## Found on the way

- **Windows link error:** the Rust library needs the `synchronization` import library with the current Rust. Fixed in `CMakeLists.txt`.
- **Typographic minus in a typed value:** it was read from a narrow string literal and was dropped, on every system. Fixed in `plugin/PluginProcessor.cpp`; the UI audit now checks it. The check was not run against the old code.
- **AppleDouble entries in the installer:** `pkgbuild` stored macOS's provenance attribute as `._` files. The first notarised installer was rejected by the script's own check; the component packages are now cleaned (`installer/strip_appledouble.py`).
- **REAPER and system copies:** REAPER 7.80 loads the VST3 in `/Library` in preference to one in the user folder, so the VST3 host run of 2026-11-17 (ledger M9, "this build") very likely tested 1.0.1 as well. That row is corrected.

## Not done, with reasons

- Pro Tools was not run again on the 1.1.0 AAX. The Pro Tools run of 2026-11-27 used the same code except the true-peak fix and the typed-minus fix; the AAX Validator passes on the shipped file.
- Windows on ARM, Linux on ARM and AAX for Windows are not built.
- Real music: the host audits used the 3 s test signal the REAPER suite renders.
