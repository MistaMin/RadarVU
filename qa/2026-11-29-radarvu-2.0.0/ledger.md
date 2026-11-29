# RadarVU 2.0.0 release ledger (2026-11-29)

Source of scope: the owner's release request of 2026-11-29 (wiki Make-Plugin-Release), with these decisions: version 2.0.0, 1.1.0 is skipped, Windows and Linux built with GitHub Actions. Kept from the 1.1.0 release: no Standalone in the installers, the Windows installer is not code-signed. Every binary is built from commit `d1251d9` (`source-revision.txt`) with OpenPluginSDK `247999b`. The port itself is in `qa/2026-11-28-rust-port/ledger.md` (P1 to P20); the code has not changed since those checks, only texts.

Summary: 10 rows verified, 4 unverified (R8, R9, R13, R14), 0 failed. Exceptions: none new (`exceptions.txt` is the port's file).

| ID | Item | Evidence | Status |
|---|---|---|---|
| R1 | Version 2.0.0 in the build, manual, changelog, README and release notes | Bundles report 2.0.0 (`signing-check.txt`); manual PDF rebuilt and pages viewed; the changelog marks 1.1.0 as not released | verified |
| R2 | macOS: formats built, universal, minimum macOS 11.0, build class `modern` | VST3, AU, CLAP, LV2, AAX. `lipo`: x86_64 and arm64, both slices minimum 11.0; Info.plist `OGBuildClass` modern, `OGMinOS` 11.0 (`signing-check.txt`). No Standalone: the port has none | verified |
| R3 | macOS tests on the release build | 92 of 92: engine 60, plug-in 32 (`build-macos.log`). The SDK's full tier (lint, clippy, soak over 24 seeds, fuzz) passed on the port commit (`../2026-11-28-rust-port/test-tier-full.txt`) and was not repeated | verified |
| R4 | macOS signing: Developer ID on every format, PACE on the AAX | `signing-check.txt`, checked on the files unpacked from the installer; `wraptool verify`: signature verified, product RadarVU; no AppleDouble entries | verified |
| R5 | macOS installer: signed, notarised, stapled, one choice per format, fixed install locations | `build-pkg.log` (notary status Accepted, no issues in Apple's log; stapled; `spctl` "Notarized Developer ID"); choices vst3, au, clap, lv2, aax, docs; every component `relocatable="false"` | verified (built and inspected); running the installer is R13 |
| R6 | Validators on the shipped macOS files | clap-validator 0.4.1: 34 passed, 0 failed, 0 warnings, 10 skipped (`validators/clap-validator.txt`). The first run (`clap-validator-run1.txt`) had one warning, a 2.17x timing ratio in the denormal test with the machine under load; the test alone then passed 6 of 6. VST3 SDK validator: 47 of 47. pluginval strictness 10 on the VST3: SUCCESS (GUI tests skipped). auval: AU VALIDATION SUCCEEDED, component version 2.0.0 | verified |
| R7 | AAX Validator on the shipped AAX | 6 of 6 PASS (`aax-validate.log`; summary kept local in `aax/`). The first attempt (`aax-validate-run1.log`) had two tests not run because another validator held the port | verified |
| R8 | Audio Unit in a real host, shipped file | REAPER 7.80 loaded the 1.0.1 copy in `/Library` on both attempts (`which-loaded-au.log`), so both runs are discarded (`suite-au-discarded-loaded-1.0.1.log`; `suite-au.log` is the second, also discarded). The shipped file is registered as 2.0.0, instantiates and initialises in a plain process (`au-load-check.txt`), and the ad-hoc build of the same code passed 9 of 9 in REAPER on 2026-11-28 | unverified on the shipped file |
| R9 | VST3, LV2 and AAX in a real host | VST3: validators only; REAPER prefers the `/Library` copy. LV2: no host run. AAX: Pro Tools was not run; opening 1.x Pro Tools sessions is untested | unverified |
| R10 | CLAP in a real host, shipped file | Hidden REAPER 7.80, `CLAP: RadarVU (OpenGrid)`, 11 parameters, 9 of 9 PASS (`suite-clap.log`, `report-clap.md`); REAPER had the shipped file open (`which-loaded-clap.log`) | verified |
| R11 | Windows x64: build, tests, validators, installer | Hosted `windows-2022` runner, rustc 1.100.1, MSVC (`windows/toolchain.txt`), run 46207063570. 92 of 92; clap-validator: 33 passed, 0 failed, 0 warnings, 11 skipped; VST3 SDK validator 47 of 47; pluginval strictness 10: SUCCESS. Installer with VST3, CLAP and LV2. Not code-signed | verified (build machine) |
| R12 | Linux x86_64: build, tests, validators, archive | Hosted `ubuntu-22.04` runner, glibc 2.35, rustc 1.100.1 (`linux/toolchain.txt`), same run. 92 of 92; clap-validator: 34 passed, 0 failed, 0 warnings, 10 skipped; VST3 SDK validator 47 of 47; pluginval strictness 10: SUCCESS. Archive layout in `linux/archive-contents.txt` | verified (build machine) |
| R13 | The installers work on a real system | Not run: the macOS installer needs an administrator password, and no Windows or Linux desktop was available | unverified: needs the owner |
| R14 | A project made with 1.x opens in a host with 2.0.0 | Not run (port ledger P5). 1.x states load in the automated tests | unverified |
| R15 | Manifest (schema 2) and checksums | Three archives with `os`, `arch`, `min_os`, `build_class`, size and SHA-256 computed from the final files; `shasum -c` passes for all three; macOS `modern` with 11.0 agrees with the binaries | verified |

## Found on the way

- **`scripts/sdk_env.sh` rewrites the cargo configuration on every call.** A `cargo_sdk` call without `OPENPLUGIN_SDK` during the first macOS build pointed cargo at another checkout of the same SDK commit. That build was stopped and repeated from the start with the pinned checkout.
- **REAPER and duplicate Audio Units:** with 1.0.1 in `/Library` and 2.0.0 in the user folder, REAPER loaded the user copy on 2026-11-28 and the `/Library` copy on 2026-11-29. A host run of a format that is also installed system-wide must be checked with `lsof` every time.
- A pluginval run meant for the shipped LV2 scanned the system LV2 folder, where 1.0.1 is installed. Discarded.

## Not done, with reasons

- Pro Tools was not run: installing the AAX needs an administrator password.
- The frame rate in a visible host window was not measured; hosts were hidden.
- No bench baseline (`plugin/bench/baseline.json`): it needs a quiet machine.
- Windows on ARM, Linux on ARM and AAX for Windows are not built.
