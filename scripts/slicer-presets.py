#!/usr/bin/env python3
"""The slicers' filament presets, as Rollcall's data.

Rollcall makes its slicer profiles from these, so nothing is downloaded while
it runs. Run this on a checkout of each slicer's release and a copy of the
Open Filament Database, and look over the changes:

    git clone --depth 1 -b v02.09.02.65 https://github.com/bambulab/BambuStudio
    git clone --depth 1 -b v2.5.5 https://github.com/OrcaSlicer/OrcaSlicer
    curl -LO https://api.openfilamentdatabase.org/json/all.json.gz
    python3 scripts/slicer-presets.py BambuStudio OrcaSlicer all.json.gz

It writes these in frontend/src/lib/slicer-data. The same input always gives
the same files. It only reads the slicers' files: none of their code runs.

- bambu.json and orca.json: each slicer's generic presets for Bambu Lab
  printers, complete.
- brands.json: what the brands' own presets set themselves, for Bambu Lab
  printers and for any printer.
"""

import gzip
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
# The parts of the files with a line for each item.
ROWS = {"settings", "presets", "fastest", "products", "links"}
# What says which preset it is. A profile made from it has its own.
IDENTITY = {
    "type", "name", "inherits", "include", "from", "instantiation", "version",
    "description", "setting_id", "filament_id", "filament_settings_id",
    "filament_vendor", "compatible_printers", "compatible_printers_condition",
    "compatible_prints", "compatible_prints_condition",
}
# What Rollcall takes from a brand's own preset, in groups: when it sets one of
# a group, the others are as the preset has them. The rest of a preset depends
# on the printer.
BRAND_KEYS = [
    ["nozzle_temperature", "nozzle_temperature_initial_layer"],
    ["textured_plate_temp", "textured_plate_temp_initial_layer",
     "hot_plate_temp", "hot_plate_temp_initial_layer"],
    ["filament_max_volumetric_speed"],
    ["filament_flow_ratio"],
    ["fan_min_speed", "fan_max_speed"],
]
# The filament types of Rollcall's materials, and the others that are one of them.
TYPES = {
    "ABS": "ABS", "ASA": "ASA", "HIPS": "HIPS", "PA": "PA", "PA-CF": "PA-CF",
    "PA6-CF": "PA-CF", "PAHT-CF": "PA-CF", "PC": "PC", "PETG": "PETG",
    "PETG HF": "PETG", "PETG-CF": "PETG-CF", "PLA": "PLA", "PLA Silk": "PLA",
    "PLA-CF": "PLA-CF", "PVA": "PVA", "TPU": "TPU",
}


def read_presets(profiles, folder="BBL"):
    """Every filament preset in one of a slicer's folders, by its name."""
    listed = json.loads((profiles / f"{folder}.json").read_text(encoding="utf-8-sig"))
    presets = {}
    for entry in listed["filament_list"]:
        file = profiles / folder / entry["sub_path"]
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


def product(name):
    """"eSUN PLA+" for "eSUN PLA+ @System"."""
    return re.sub(r"\s*@.*", "", name)


def own_keys(presets, name):
    """What a brand's preset sets itself, and not what it takes from the
    slicer's presets for the material."""
    preset = presets[name]
    parent = preset.get("inherits")
    brands_own = parent and not parent.startswith(("fdm_", "Generic "))
    return set(preset) | (own_keys(presets, parent) if brands_own else set())


def brand_values(full, own):
    """Those settings' values, without the few that aren't numbers."""
    out = {}
    for group in BRAND_KEYS:
        for key in group if own & set(group) else []:
            value = full.get(key)
            value = value if isinstance(value, list) else [value]
            if value and all(re.fullmatch(r"\d+(\.\d+)?", str(v)) for v in value):
                out[key] = value
    return out


def shorten(values):
    """Leaves out what brand-profiles.ts fills in: a first layer like the rest,
    a smooth plate like the textured one, and a value for each type of extruder
    when they're all the same."""
    out = {k: v[:1] if len(set(v)) == 1 else v for k, v in values.items()}
    for key in [k for k in out if k.endswith("_initial_layer")]:
        if out[key] == out.get(key.removesuffix("_initial_layer")):
            del out[key]
    if "textured_plate_temp" in out and out.get("hot_plate_temp") == out["textured_plate_temp"]:
        if out.get("hot_plate_temp_initial_layer") == out.get("textured_plate_temp_initial_layer"):
            out.pop("hot_plate_temp_initial_layer", None)
            del out["hot_plate_temp"]
    return out


def build_brands(bambu, orca, database):
    """The brands' own presets by product, and the fastest speed the slicers
    have for each material on each printer."""
    library = read_presets(orca / "resources" / "profiles", "OrcaFilamentLibrary")
    bambu_own = read_presets(bambu / "resources" / "profiles")
    orca_own = read_presets(orca / "resources" / "profiles")
    found, fastest = {}, {}
    # Bambu Studio first: it has the newest presets for these printers. Two of
    # OrcaSlicer's folders can have a preset of the same name, and each one's
    # presets build on its own.
    for slicer, own, presets in (
        ("bambu", bambu_own, bambu_own),
        ("orca", orca_own, {**library, **orca_own}),
        ("orca", library, library),
    ):
        for name in sorted(own):
            if str(presets[name].get("instantiation")).lower() != "true":
                continue
            full = resolve(presets, name)
            material = TYPES.get(full["filament_type"][0])
            printers = full.get("compatible_printers") or []
            if not material or (own is library and printers):
                continue
            if own is not library and not printers:
                sys.exit(f"{name} is for no printer.")

            variants = full.get("filament_extruder_variant") or ["Direct Drive Standard"]
            speeds = full["filament_max_volumetric_speed"]
            speeds = (speeds + [speeds[-1]] * len(variants))[:len(variants)]
            for printer in printers:
                top = fastest.setdefault((material, printer), {})
                for variant, speed in zip(variants, speeds):
                    if float(speed) > float(top.get(variant, 0)):
                        top[variant] = speed

            if name.startswith("Generic "):
                continue
            values = shorten(brand_values(full, own_keys(presets, name)))
            key = (full["filament_vendor"][0], product(name), material)
            entries = found.setdefault(key, [])
            covered = {p for entry in entries for p in entry[2]}
            left = sorted(set(printers) - covered)
            if values and (left or not printers):
                lists = any(len(v) > 1 for v in values.values())
                entries.append([slicer, name, left, values, variants if lists else []])

    printers = sorted({printer for _, printer in fastest})
    for entries in found.values():
        for entry in entries:
            entry[2] = [printers.index(p) for p in entry[2]]
    products = sorted(key for key, entries in found.items() if entries)
    place = {name: i for i, (_, name, _) in enumerate(products)}
    with gzip.open(database, "rt", encoding="utf-8") as file:
        ofd = json.load(file)
    brands = {b["id"]: b["name"] for b in ofd["brands"]}
    links = set()
    for filament in ofd["filaments"]:
        for slicer in (filament.get("slicer_settings") or {}).values():
            linked = product(slicer.get("profile_name") or "")
            if linked in place:
                links.add((brands[filament["brand_id"]], filament["name"], place[linked]))
    print(f"Brands: {len(products)} products, {len(links)} links")
    return {
        "versions": {"bambu": release(bambu), "orca": release(orca)},
        "database": ofd["version"],
        "printers": printers,
        "fastest": [
            [material, printers.index(printer), top]
            for (material, printer), top in sorted(fastest.items())
        ],
        "products": [[*key, found[key]] for key in products],
        "links": [list(link) for link in sorted(links)],
    }


def write(data, file):
    """JSON with one setting, preset or product on a line, so a change is easy to read."""
    def line(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    def rows(items):
        return "[\n" + ",\n".join(line(i) for i in items) + "\n]"

    text = ",\n".join(
        f"{line(key)}:{rows(value) if key in ROWS else line(value)}"
        for key, value in data.items()
    )
    file.write_bytes(("{\n" + text + "\n}\n").encode("utf-8"))


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    OUT.mkdir(parents=True, exist_ok=True)
    bambu, orca, database = map(pathlib.Path, sys.argv[1:])
    for checkout, name in ((bambu, "bambu"), (orca, "orca")):
        write(build(checkout, name), OUT / f"{name}.json")
    write(build_brands(bambu, orca, database), OUT / "brands.json")


if __name__ == "__main__":
    main()
