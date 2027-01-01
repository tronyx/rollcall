#!/usr/bin/env python3
"""The slicers' generic filament presets for Bambu Lab printers, as Rollcall's data.

Rollcall fills in a stand-alone filament profile from these, so nothing is
downloaded while it runs. Run this on a checkout of each slicer's release and
look over the changes:

    git clone --depth 1 -b v02.09.02.65 https://github.com/bambulab/BambuStudio
    git clone --depth 1 -b v2.5.5 https://github.com/OrcaSlicer/OrcaSlicer
    python3 scripts/slicer-presets.py BambuStudio OrcaSlicer

It writes frontend/src/lib/slicer-data/bambu.json and orca.json. The same
checkouts always give the same files. It only reads the slicers' files: none
of their code runs.
"""

import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "frontend" / "src" / "lib" / "slicer-data"

# The generic presets for Rollcall's materials (MATERIALS in
# frontend/src/lib/util/slicer.ts).
GENERICS = [
    "Generic ABS", "Generic ASA", "Generic HIPS", "Generic PA", "Generic PA-CF",
    "Generic PC", "Generic PETG", "Generic PETG-CF", "Generic PLA",
    "Generic PLA Silk", "Generic PLA-CF", "Generic PVA", "Generic TPU",
]
# What says which preset it is. A profile made from it has its own.
IDENTITY = {
    "type", "name", "inherits", "include", "from", "instantiation", "version",
    "description", "setting_id", "filament_id", "filament_settings_id",
    "filament_vendor", "compatible_printers", "compatible_printers_condition",
    "compatible_prints", "compatible_prints_condition",
}


def read_presets(profiles):
    """Every filament preset for Bambu Lab printers, by its name."""
    listed = json.loads((profiles / "BBL.json").read_text(encoding="utf-8-sig"))
    presets = {}
    for entry in listed["filament_list"]:
        file = profiles / "BBL" / entry["sub_path"]
        presets[entry["name"]] = json.loads(file.read_text(encoding="utf-8-sig"))
    return presets


def resolve(presets, name, seen=()):
    """A preset with everything it takes from its parent and its includes."""
    if name in seen:
        sys.exit(f"{name} builds on itself.")
    if name not in presets:
        sys.exit(f"{seen[-1]} builds on {name}, which isn't there.")
    preset = presets[name]
    out = {}
    if preset.get("inherits"):
        out.update(resolve(presets, preset["inherits"], (*seen, name)))
    for part in preset.get("include", []):
        out.update(resolve(presets, part, (*seen, name)))
    out.update(preset)
    return out


def settings(source):
    """From PrintConfig.cpp: the settings there are, and the ones with a value
    for each type of extruder."""
    known = set(re.findall(r'\badd(?:_nullable)?\(\s*"(\w+)"', source))
    block = re.search(r"filament_options_with_variant\s*=\s*\{(.*?)\};", source, re.S)
    if not known or not block:
        sys.exit("PrintConfig.cpp isn't laid out as this script expects.")
    code = re.sub(r"//.*", "", block[1])
    per_variant = set(re.findall(r'"(\w+)"', code))
    # The filament's retraction settings are added in a loop, not by name.
    return known | per_variant, per_variant


def release(checkout):
    """The release as a preset's version: 2.9.2.0 for 02.09.02.65."""
    text = (checkout / "version.inc").read_text(encoding="utf-8")
    found = re.search(r'set\(SoftFever_VERSION "([\d.]+)', text) or re.search(
        r'set\(SLIC3R_VERSION "([\d.]+)', text
    )
    if not found:
        sys.exit(f"No version in {checkout / 'version.inc'}.")
    return ".".join(str(int(n)) for n in found[1].split(".")[:3]) + ".0"


def build(checkout, slicer):
    source = checkout / "src" / "libslic3r" / "PrintConfig.cpp"
    known, per_variant = settings(source.read_text(encoding="utf-8"))
    presets = read_presets(checkout / "resources" / "profiles")

    picked, dropped = [], set()
    for name in sorted(presets):
        if re.sub(r" @.*", "", name) not in GENERICS:
            continue
        if str(presets[name].get("instantiation")).lower() != "true":
            continue
        full = resolve(presets, name)
        variants = len(full["filament_extruder_variant"])
        values = {}
        for key, value in full.items():
            if key in IDENTITY:
                continue
            if key not in known:
                dropped.add(key)
                continue
            value = value if isinstance(value, list) else [value]
            if not value or not all(isinstance(v, str) for v in value):
                sys.exit(f"{name}: {key} isn't a list of text.")
            # The slicer fills a short list from the preset's parent. A
            # stand-alone profile has none, so its lists are complete.
            if key in per_variant:
                value = (value + [value[-1]] * variants)[:variants]
            values[key] = value
        picked.append((name, sorted(full["compatible_printers"]), values))

    seen = set()
    for name, printers, _ in picked:
        for printer in printers:
            pair = (re.sub(r" @.*", "", name), printer)
            if pair in seen:
                sys.exit(f"Two presets of {pair[0]} are for the {printer}.")
            seen.add(pair)

    # Most presets share most of their values, so each one is written once.
    settings_used = sorted({(k, tuple(v)) for _, _, vs in picked for k, v in vs.items()})
    index = {s: i for i, s in enumerate(settings_used)}
    print(f"{checkout.name}: {len(picked)} presets, {len(settings_used)} settings")
    print(f"  left out, not settings: {', '.join(sorted(dropped)) or 'none'}")
    return {
        "slicer": slicer,
        "version": release(checkout),
        "perVariant": sorted(per_variant),
        "settings": [[k, list(v)] for k, v in settings_used],
        "presets": [
            [name, printers, sorted(index[(k, tuple(v))] for k, v in values.items())]
            for name, printers, values in picked
        ],
    }


def write(data, file):
    """JSON with one setting and one preset on a line, so a change is easy to read."""
    def line(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    def rows(items):
        return "[\n" + ",\n".join(line(i) for i in items) + "\n]"

    text = ",\n".join(
        f"{line(key)}:{rows(value) if key in ('settings', 'presets') else line(value)}"
        for key, value in data.items()
    )
    file.write_bytes(("{\n" + text + "\n}\n").encode("utf-8"))


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    OUT.mkdir(parents=True, exist_ok=True)
    for checkout, name in zip(sys.argv[1:], ("bambu", "orca")):
        write(build(pathlib.Path(checkout), name), OUT / f"{name}.json")


if __name__ == "__main__":
    main()
