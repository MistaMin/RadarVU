#!/bin/bash
# SPDX-License-Identifier: MIT
# Builds and tests RadarVU for macOS (universal arm64 + x86_64) with OpenPluginSDK's build script:
# VST3, AU, CLAP, LV2 and AAX, and stamps the build class (modern, macOS 11.0) into each bundle. The
# bundles are signed ad hoc here; installer/build_pkg.sh signs them with the Developer ID (the AAX
# with PACE too) and builds the notarised installer package.
#   VST3_SDK, AU_SDK   checkouts of the VST3 SDK and Apple's AudioUnitSDK (required)
#   AAX_SDK            Avid's AAX SDK (default ../aax-sdk-2-8-1; without it AAX is left out)
#   OPENPLUGIN_SDK     the OpenPluginSDK checkout (default: found by scripts/sdk_env.sh)
set -euo pipefail
export COPYFILE_DISABLE=1
cd "$(dirname "$0")/.."
ROOT=$PWD
export PATH="/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
. scripts/sdk_env.sh
VERSION=$(sed -n 's/^version = "\([0-9.]*\)".*/\1/p' plugin/Cargo.toml | head -1)
BUILD=${BUILD:-build/release-macos}
OUT="$ROOT/$BUILD/bundles"
AAX_SDK=${AAX_SDK:-"$ROOT/../aax-sdk-2-8-1"}
: "${VST3_SDK:?set VST3_SDK to a VST3 SDK checkout}" "${AU_SDK:?set AU_SDK to an AudioUnitSDK checkout}"
FORMATS=clap,lv2,vst3,au
[ -f "$AAX_SDK/Interfaces/AAX.h" ] && FORMATS=$FORMATS,aax

echo "==> RadarVU $VERSION on OpenPluginSDK $(git -C "$SDK_DIR" rev-parse --short HEAD 2>/dev/null || echo '?'): tests"
cargo test --release --manifest-path dsp/Cargo.toml 2>&1 | grep -E "^test result|FAILED|panicked" || true
cargo test --release --manifest-path plugin/Cargo.toml 2>&1 | grep -E "^test result|FAILED|panicked" || true
cargo test --release --manifest-path dsp/Cargo.toml > /dev/null 2>&1 || { echo "engine tests failed" >&2; exit 1; }
cargo test --release --manifest-path plugin/Cargo.toml > /dev/null 2>&1 || { echo "plugin tests failed" >&2; exit 1; }

echo "==> Build $FORMATS (universal)"
rm -rf "$OUT"
"$SDK_DIR/scripts/build_plugin.sh" --manifest-path plugin/Cargo.toml --name RadarVU \
  --bundle-id com.opengrid.radarvu --manufacturer OpenGrid --version "$VERSION" \
  --ttl-bin radarvu-lv2-ttl --editor --aax-pages --formats "$FORMATS" \
  --archs universal --deployment-target 11.0 \
  --vst3-sdk "$VST3_SDK" --au-sdk "$AU_SDK" --aax-sdk "$AAX_SDK" \
  --out "$OUT" --work-dir "$ROOT/$BUILD/work"

# Mark the build class and minimum system in each bundle's Info.plist, then seal the bundle again
# (ad hoc): the mark changes a sealed file.
STAMP=${STAMP_TOOL:-"$ROOT/tools/stamp_build_class.sh"}
for b in "$OUT"/RadarVU.vst3 "$OUT"/RadarVU.component "$OUT"/RadarVU.clap "$OUT"/RadarVU.aaxplugin; do
  [ -d "$b" ] || continue
  "$STAMP" "$b" modern 11.0
  codesign --force --deep --sign - "$b"
done
ls -d "$OUT"/RadarVU.*
echo "done: $OUT"
