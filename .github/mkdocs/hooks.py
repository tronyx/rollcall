"""MkDocs hooks for the Rollcall docs site (mkdocs.yml).

The pages in docs/ are written for GitHub, which also shows them as they
are, so the site adapts to them instead of the other way round:
- headings get GitHub's anchors ("## ➕ Adding a spool" is #-adding-a-spool),
  so every link that works on GitHub works on the site;
- a link out of docs/ ("../CHANGELOG.md") points at that file on GitHub;
- GitHub's alerts ("> [!NOTE]") become Material's admonitions;
- the "← All documentation" line under a page's title goes, since the site
  has its own navigation.
Code blocks and inline code are left alone.
"""

import posixpath
import re

REPO = "https://github.com/tronyx/rollcall/blob/develop/"

CODE = re.compile(r"^ *```.*?^ *```[^\n]*$|`[^`\n]*`", re.MULTILINE | re.DOTALL)
LINK = re.compile(r"(\]\(<?)([^)\s>]+)")
ALERT = re.compile(r"^> \[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\][ \t]*\n((?:>.*\n?)*)", re.MULTILINE)
BACK = re.compile(r"^\[← [^\n]*\n\n?", re.MULTILINE)
KINDS = {"NOTE": "note", "TIP": "tip", "IMPORTANT": "info", "WARNING": "warning", "CAUTION": "danger"}


def github_slug(value, separator="-"):
    """A heading's anchor as GitHub makes it: lower case, letters, digits,
    spaces, hyphens, underscores and the emoji variation selector kept,
    spaces made hyphens. The toc extension then numbers repeats as GitHub
    does (-1, -2)."""
    kept = "".join(c for c in value.strip().lower() if c.isalnum() or c in " -_️")
    return kept.replace(" ", separator)


def on_config(config):
    config.mdx_configs.setdefault("toc", {})["slugify"] = github_slug
    return config


def _outside(target, page_dir):
    """A link that leaves docs/ goes to the file on GitHub."""
    if re.match(r"^[a-z][a-z+.-]*:", target):
        return target
    # GitHub's anchors keep the emoji variation selector, which the pages
    # spell %EF%B8%8F; written out, MkDocs can check the link.
    target = target.replace("%EF%B8%8F", "\ufe0f")
    if target.startswith("#"):
        return target
    path, hash_, anchor = target.partition("#")
    resolved = posixpath.normpath(posixpath.join("docs", page_dir, path))
    if resolved.startswith("docs/") or resolved == "docs":
        return target
    return REPO + resolved + hash_ + anchor


def _alert(m):
    body = re.sub(r"^> ?", "    ", m.group(2), flags=re.MULTILINE)
    return f"!!! {KINDS[m.group(1)]}\n\n{body}\n"


def on_page_markdown(markdown, page, config, files):
    page_dir = posixpath.dirname(page.file.src_uri)
    markdown = BACK.sub("", markdown, count=1)

    def rewrite(segment):
        segment = ALERT.sub(_alert, segment)
        return LINK.sub(lambda m: m.group(1) + _outside(m.group(2), page_dir), segment)

    out, last = [], 0
    for code in CODE.finditer(markdown):
        out += [rewrite(markdown[last:code.start()]), code.group()]
        last = code.end()
    return "".join([*out, rewrite(markdown[last:])])
