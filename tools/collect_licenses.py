#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Writes Licenses/third-party/Rust-crates-LICENSES.txt: the licence files of every Rust crate the
plug-in depends on, on any platform cargo resolves for and including build-time helpers, as each crate ships them.
Run it from the repository root after scripts/sdk_env.sh, whenever plugin/Cargo.lock changes.
Usage: collect_licenses.py [version]"""
import json, pathlib, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--manifest-path", str(root / "plugin/Cargo.toml")],
                                 check=True, capture_output=True, text=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
# Everything reached through normal dependencies (no dev dependencies).
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
linked, todo = set(), [meta["resolve"]["root"]]
while todo:
    node = todo.pop()
    if node in linked:
        continue
    linked.add(node)
    todo += [d["pkg"] for d in nodes[node]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
# Our own crates and the SDK's have their licence in this folder already.
ours = ("radarvu", "radarvu_dsp", "openplugin", "goodlookindri")
crates = sorted((packages[i] for i in linked if not packages[i]["name"].startswith(ours)), key=lambda p: p["name"])
version = sys.argv[1] if len(sys.argv) > 1 else packages[meta["resolve"]["root"]]["version"]
out = [f"Licences of the Rust crates RadarVU {version} depends on (every platform; build-time helpers included).",
       "Each crate is offered under the licences named; the texts below are the ones each crate ships.", ""]
for p in crates:
    out += ["=" * 78, f"{p['name']} {p['version']}  ({p['license']})", "=" * 78]
    folder = pathlib.Path(p["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE")))
    if not files:
        out += [f"(the crate ships no licence file; its manifest names: {p['license']})", ""]
    for f in files:
        out += [f"--- {f.name} ---", f.read_text(errors="replace").rstrip(), ""]
target = root / "Licenses/third-party/Rust-crates-LICENSES.txt"
target.write_text("\n".join(out) + "\n")
print(f"{target}: {len(crates)} crates:", ", ".join(p["name"] for p in crates))
