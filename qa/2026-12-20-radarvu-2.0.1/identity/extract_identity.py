#!/usr/bin/env python3
"""Extract RadarVU format identities from a set of built bundles (plists + LV2 ttl).

Usage: extract_identity.py <bundles-dir>   (contains RadarVU.vst3, .component, .clap, .lv2, .aaxplugin)
Prints one JSON object per format, with the version fields kept separate so a version bump
can be diffed out.
"""
import json, os, plistlib, re, sys


def plist(path):
    with open(path, "rb") as f:
        return plistlib.load(f)


def bundle_info(bundle, extra=()):
    info = plist(os.path.join(bundle, "Contents", "Info.plist"))
    out = {
        "CFBundleIdentifier": info.get("CFBundleIdentifier"),
        "CFBundleShortVersionString": info.get("CFBundleShortVersionString"),
        "CFBundleVersion": info.get("CFBundleVersion"),
        "OGBuildClass": info.get("OGBuildClass"),
        "OGMinOS": info.get("OGMinOS"),
        "CFBundleExecutable": info.get("CFBundleExecutable"),
    }
    for k in extra:
        out[k] = info.get(k)
    return out


def main():
    d = sys.argv[1]
    result = {}
    vst3 = os.path.join(d, "RadarVU.vst3")
    if os.path.isdir(vst3):
        result["vst3"] = bundle_info(vst3)
    au = os.path.join(d, "RadarVU.component")
    if os.path.isdir(au):
        info = plist(os.path.join(au, "Contents", "Info.plist"))
        auid = []
        for comp in info.get("AudioComponents", []):
            auid.append({
                "type": comp.get("type"), "subtype": comp.get("subtype"),
                "manufacturer": comp.get("manufacturer"), "name": comp.get("name"),
                "factoryFunction": comp.get("factoryFunction"),
                "version": comp.get("version"), "sandboxSafe": comp.get("sandboxSafe"),
            })
        b = bundle_info(au)
        b["AudioComponents"] = auid
        result["au"] = b
    clap = os.path.join(d, "RadarVU.clap")
    if os.path.isdir(clap):
        result["clap"] = bundle_info(clap)
    aax = os.path.join(d, "RadarVU.aaxplugin")
    if os.path.isdir(aax):
        b = bundle_info(aax)
        b["Resources"] = sorted(os.listdir(os.path.join(aax, "Contents", "Resources")))
        result["aax"] = b
    lv2 = os.path.join(d, "RadarVU.lv2")
    if os.path.isdir(lv2):
        man = open(os.path.join(lv2, "manifest.ttl")).read()
        ttl = open(os.path.join(lv2, "RadarVU.ttl")).read()
        result["lv2"] = {
            "uris": sorted(set(re.findall(r"<(urn:[^>]+)>", man))),
            "doap_name": re.findall(r'doap:name "([^"]+)"', ttl),
            "maintainer": re.findall(r'foaf:name "([^"]+)"', ttl),
            "comment": re.findall(r'rdfs:comment "([^"]+)"', ttl),
            "minorVersion": re.findall(r"lv2:minorVersion (\d+)", ttl),
            "microVersion": re.findall(r"lv2:microVersion (\d+)", ttl),
            "symbols": re.findall(r'lv2:symbol "([^"]+)"', ttl),
            "portProperties": re.findall(r'\[ a [^\]]*]', ttl),
        }
    json.dump(result, sys.stdout, indent=2, sort_keys=True)
    print()


if __name__ == "__main__":
    main()
