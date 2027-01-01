#!/usr/bin/env python3
"""Checks that the parts of Rollcall that carry a version all carry the same one.

The Rollcall Connector is released with Rollcall and has Rollcall's version, so a
release raises all of these together:

    backend/Cargo.toml           Rollcall (the version its image is tagged with)
    backend/link/Cargo.toml      the tunnel and discovery, shared with the connector
    backend/connector/Cargo.toml the connector, which tells Rollcall its version
    backend/connector-tray/Cargo.toml
                                 the connector as an app for Windows
    backend/windows-app/Cargo.toml
    backend/windows-tray/Cargo.toml
                                 what the programs for Windows share
    frontend/package.json        Rollcall's web interface
    connector-ui/package.json    the connector's page
    and both package-lock.json files, which repeat their package.json's version
    twice (npm ci doesn't check them)

Run it from anywhere: python3 scripts/versions.py. CI runs it (tests.yml).
"""

import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FILES = [
    "backend/Cargo.toml",
    "backend/link/Cargo.toml",
    "backend/connector/Cargo.toml",
    "backend/connector-tray/Cargo.toml",
    "backend/windows-app/Cargo.toml",
    "backend/windows-tray/Cargo.toml",
    "frontend/package.json",
    "frontend/package-lock.json",
    "connector-ui/package.json",
    "connector-ui/package-lock.json",
]


def versions(path):
    """Each version the file carries, by where in it."""
    text = (ROOT / path).read_text(encoding="utf-8")
    if path.endswith(".toml"):
        return {path: tomllib.loads(text).get("package", {}).get("version")}
    data = json.loads(text)
    found = {path: data.get("version")}
    if path.endswith("package-lock.json"):
        root = data.get("packages", {}).get("", {})
        found[f'{path} packages[""]'] = root.get("version")
    return found


def main():
    found = {}
    for path in FILES:
        found.update(versions(path))
    width = max(map(len, found))
    for path, v in found.items():
        print(f"{path:<{width}}  {v}")
    if None in found.values() or len(set(found.values())) != 1:
        sys.exit("The versions differ (or one is missing); a release raises them all together.")


if __name__ == "__main__":
    main()
