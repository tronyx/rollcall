#!/usr/bin/env python3
"""The changelog's unreleased entries, one file per change in changelog.d/.

Each pull request adds its own file there instead of a line under one
Unreleased heading, so pull requests never conflict over CHANGELOG.md and
can merge in any order. changelog.d/README.md says what a file looks like.

    python3 scripts/changelog.py                   the entries, combined
    python3 scripts/changelog.py check             fails on a malformed file
    python3 scripts/changelog.py release 0.8.0 [YYYY-MM-DD]
        puts the entries in CHANGELOG.md under "## 0.8.0 (beta), <date>"
        (today if no date) and deletes their files
"""

import datetime
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FRAGMENTS = ROOT / "changelog.d"
CHANGELOG = ROOT / "CHANGELOG.md"
# Keep a Changelog's sections, in its order.
SECTIONS = ["Added", "Changed", "Deprecated", "Removed", "Fixed", "Security"]


def fragment_files():
    """The entry files, oldest first by the commit that added each one (a
    file not committed yet comes last), then by name."""
    files = [f for f in FRAGMENTS.glob("*.md") if f.name != "README.md"]

    def added(f):
        out = subprocess.run(
            ["git", "log", "--diff-filter=A", "--format=%ct", "-1", "--", str(f)],
            cwd=ROOT, capture_output=True, text=True, check=False,
        ).stdout.strip()
        return (int(out) if out else float("inf"), f.name)

    return sorted(files, key=added)


def parse(text, where):
    """A file's opening paragraph (for a release summary; most have none)
    and its entries by section. An entry is a "- " line; indented lines
    after it (a nested list) belong to it."""
    intro, sections, current = [], {}, None
    for line in text.splitlines():
        if line.startswith("### "):
            current = line[4:].strip()
            if current not in SECTIONS:
                raise ValueError(f"{where}: '### {current}' isn't one of {', '.join(SECTIONS)}")
            sections.setdefault(current, [])
        elif line.startswith("#"):
            raise ValueError(f"{where}: only ### headings, one per section: {line!r}")
        elif current is None:
            if line.startswith(("- ", "  ")):
                raise ValueError(f"{where}: an entry before its ### heading: {line!r}")
            intro.append(line)
        elif line.startswith("- "):
            sections[current].append(line)
        elif line.startswith(" ") and line.strip():
            if not sections[current]:
                raise ValueError(f"{where}: an indented line with no entry above it: {line!r}")
            sections[current][-1] += "\n" + line
        elif line.strip():
            raise ValueError(f"{where}: under a ### heading, each entry is a '- ' line: {line!r}")
    if not any(sections.values()):
        raise ValueError(f"{where}: no entries")
    return "\n".join(intro).strip(), sections


def combined(files):
    """The entries of every file, as the body of one release."""
    intros, merged = [], {s: [] for s in SECTIONS}
    for f in files:
        intro, sections = parse(f.read_text(encoding="utf-8"), f.relative_to(ROOT).as_posix())
        if intro:
            intros.append(intro)
        for name, entries in sections.items():
            merged[name] += entries
    parts = intros + [f"### {s}\n\n" + "\n".join(e) for s, e in merged.items() if e]
    return "\n\n".join(parts)


def release(version, date):
    files = fragment_files()
    if not files:
        sys.exit("changelog.d/ has no entries to release")
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit(f"{version!r} isn't a version like 0.8.0")
    raw = CHANGELOG.read_bytes().decode("utf-8")
    nl = "\r\n" if "\r\n" in raw else "\n"
    text = raw.replace("\r\n", "\n")
    if re.search(rf"^## {re.escape(version)}\b", text, re.M):
        sys.exit(f"CHANGELOG.md already has {version}")
    # Before the newest release, after the opening paragraphs.
    at = re.search(r"^## ", text, re.M)
    at = at.start() if at else len(text.rstrip("\n")) + 2
    section = f"## {version} (beta), {date}\n\n{combined(files)}\n\n"
    text = text[:at] + section + text[at:]
    CHANGELOG.write_bytes(text.replace("\n", nl).encode("utf-8"))
    for f in files:
        f.unlink()
    print(f"CHANGELOG.md: {version}, from {len(files)} file{'' if len(files) == 1 else 's'} "
          "in changelog.d/, now deleted")


def main(args):
    try:
        if not args:
            print(combined(fragment_files()) or "(no unreleased entries)")
        elif args == ["check"]:
            files = fragment_files()
            combined(files)
            print(f"changelog.d/: {len(files)} file{'' if len(files) == 1 else 's'}, all well-formed")
        elif args[0] == "release" and len(args) in (2, 3):
            release(args[1], args[2] if len(args) == 3 else datetime.date.today().isoformat())
        else:
            sys.exit(__doc__)
    except ValueError as e:
        sys.exit(str(e))


if __name__ == "__main__":
    main(sys.argv[1:])
