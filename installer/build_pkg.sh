#!/bin/bash
# SPDX-License-Identifier: MIT
# Signs the RadarVU macOS bundles and builds the signed, notarised installer RadarVU-<version>-macos.pkg
# (one choice per format), following the wiki's Make-Plugin-Release Steps 4.2, 5.1 and 5.2.
# Run installer/build_macos.sh first (it builds the universal bundles with OpenPluginSDK and stamps the build class).
# The result is staged in dist/release-<version>/macos; it is copied to "Release Binaries" only after the
# user approves, and RELEASE-READY and the upload are the user's.
#   SKIP_SIGN=1 reuses bundles already signed in the build tree
set -euo pipefail
export COPYFILE_DISABLE=1
cd "$(dirname "$0")/.."
ROOT=$PWD
VERSION=$(sed -n 's/^version = "\([0-9.]*\)".*/\1/p' plugin/Cargo.toml | head -1)
BUILD=${BUILD:-build/release-macos}
ART="$ROOT/$BUILD/bundles"
OUT="$ROOT/dist/release-$VERSION/macos"
APP_ID=${RADARVU_APP_ID:-"Developer ID Application: Marcos Deida (ZQYU67JUBH)"}
INSTALLER_ID=${RADARVU_INSTALLER_ID:-"Developer ID Installer: Marcos Deida (ZQYU67JUBH)"}
PACE_ACCOUNT=${RADARVU_PACE_ACCOUNT:-mistamin}
AAX_WCGUID=${RADARVU_AAX_WCGUID:-"77661BB0-D60F-11F1-804C-005056928F3B"}
SKILL_DIR=${SKILL_DIR:-"/Volumes/Developer/Skills/Make-Plugin-Release"}
PKG="RadarVU-$VERSION-macos.pkg"

if [ "${SKIP_SIGN:-0}" = 1 ]; then
  echo "==> Reusing the bundles signed by the previous run (SKIP_SIGN=1)"
  for b in "$ART/RadarVU.vst3" "$ART/RadarVU.component" "$ART/RadarVU.clap" "$ART/RadarVU.aaxplugin"; do
    codesign --verify --deep --strict "$b"
  done
else
echo "==> Sign bundles (Developer ID, hardened runtime, timestamp)"
for b in "$ART/RadarVU.vst3" "$ART/RadarVU.component" "$ART/RadarVU.clap"; do
  codesign --force --deep --timestamp --options runtime --sign "$APP_ID" "$b"
  codesign --verify --deep --strict --verbose=2 "$b"
done
find "$ART/RadarVU.lv2" -type f \( -name '*.dylib' -o -name '*.so' \) -print0 | while IFS= read -r -d '' f; do
  codesign --force --timestamp --options runtime --sign "$APP_ID" "$f"
  codesign --verify --strict --verbose=2 "$f"
done
echo "==> AAX: Developer ID, then PACE Eden signature"
"$SKILL_DIR/scripts/sign_aax.sh" "$ART/RadarVU.aaxplugin" "$AAX_WCGUID" "$PACE_ACCOUNT" "$APP_ID"

fi

rm -rf "$OUT"; mkdir -p "$OUT/work"

echo "==> Manual and licence texts"
DOCS="$OUT/work/docs"
mkdir -p "$DOCS/Licenses" "$DOCS/Manual/images"
cp -R Licenses/third-party "$DOCS/Licenses/third-party"
cp LICENSE BINARY_LICENSE.txt THIRD_PARTY_LICENSES.md CHANGELOG.md "$DOCS/Licenses/"
python3 tools/build_user_manual.py
cp output/pdf/RadarVU-User-Manual.pdf docs/USER_MANUAL.md "$DOCS/Manual/"
cp docs/images/*.png "$DOCS/Manual/images/"

echo "==> Component packages"
# id | title | source | folder it is installed into
COMPONENTS=(
  "vst3|VST3|$ART/RadarVU.vst3|/Library/Audio/Plug-Ins/VST3"
  "au|Audio Unit|$ART/RadarVU.component|/Library/Audio/Plug-Ins/Components"
  "clap|CLAP|$ART/RadarVU.clap|/Library/Audio/Plug-Ins/CLAP"
  "lv2|LV2|$ART/RadarVU.lv2|/Library/Audio/Plug-Ins/LV2"
  "aax|AAX (Pro Tools)|$ART/RadarVU.aaxplugin|/Library/Application Support/Avid/Audio/Plug-Ins"
  "docs|Manual and licences|$DOCS|/Library/Application Support"
)
DIST="$OUT/work/distribution.xml"
{
  echo '<?xml version="1.0" encoding="utf-8"?>'
  echo '<installer-gui-script minSpecVersion="2">'
  echo "  <title>RadarVU $VERSION</title>"
  echo '  <license file="BINARY_LICENSE.txt"/>'
  echo '  <options customize="always" require-scripts="false" hostArchitectures="arm64,x86_64"/>'
  echo '  <domains enable_anywhere="false" enable_currentUserHome="false" enable_localSystem="true"/>'
  echo '  <volume-check><allowed-os-versions><os-version min="11.0"/></allowed-os-versions></volume-check>'
  echo '  <choices-outline>'
  for c in "${COMPONENTS[@]}"; do echo "    <line choice=\"${c%%|*}\"/>"; done
  echo '  </choices-outline>'
} > "$DIST"
for c in "${COMPONENTS[@]}"; do
  IFS='|' read -r id title src dest <<< "$c"
  stage="$OUT/work/root-$id"; mkdir -p "$stage"
  name=$(basename "$src"); [ "$id" = docs ] && name=RadarVU
  ditto "$src" "$stage/$name"
  find "$stage" \( -name '._*' -o -name '.DS_Store' \) -delete
  # A bundle must be installed where the package says, not over a copy macOS finds elsewhere on the disk.
  pkgbuild --analyze --root "$stage" "$OUT/work/$id.plist" > /dev/null
  python3 - "$OUT/work/$id.plist" <<'PY'
import plistlib, sys
p = sys.argv[1]; items = plistlib.load(open(p, "rb"))
for item in items: item["BundleIsRelocatable"] = False
plistlib.dump(items, open(p, "wb"))
PY
  pkgbuild --root "$stage" --component-plist "$OUT/work/$id.plist" --identifier "com.opengrid.radarvu.$id" \
    --version "$VERSION" --install-location "$dest" "$OUT/work/$id.pkg" > /dev/null
  # pkgbuild stores macOS's protected provenance attribute as "._" entries; take them out again.
  python3 installer/strip_appledouble.py "$OUT/work/$id.pkg"
  {
    echo "  <choice id=\"$id\" title=\"$title\"><pkg-ref id=\"com.opengrid.radarvu.$id\"/></choice>"
    echo "  <pkg-ref id=\"com.opengrid.radarvu.$id\" version=\"$VERSION\">$id.pkg</pkg-ref>"
  } >> "$DIST"
done
echo '</installer-gui-script>' >> "$DIST"

echo "==> Installer: build, sign, notarise, staple"
mkdir -p "$OUT/work/resources" "$OUT/release"
cp BINARY_LICENSE.txt "$OUT/work/resources/"
productbuild --distribution "$DIST" --package-path "$OUT/work" --resources "$OUT/work/resources" "$OUT/work/unsigned.pkg"
productsign --timestamp --sign "$INSTALLER_ID" "$OUT/work/unsigned.pkg" "$OUT/release/$PKG"
xcrun notarytool submit "$OUT/release/$PKG" --keychain-profile AC_NOTARY --wait
xcrun stapler staple "$OUT/release/$PKG"
spctl --assess --type install -v "$OUT/release/$PKG"
pkgutil --expand "$OUT/release/$PKG" "$OUT/work/expanded"
for payload in "$OUT/work/expanded"/*.pkg/Payload; do
  if gzip -dc "$payload" | cpio -t 2>/dev/null | grep -E '(^|/)\._|\.DS_Store'; then echo "AppleDouble files in $payload" >&2; exit 1; fi
done

echo "==> Manifest"
python3 tools/write_manifest.py "$OUT/release" "$VERSION" 11.0
(cd "$OUT/release" && shasum -a 256 "$PKG" > "$PKG.sha256")
echo "done: $OUT/release"
