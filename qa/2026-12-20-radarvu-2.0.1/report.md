# RadarVU 2.0.1 release QA report (2026-12-20)

Release commit: `aaf76f8a1e08098c04bc77e77a43016d88e68d23` ("Version 2.0.1: faster metering and editor; changelog, README, manual") on branch `release/2.0.1-handover`, OpenPluginSDK `247999b`. Full ledger: [`ledger.md`](ledger.md).

```text
Builds: macOS universal (x86_64 + arm64, minos 11.0, OGBuildClass modern) VST3, AU, CLAP, LV2, AAX from aaf76f8,
        Developer ID signed, PACE-signed AAX, notarised and stapled installer; Windows x64 and Linux x86_64 from
        GitHub Actions run 50678690907 at the same commit
Tests:  full tier on aaf76f8 (T-LINT, T-CLIPPY, T-TEST, T-SOAK, T-FUZZ) PASS; 200-seed soak PASS; T-BENCH skipped
        (no bench baseline)
Checks: 0 FAIL; validators and hosts PASS on the shipped files, except REAPER AU (host prefers the system 2.0.0
        duplicate; see below) and the unverified rows R10, R13, R14
Not done / needs the owner: Pro Tools host run (admin install), running the installers, 1.x project reopen in a host
```

## Checks

| Check | Result | Evidence |
|---|---|---|
| Full tier on `aaf76f8` | **PASS** | `full-tier.txt`, `full-tier.json`, `tier-logs/`: T-LINT, T-CLIPPY, T-TEST (33 tests), T-SOAK (24 seeds), T-FUZZ; T-BENCH skipped (needs `bench/baseline.json`) |
| 200-seed soak on `aaf76f8` | **PASS** | `soak-200.txt`, `soak-200.json`: T-SOAK with `OPENPLUGIN_SOAK_SEEDS=200`, 58.28 s |
| macOS build and tests | **PASS** | `build-macos.log`: 60 engine + 33 plug-in tests; VST3, AU, CLAP, LV2, AAX universal, minos 11.0, no build path leaked, `codesign ok` |
| Bundle metadata | **PASS** | `bundles.txt`: 2.0.1, `modern`, 11.0 in every Info.plist and LV2 ttl; x86_64 + arm64; minos 11.0 |
| Signed and notarised installer | **PASS** | `build-pkg.log`, `signing-check.txt`, `notary-log.json`: notary Accepted (job `df7a090c-...`), stapled, `spctl` Notarized Developer ID, `codesign --verify --deep --strict` on all five formats, PACE `wraptool verify`, 0 AppleDouble entries, 4 `relocatable="false"`, 6 choices |
| Identities vs 2.0.0 (PR-2/PR-3) | **PASS** | `identity/compare.txt` (IDENTICAL after version normalisation), `identity/identity-summary.txt`: CLAP `com.opengrid.radarvu`; VST3 class IDs `ABCDEF019182FAEB4F70477252645655` / `ABCDEF011234ABCD4F70477252645655`; AU `aufx`/`RdVU`/`OpGr` (0x20001); AAX `OpGr`/`RdVU`/`jcbb`/`jccc`; LV2 `urn:opengrid:radarvu`; 8 parameter ids/ranges/order identical |
| `auval` on shipped AU | **PASS** | `auval.txt` + `auval-loaded.txt`: AU VALIDATION SUCCEEDED, Component Version 2.0.1 (0x20001), `auvaltool` loaded the user 2.0.1 component (4,627,792 bytes) |
| AAX Validator on shipped AAX | **PASS** | `aax-validate.log`: 6/6 PASS, one known older-host warning |
| clap-validator on shipped CLAP | **PASS** | `validators/clap-validator.txt`: clap-validator 0.4.1, 44 tests run, 34 passed, 0 failed, 0 warnings, 10 skipped |
| REAPER 7.80 VST3 suite | **PASS** | `reaper-vst3-suite.txt`, `report-vst3.md`, `reaper-vst3-loaded.txt`: 12 parameters, all checks PASS; lsof shows user `RadarVU.vst3` (4,709,504 bytes) |
| REAPER 7.80 CLAP suite | **PASS** | `reaper-clap-suite.txt`, `report-clap.md`, `reaper-clap-loaded.txt`: 11 parameters, all checks PASS; lsof shows user `RadarVU.clap` (4,531,424 bytes) |
| REAPER 7.80 AU suite on shipped 2.0.1 | **BLOCKED by host duplicate** | REAPER resolves the duplicate AU id to `/Library/.../RadarVU.component` (2.0.0, 4,524,432 bytes): `which-loaded-au-reaper-discarded.txt`, `suite-au-discarded-loaded-2.0.0.log` (discarded). Shipped 2.0.1 AU verified with `auval` (above) and `au-host-check.txt`: AudioToolbox host resolves 2.0.1, instantiates/initializes, 8 parameters with 2.0.0 ids, sets/reads Display mode, renders 1 s stereo 48 kHz finite/non-silent, output bit-identical to input (max diff 0), loads the user component. Same AU code passed REAPER AU on 2026-12-20 (`qa/2026-12-20-opt100x/reaper-au-suite.txt`) |
| OpenGrid9 headless LV2 suite | **PASS** | `og9-lv2-suite.txt`, `og9-lv2-report.md`, `og9-lv2-loaded.txt`: 9 parameters, finite/non-silent/deterministic audio, state survives save and reopen; editor/visual SKIPPED (headless); user `RadarVU.lv2/RadarVU.dylib` (4,531,360 bytes) loaded (lilv picked version 0.1 over system 0.0) |
| Pro Tools AAX host | **SKIPPED** | Pro Tools 25.10 needs PACE-signed AAX and an admin install to `/Library/Application Support/Avid/Audio/Plug-Ins`; not granted. AAX Validator 6/6 PASS |
| Windows x64 hosted build | **PASS** | run 50678690907 (`ci-run.json`), `windows/`: 60+33 tests, clap-validator 33 passed / 0 failed / 0 warnings / 11 skipped, VST3 SDK validator 47/47, pluginval strictness 10 SUCCESS, `RadarVU-2.0.1-windows-x64-setup.exe` |
| Linux x86_64 hosted build | **PASS** | same run, `linux/`: 60+33 tests, clap-validator 33 passed / 0 failed / 1 timing warning (`process-audio-denormals` 2.25x) / 10 skipped, VST3 SDK validator 47/47, pluginval strictness 10 SUCCESS, `RadarVU-2.0.1-linux-x86_64.tar.gz` |
| Manifest and checksums | **PASS** | `dist/release-2.0.1/final/opengrid-manifest.json` (schema 2, all three archives, sizes and SHA-256) + manual PDF; `shasum -a 256 -c` OK for all three `.sha256` files |

## Staged release files (`dist/release-2.0.1/final/`)

| File | Bytes | SHA-256 |
|---|---|---|
| `RadarVU-2.0.1-macos.pkg` | 11,279,316 | `e13cea7451d2f7332736e96798af1d525cbc343a1c70435eae37e9a690bca27c` |
| `RadarVU-2.0.1-windows-x64-setup.exe` | 3,373,711 | `c89e37c59ffe9cd9799347110b0ca90c376ce22d267b3dd19519ecd04a207a01` |
| `RadarVU-2.0.1-linux-x86_64.tar.gz` | 7,699,976 | `79aa09e4379e20fab3f8b7b04ac46086b495b7d412976acd6024b703793e1a96` |
| `RadarVU-User-Manual.pdf` | 230,633 | (packaged in git-ignored `output/pdf/`, copied from `tools/build_user_manual.py`) |
| `opengrid-manifest.json` | 2,632 | schema 2, version 2.0.1 |

## Naming notes

- The three `.sha256` files are the originals from `installer/build_pkg.sh` and the CI workflow; `shasum -a 256 -c` passes from `final/`.
- Temporary user plug-in copies under `~/Library/Audio/Plug-Ins/{VST3,Components,CLAP,LV2}` were removed; REAPER plugin caches were restored from backups taken before the runs; `/Library/...` copies were never modified (checked with `shasum`); `AudioComponentRegistrar` was restarted.

## Evidence layout

Under `qa/2026-12-20-radarvu-2.0.1/`: `ledger.md`, `report.md`, `source-revision.txt`, `bundles.txt`, `signing-check.txt`, `notary-log.json`, `build-macos.log`, `build-pkg.log`, `full-tier.txt/.json`, `soak-200.txt/.json`, `tier-logs/`, `identity/` (scripts, JSONs, scans, `compare.txt`, `identity-summary.txt`), `auval.txt`, `auval-loaded.txt`, `au-host-check.c/.txt`, `aax-validate.log` (summary also in git-ignored `aax/`), `validators/clap-validator.txt`, `reaper-{vst3,clap}-suite.txt`, `report-{vst3,clap}.md`, `reaper-{vst3,clap}-loaded.txt`, `suite-au-discarded-loaded-2.0.0.log`, `which-loaded-au-reaper-discarded.txt`, `og9-lv2-*.txt`, `og9-lv2-report.md`, `windows/`, `linux/`, `ci-run.json`.
