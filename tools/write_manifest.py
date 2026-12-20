#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Writes opengrid-manifest.json (schema 2, the format the Plugin Manager reads) for the installers in a
release folder: the macOS .pkg, and the Windows setup and Linux tarball when they are there.
Usage: write_manifest.py <release-dir> <version> <macOS min_os>"""
import hashlib, json, os, sys, datetime
d, version, min_os = sys.argv[1:4]


def archive(name, **fields):
    path = os.path.join(d, name)
    if not os.path.exists(path):
        return []
    return [{**fields, "name": name, "size": os.path.getsize(path),
             "sha256": hashlib.sha256(open(path, "rb").read()).hexdigest()}]


def installs(formats):
    ext = {"au": "component", "aax": "aaxplugin"}
    return [{"format": f, "path": f"{folder}/RadarVU.{ext.get(f, f)}"} for f, folder in formats]


mac = [("vst3", "Library/Audio/Plug-Ins/VST3"), ("au", "Library/Audio/Plug-Ins/Components"),
       ("clap", "Library/Audio/Plug-Ins/CLAP"), ("lv2", "Library/Audio/Plug-Ins/LV2"),
       ("aax", "Library/Application Support/Avid/Audio/Plug-Ins")]
manifest = {
    "schema": 2, "plugin": "RadarVU", "version": version,
    "released": datetime.date.today().isoformat(),
    "highlights": [
        "Faster metering and drawing with the same audio and the same pixels: meter engine about 2x, radar about 6x, spectrum about 3x faster",
        "Idle editor CPU at 30 Hz drops from about 24% to 2%",
        "No parameter, format ID, saved state, display string, layout or control changed",
        "macOS universal installer (VST3, Audio Unit, CLAP, LV2, AAX); Windows and Linux builds (VST3, CLAP, LV2)"],
    "archives":
        archive(f"RadarVU-{version}-macos.pkg", os="macos", arch=["universal"], min_os=min_os,
                build_class="modern" if tuple(int(x) for x in min_os.split(".")) >= (11, 0) else "legacy",
                installs=installs(mac))
        + archive(f"RadarVU-{version}-windows-x64-setup.exe", os="windows", arch=["x64"], min_os="10.0", build_class="modern",
                  installs=installs([(f, f"Common Files/{f.upper()}") for f in ("vst3", "clap", "lv2")]))
        + archive(f"RadarVU-{version}-linux-x86_64.tar.gz", os="linux", arch=["x86_64"], min_os="2.35", build_class="modern",
                  installs=installs([(f, f"usr/lib/{f}") for f in ("vst3", "clap", "lv2")]))}
# Field order the Plugin Manager documents: os, arch, min_os, build_class, name, size, sha256, installs.
order = ["os", "arch", "min_os", "build_class", "name", "size", "sha256", "installs"]
manifest["archives"] = [{k: a[k] for k in order} for a in manifest["archives"]]
json.dump(manifest, open(os.path.join(d, "opengrid-manifest.json"), "w"), indent=2)
for a in manifest["archives"]:
    print("manifest:", a["name"], a["sha256"])
