#!/usr/bin/env python3
"""Compare v2.0.0 and v2.0.1 identity evidence; print what differs once the version fields are
normalised. Exit 0 when the version is the only difference.

Usage: compare_identity.py <dir with identity-2.0.0.json identity-2.0.1.json
                                scan-2.0.0/ scan-2.0.1/>
"""
import difflib, json, os, sys

# The AU component version encodes major.minor.patch in hex: 2.0.0 = 0x20000, 2.0.1 = 0x20001.
AU_VERSIONS = {"2.0.0": 131072, "2.0.1": 131073}


def normalise_extract(d, version):
    d["au"]["AudioComponents"][0]["version"] = "AU-VERSION"
    for fmt in d:
        for k in ("CFBundleShortVersionString", "CFBundleVersion"):
            d[fmt][k] = "VERSION"
    d["lv2"]["comment"] = ["VERSION"]
    d["lv2"]["minorVersion"] = ["MAJOR.MINOR"]
    d["lv2"]["microVersion"] = ["PATCH"]
    return d


def normalise_scan(d, fmt, version):
    d["source"]["path"] = "PATH"
    d["plugin"]["version"] = "VERSION"
    if fmt == "au":
        assert d["plugin"]["ids"]["au"]["version"] == AU_VERSIONS[version], (d["plugin"]["ids"]["au"]["version"], version)
        d["plugin"]["ids"]["au"]["version"] = "AU-VERSION"
    return d


def main():
    base = sys.argv[1]
    rc = 0
    a = normalise_extract(json.load(open(os.path.join(base, "identity-2.0.0.json"))), "2.0.0")
    b = normalise_extract(json.load(open(os.path.join(base, "identity-2.0.1.json"))), "2.0.1")
    sa, sb = json.dumps(a, indent=2, sort_keys=True), json.dumps(b, indent=2, sort_keys=True)
    print("== identities (plists + LV2), versions normalised ==")
    if sa == sb:
        print("IDENTICAL")
    else:
        rc = 1
        print("".join(difflib.unified_diff(sa.splitlines(True), sb.splitlines(True), "2.0.0", "2.0.1")))
    for fmt in ("clap", "vst3", "au", "aax"):
        fa = os.path.join(base, "scan-2.0.0", f"radarvu.{fmt}.manifest.json")
        fb = os.path.join(base, "scan-2.0.1", f"radarvu.{fmt}.manifest.json")
        da = normalise_scan(json.load(open(fa)), fmt, "2.0.0")
        db = normalise_scan(json.load(open(fb)), fmt, "2.0.1")
        sa, sb = json.dumps(da, indent=2, sort_keys=True), json.dumps(db, indent=2, sort_keys=True)
        print(f"== openplugin-port scan {fmt}, versions normalised ==")
        if sa == sb:
            print("IDENTICAL")
        else:
            rc = 1
            print("".join(difflib.unified_diff(sa.splitlines(True), sb.splitlines(True), "2.0.0", "2.0.1")))
    return rc


if __name__ == "__main__":
    sys.exit(main())
