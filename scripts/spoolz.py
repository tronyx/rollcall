#!/usr/bin/env python3
"""Builds backend/data/spoolz.json from a checkout of spoolz
(https://github.com/jtrmal/spoolz, public domain): the weight of each
filament brand's empty spool, to suggest a new spool's empty weight.

    git clone --depth 1 https://github.com/jtrmal/spoolz /tmp/spoolz
    python3 scripts/spoolz.py /tmp/spoolz > backend/data/spoolz.json
"""

import json
import pathlib
import re
import sys

# "Empty spool weight: 163g (averaged up)"; a range like "147g-171g" is left out.
WEIGHT = re.compile(r"empty spool weight\s*:\s*([0-9]+(?:\.[0-9]+)?)\s*g\b(?![ \t]*-)", re.I)
TITLE = re.compile(r'^title\s*=\s*"(.*)"\s*$', re.M)
DRAFT = re.compile(r"^draft\s*=\s*true\s*$", re.M)


def main(root: str) -> None:
    out = {}
    for md in sorted(pathlib.Path(root, "content", "portfolio").glob("*.md")):
        text = md.read_text(encoding="utf-8")
        title = TITLE.search(text)
        weight = WEIGHT.search(text)
        if DRAFT.search(text) or not title or not weight:
            continue
        name = " ".join(title.group(1).split())
        # Two spools under one title weighed differently: number the next.
        n, unique = 2, name
        while unique.lower() in out:
            unique = f"{name} #{n}"
            n += 1
        out[unique.lower()] = {"name": unique, "weight_g": float(weight.group(1))}
    spools = sorted(out.values(), key=lambda s: s["name"].lower())
    json.dump(spools, sys.stdout, indent=1, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main(sys.argv[1])
